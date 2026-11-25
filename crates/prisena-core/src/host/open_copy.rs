//! The Host stage of an Open Job that needs one captured source.

use tokio_util::sync::CancellationToken;

use crate::CopyBindingCheck;
use crate::captured_copy::{
    CaptureService, CopyIntent, CopyProgress, copy_failure, copy_storage_failure,
};
use crate::host_api::{BrowserSourceCopy, BrowserSourceRequest};
use crate::source_authority::CopyWorkerOwner;
use crate::workspace_browser::application::BrowserOpenSource;
use crate::workspace_browser::policy::captured_copy as policy;
use crate::workspace_root::RemoteRootFileOpen;

use super::*;

#[derive(Clone)]
pub(super) struct DeferredCopy {
    pub intent: Arc<CopyIntent>,
    pub job: Option<OpenCopyJob>,
}

#[derive(Clone)]
pub struct OpenCopyJob {
    id: String,
    open_request_id: String,
    source_reference: String,
    intent: Arc<CopyIntent>,
    stop: CancellationToken,
    started: Arc<AtomicBool>,
}

impl OpenCopyJob {
    pub fn job_id(&self) -> &str {
        &self.id
    }

    pub fn cancel(&self) {
        self.stop.cancel();
    }

    pub fn is_canceled(&self) -> bool {
        self.stop.is_cancelled()
    }

    pub async fn canceled(&self) {
        self.stop.cancelled().await;
    }

    fn matches(&self, another: &Self) -> bool {
        Arc::ptr_eq(&self.started, &another.started)
    }
}

impl ProcessWorkbenchRuntime {
    pub fn initialize_capture_store(&self) -> Result<(), SelectedHostError> {
        self.capture_service().map(|_| ())
    }

    pub(super) fn capture_service(&self) -> Result<Arc<CaptureService>, SelectedHostError> {
        let mut service = lock(&self.capture_service)?;
        if let Some(current) = &*service {
            return Ok(Arc::clone(current));
        }
        let opened = Arc::new(CaptureService::open().map_err(|error| {
            copy_storage_failure(prisena_storage_access::StorageFailure::Copy(error))
        })?);
        *service = Some(Arc::clone(&opened));
        Ok(opened)
    }
}

pub(super) fn release_copy(
    worker: Arc<WorkerConnection>,
    owner: OwnerReference,
    requested_session: Option<String>,
    copy: Arc<crate::source_authority::CopyAuthority>,
) {
    std::thread::spawn(move || {
        // Wait for any descriptor supply or private Worker Session claim to
        // finish. Closing an Open owner after its Session was claimed does
        // not release that Session.
        let delivery = copy
            .delivery
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let window = owner.window_id.clone();
        let (mut opening, mut session) = release_targets(&delivery, owner, requested_session);
        copy.withdraw_descriptor();
        let mut delay = Duration::from_millis(150);
        while worker.is_live() && copy.quota_live() && (opening.is_some() || session.is_some()) {
            if let Some(owner) = &opening
                && release_fenced(worker.release_owner(owner.clone()))
            {
                opening = None;
            }
            if let Some(id) = &session {
                let owner = OwnerReference {
                    kind: OwnerKind::Session as i32,
                    window_id: window.clone(),
                    owner_id: Some(id.clone()),
                };
                if release_fenced(worker.release_session(owner, id.clone())) {
                    session = None;
                }
            }
            if opening.is_some() || session.is_some() {
                std::thread::sleep(delay);
                delay = (delay * 2).min(Duration::from_secs(2));
            }
        }
        drop(delivery);
        // The protocol ACK fences any further issuance. An independent
        // inode lock proves that already-issued Worker readers have closed.
        while !copy.release_quota_if_drained() {
            std::thread::sleep(delay);
            delay = (delay * 2).min(Duration::from_secs(2));
        }
    });
}

fn release_targets(
    delivery: &CopyWorkerOwner,
    owner: OwnerReference,
    requested_session: Option<String>,
) -> (Option<OwnerReference>, Option<String>) {
    match delivery {
        CopyWorkerOwner::Opening if requested_session.is_none() => (Some(owner), None),
        CopyWorkerOwner::Opening => (None, requested_session),
        CopyWorkerOwner::Publishing {
            open_request,
            session,
        } => (
            Some(OwnerReference {
                kind: OwnerKind::Open as i32,
                window_id: owner.window_id.clone(),
                owner_id: Some(open_request.clone()),
            }),
            Some(session.clone()),
        ),
        CopyWorkerOwner::Session(session) => (None, Some(session.clone())),
    }
}

fn release_fenced(result: Result<AckDisposition, WorkerConnectionError>) -> bool {
    matches!(
        result,
        Ok(AckDisposition::Released | AckDisposition::NotFound)
            | Err(WorkerConnectionError::WorkerLost)
    )
}

impl Workbench {
    pub(super) fn cancel_copy_root(&self, root: &str) {
        if let Ok(state) = self.state.lock() {
            cancel_copy_openings(&state, root);
        }
    }

    #[cfg(feature = "ftps")]
    pub fn rebind_ftps_workspace(
        &self,
        root_id: &str,
        previous: &crate::workspace_root::FtpsWorkspaceMount,
        next: crate::workspace_root::FtpsWorkspaceMount,
    ) -> Result<crate::workspace_root::WorkspaceRootSummary, SelectedHostError> {
        let state = lock(&self.state)?;
        let path_changed = previous.root != next.root;
        let summary = self.workspace.rebind_ftps(root_id, previous, next)?;
        if path_changed {
            cancel_copy_openings(&state, root_id);
        }
        Ok(summary)
    }

    pub(super) fn release_window_copies(&self, state: &WorkbenchState) {
        for opening in state.openings.values() {
            if let Some(copy) = opening
                .source
                .as_ref()
                .and_then(DelegatedSource::copy_authority)
                && let Some(route) = opening.route.bound()
                && let Ok(owner) =
                    owner_reference(OwnerKind::Open, &self.window_id, &opening.open_request_id)
            {
                release_copy(Arc::clone(&route.connection), owner, None, Arc::clone(copy));
            }
        }
        for session in state.sessions.values() {
            if session.source.copy_authority().is_some() {
                spawn_bound_session_release(
                    Arc::clone(&session.route.connection),
                    &self.window_id,
                    session.worker_session_id.clone(),
                    Some(&session.source),
                );
            }
        }
    }

    pub fn accept_browser_copy_source(
        &self,
        selection: &ValidatedOperationSelection,
        open_request_id: &str,
        source: BrowserOpenSource,
        consent: BrowserSourceCopy,
        check: CopyBindingCheck,
    ) -> Result<SourceAcceptance, SelectedHostError> {
        self.ensure_open()?;
        BrowserSourceRequest::validate_copy_consent(
            Some(consent),
            RemoteRootFileOpen::captured_copy(),
        )
        .map_err(|_| copy_failure("unsupportedPath"))?;
        let browser = self
            .existing_storage_browser()
            .ok_or_else(|| copy_failure("connectionChanged"))?;
        let intent = browser.capture_intent(self.workspace(), source, check)?;
        self.install_copy(selection, open_request_id, intent)
    }

    pub(super) fn install_copy(
        &self,
        selection: &ValidatedOperationSelection,
        open_request_id: &str,
        intent: Arc<CopyIntent>,
    ) -> Result<SourceAcceptance, SelectedHostError> {
        let route = self
            .process
            .workers
            .opening_route_provider(ProviderOperation::verified(selection))?;
        let protocol = HostCopyProtocol::from(intent.protocol());
        let reference = mint_private_identity("source")?;
        let mut state = lock(&self.state)?;
        let _root = intent.root_fence(self.workspace())?;
        self.install_opening_locked(
            &mut state,
            OpeningRecord {
                route,
                open_request_id: open_request_id.into(),
                source: None,
                source_reference: reference.clone(),
                prepared_sequence: None,
                job_id: None,
                copy: Some(DeferredCopy { intent, job: None }),
            },
        )?;
        Ok(SourceAcceptance::Opening {
            source_reference: reference,
            open_request_id: open_request_id.into(),
            source_access: HostOpeningSourceAccess::CapturedCopy {
                protocol,
                limit_bytes: policy::MAX_COPY_BYTES,
            },
        })
    }

    pub fn reserve_open_copy(
        &self,
        target: &FormatJobTarget,
    ) -> Result<Option<OpenCopyJob>, SelectedHostError> {
        self.ensure_open()?;
        let FormatJobTarget::Opening { open_request_id } = target else {
            return Ok(None);
        };
        let mut state = lock(&self.state)?;
        let opening = state
            .openings
            .get_mut(open_request_id)
            .ok_or_else(|| copy_failure("canceled"))?;
        let Some(copy) = &mut opening.copy else {
            return Ok(None);
        };
        if copy.job.is_some() || opening.source.is_some() || self.closed.load(Ordering::Acquire) {
            return Err(copy_failure("captureBusy"));
        }
        let job = OpenCopyJob {
            id: mint_private_identity("job-handle")?,
            open_request_id: opening.open_request_id.clone(),
            source_reference: opening.source_reference.clone(),
            intent: Arc::clone(&copy.intent),
            stop: CancellationToken::new(),
            started: Arc::default(),
        };
        copy.job = Some(job.clone());
        Ok(Some(job))
    }

    pub async fn capture_open_copy(
        &self,
        job: &OpenCopyJob,
        progress: CopyProgress,
    ) -> Result<(), SelectedHostError> {
        self.ensure_open()?;
        if job.is_canceled() || job.started.swap(true, Ordering::AcqRel) {
            return Err(copy_failure("canceled"));
        }
        job.intent.root_fence(self.workspace())?;
        let process = Arc::clone(&self.process);
        let service = tokio::task::spawn_blocking(move || process.capture_service())
            .await
            .map_err(|_| copy_failure("captureStorageUnavailable"))??;
        let storage = self.process.storage_access()?;
        let capture = job
            .intent
            .clone()
            .capture(storage, service, job.stop.clone(), progress)
            .await?;
        let source = DelegatedSource::captured_copy(
            job.source_reference.clone(),
            capture,
            job.intent.clone(),
        )?;
        let mut state = lock(&self.state)?;
        let opening = state
            .openings
            .get_mut(&job.open_request_id)
            .filter(|opening| {
                opening
                    .copy_job()
                    .is_some_and(|current| current.matches(job))
            })
            .ok_or_else(|| copy_failure("canceled"))?;
        if job.is_canceled() || self.closed.load(Ordering::Acquire) {
            return Err(copy_failure("canceled"));
        }
        opening.source = Some(source);
        Ok(())
    }

    pub fn check_open_copy(&self, job: &OpenCopyJob) -> Result<(), SelectedHostError> {
        self.ensure_open()?;
        let current = lock(&self.state)?
            .openings
            .get(&job.open_request_id)
            .and_then(OpeningRecord::copy_job)
            .is_some_and(|current| current.matches(job));
        if !current || job.is_canceled() {
            return Err(copy_failure("canceled"));
        }
        let _binding = job.intent.current()?;
        job.intent.root_fence(self.workspace()).map(|_| ())
    }

    pub fn abandon_open_copy(&self, job: &OpenCopyJob) {
        job.cancel();
        let _ = self.close_opening_impl(&job.open_request_id, false, |opening| {
            opening
                .copy_job()
                .is_some_and(|current| current.matches(job))
        });
    }

    /// A Worker failure without a terminal snapshot still owns its copy
    /// Opening, so the watch explicitly retires that exact source.
    pub fn retire_lost_copy_job(&self, job_id: &str) {
        let copy = self.state.lock().ok().and_then(|state| {
            let job = state.jobs.get(job_id)?;
            copy_job_for(&state, job_id, job).cloned()
        });
        if let Some(copy) = copy {
            self.abandon_open_copy(&copy);
        }
    }

    /// The same frozen expiration used to retire unclaimed Worker results.
    pub fn copy_result_grace(&self, job_id: &str) -> Option<Duration> {
        let state = self.state.lock().ok()?;
        let record = state.jobs.get(job_id)?;
        copy_job_for(&state, job_id, record)?;
        Some(Duration::from_secs(
            record.job_policy.unclaimed_result_seconds,
        ))
    }
}

fn cancel_copy_openings(state: &WorkbenchState, root: &str) {
    for job in state.openings.values().filter_map(OpeningRecord::copy_job) {
        if job.intent.root_id() == root {
            job.cancel();
        }
    }
}

pub(super) fn copy_job_for<'a>(
    state: &'a WorkbenchState,
    id: &str,
    job: &JobRecord,
) -> Option<&'a OpenCopyJob> {
    state
        .openings
        .get(job.open_request_id.as_deref()?)?
        .copy_job()
        .filter(|copy| copy.job_id() == id)
}

impl OpeningRecord {
    pub(super) fn copy_job(&self) -> Option<&OpenCopyJob> {
        self.copy.as_ref()?.job.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_during_private_claim_releases_the_exact_worker_session() {
        let delivery = Arc::new(Mutex::new(CopyWorkerOwner::Opening));
        let mut claiming = delivery.lock().unwrap();
        let owner = OwnerReference {
            kind: OwnerKind::Open as i32,
            window_id: Some("copy-window".into()),
            owner_id: Some("copy-opening".into()),
        };
        *claiming = CopyWorkerOwner::Publishing {
            open_request: "copy-opening".into(),
            session: "claimed-session".into(),
        };
        // A lost reply can leave either owner live. A conclusive claim
        // transfers release authority to the actual Session.
        let uncertain = release_targets(&claiming, owner.clone(), None);
        assert_eq!(uncertain.0.as_ref(), Some(&owner));
        assert_eq!(uncertain.1.as_deref(), Some("claimed-session"));

        let (started, waiting) = std::sync::mpsc::sync_channel(0);
        let registrar = Arc::clone(&delivery);
        let closing = std::thread::spawn(move || {
            started.send(()).unwrap();
            release_targets(&registrar.lock().unwrap(), owner, None)
        });
        waiting.recv().unwrap();
        *claiming = CopyWorkerOwner::Session("claimed-session".into());
        drop(claiming);
        let (opening, session) = closing.join().unwrap();
        assert!(opening.is_none());
        assert_eq!(session.as_deref(), Some("claimed-session"));
    }
}
