//! The Host stage of an Open Job that needs one captured source.

use tokio_util::sync::CancellationToken;

use crate::CopyBindingCheck;
use crate::captured_copy::{
    CaptureService, CopyIntent, CopyProgress, copy_failure, copy_storage_failure,
};
use crate::host_api::{BrowserSourceCopy, BrowserSourceRequest};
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
    session: Option<String>,
    copy: Arc<crate::source_authority::CopyAuthority>,
) {
    std::thread::spawn(move || {
        let _delivery = copy
            .delivery
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut delay = Duration::from_millis(150);
        while worker.is_live() && copy.quota_live() {
            let released = match &session {
                Some(id) => worker.release_session(owner.clone(), id.clone()),
                None => worker.release_owner(owner.clone()),
            };
            if matches!(
                released,
                Ok(AckDisposition::Released | AckDisposition::NotFound)
                    | Err(WorkerConnectionError::WorkerLost)
            ) {
                break;
            }
            std::thread::sleep(delay);
            delay = (delay * 2).min(Duration::from_secs(2));
        }
        copy.release_quota();
    });
}

impl Workbench {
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
        let reference = mint_private_identity("source")?;
        self.install_opening_locked(
            &mut *lock(&self.state)?,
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
                protocol: HostCopyProtocol::Sftp,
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
        job.intent.current().map(|_| ())
    }

    pub fn abandon_open_copy(&self, job: &OpenCopyJob) {
        job.cancel();
        if let Ok(state) = lock(&self.state) {
            let matches = state
                .openings
                .get(&job.open_request_id)
                .and_then(OpeningRecord::copy_job)
                .is_some_and(|current| current.matches(job));
            drop(state);
            if matches {
                let _ = self.close_opening(&job.open_request_id);
            }
        }
    }
}

impl OpeningRecord {
    pub(super) fn copy_job(&self) -> Option<&OpenCopyJob> {
        self.copy.as_ref()?.job.as_ref()
    }
}
