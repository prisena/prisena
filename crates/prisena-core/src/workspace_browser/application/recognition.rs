//! Paid, offline recognition of the current observed candidate. It cannot
//! enumerate a directory, acquire credentials or authorize a Session.
use super::super::policy::local::{RECOGNITION_BATCH_ROWS, RECOGNITION_BATCH_WALL};
use super::*;
use crate::workspace_root::{
    BoundWorkspaceFormatRecognizer, RemoteRecognition, WorkspaceFormatRecognition,
    WorkspaceStructuralKind,
};
use prisena_format_plugin_host::root_handle::{
    CandidateWitness, DirectoryIdentity, HeldCandidate, RecognitionParent, RootHandle,
};
use std::os::unix::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(test)]
type RecognitionHook = Option<Box<dyn FnOnce() + Send>>;
#[cfg(test)]
#[derive(Default)]
pub(super) struct RecognitionHooks {
    pub(super) before_batch: RecognitionHook,
    pub(super) after_candidate: RecognitionHook,
    pub(super) before_final: RecognitionHook,
    pub(super) after_final: RecognitionHook,
    pub(super) parent_failures: usize,
}

struct RecognitionStop(Arc<AtomicBool>);
impl Drop for RecognitionStop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[derive(Clone)]
pub(super) enum Recognizer {
    Local(Arc<dyn BoundWorkspaceFormatRecognizer>),
    S3(RemoteRecognition),
    /// Declared extensions of the absolute server path only; no SFTP read.
    Sftp(RemoteRecognition),
    /// Declared extensions of the absolute server path only; no FTPS read.
    Ftps(RemoteRecognition),
    /// Offline declared Reader file extensions, never magic/NN/DN IO.
    Hdfs(RemoteRecognition),
}
impl Recognizer {
    fn layout_catalog(&self) -> Option<&prisena_format_plugin_host::RecognitionCatalog> {
        match self {
            Self::Local(_) => None,
            Self::S3(recognizer) | Self::Sftp(recognizer) | Self::Ftps(recognizer) => {
                recognizer.directory_layout_catalog()
            }
            Self::Hdfs(_) => None,
        }
    }
    fn marker_fds(&self) -> u32 {
        match self {
            Self::Local(recognizer) => recognizer.max_marker_fds(),
            _ => 0,
        }
    }
    fn version(&self) -> [u8; 32] {
        match self {
            Self::Local(recognizer) => recognizer.rule_version(),
            Self::S3(recognizer)
            | Self::Sftp(recognizer)
            | Self::Ftps(recognizer)
            | Self::Hdfs(recognizer) => recognizer.rule_version(),
        }
    }
}

pub(super) fn local_candidate(
    root: &Arc<RootHandle>,
    entry: &EntryWitness,
) -> Result<HeldCandidate, BrowserCommandRefusal> {
    local_candidate_with_parent(root, entry, None)
}

fn local_candidate_with_parent(
    root: &Arc<RootHandle>,
    entry: &EntryWitness,
    parent: Option<&Arc<RecognitionParent>>,
) -> Result<HeldCandidate, BrowserCommandRefusal> {
    let Some(NativeObjectIdentity::Local {
        device,
        inode,
        birth_seconds,
        birth_nanos,
    }) = entry.native.identity
    else {
        return Err(BrowserCommandRefusal::StaleDirectoryBinding);
    };
    let bytes = entry.locator.bytes();
    let observed = entry
        .local_directory
        .as_ref()
        .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
    let relative = std::path::Path::new(std::ffi::OsStr::from_bytes(bytes));
    let expected = CandidateWitness {
        identity: DirectoryIdentity {
            device,
            inode,
            birth_seconds,
            birth_nanos,
        },
        directory: entry.native.kind == BrowserEntryKind::Directory,
        size: entry.native.size,
        modified: entry
            .native
            .modified
            .as_ref()
            .map(|m| (m.unix_seconds, m.nanoseconds)),
    };
    match parent {
        Some(parent) => parent.observed_candidate(observed, relative, expected),
        None => root.observed_candidate(observed, relative, expected),
    }
    .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)
}

impl ApplicationBrowser {
    fn recognition_parent(
        &self,
        root: &Arc<RootHandle>,
        work: &RecognitionWork,
    ) -> Option<Arc<RecognitionParent>> {
        let observed = work.entry.local_directory.as_ref()?;
        let (file_descriptors, bytes) = root.recognition_parent_resources(observed).ok()?;
        if let Some(owner) = work.parent_owner(file_descriptors, bytes)
            && !self.parent_failure()
            && let Ok(parent) = root.recognition_parent(observed, owner)
        {
            return Some(parent);
        }
        self.walking_parent(root, work)
    }

    fn walking_parent(
        &self,
        root: &Arc<RootHandle>,
        work: &RecognitionWork,
    ) -> Option<Arc<RecognitionParent>> {
        if self.parent_failure() {
            return None;
        }
        root.walking_recognition_parent(work.entry.local_directory.as_ref()?, work.retained_owner())
            .ok()
    }

    fn parent_failure(&self) -> bool {
        #[cfg(test)]
        {
            let mut hooks = self
                .recognition_hooks
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if hooks.parent_failures > 0 {
                hooks.parent_failures -= 1;
                return true;
            }
        }
        false
    }

    #[cfg(test)]
    fn recognition_hook(&self, select: fn(&mut RecognitionHooks) -> &mut RecognitionHook) {
        let hook = select(
            &mut self
                .recognition_hooks
                .lock()
                .unwrap_or_else(|p| p.into_inner()),
        )
        .take();
        if let Some(hook) = hook {
            hook();
        }
    }

    pub(super) async fn recognize_next(self: &Arc<Self>) -> bool {
        let (next, progressed) = {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            let Some(recognizer) = state.recognizer.clone() else {
                return false;
            };
            let owner = state.owner.clone();
            let root = state.local_handle.clone();
            let views = state
                .subscriptions
                .iter()
                .map(|s| s.view.clone())
                .collect::<Vec<_>>();
            let Some(engine) = &mut state.engine else {
                return false;
            };
            let layout_progressed = with_engine!(
                engine,
                browser,
                browser.set_layout_catalog(recognizer.layout_catalog())
            );
            if with_engine!(
                engine,
                browser,
                browser.set_recognition_marker_fds(recognizer.marker_fds())
            )
            .is_err()
            {
                return false;
            }
            let _ = with_engine!(
                engine,
                browser,
                browser.set_recognition_rules(recognizer.version())
            );
            let mut progressed = layout_progressed;
            let next = views.into_iter().find_map(|view| {
                let step =
                    with_engine!(engine, browser, browser.recognition_step(&owner, &view)).ok()?;
                progressed |= step.progressed && step.work.is_none();
                step.work
                    .map(|work| (owner.clone(), root.clone(), recognizer.clone(), work))
            });
            (next, progressed)
        };
        let Some((owner, root, recognizer, work)) = next else {
            return progressed;
        };
        let stop = RecognitionStop(Arc::new(AtomicBool::new(false)));
        let stopped = stop.0.clone();
        let service = self.clone();
        // The blocking job owns its original observation/work reservations
        // until it exits, including after document retirement or Root close.
        let result = tokio::task::spawn_blocking(move || {
            let started = service.runtime.clock.now();
            let expired = || {
                u128::from(service.runtime.clock.now().0.saturating_sub(started.0))
                    >= RECOGNITION_BATCH_WALL.as_millis()
            };
            let mut results = Vec::with_capacity(RECOGNITION_BATCH_ROWS);
            let mut completed = Vec::with_capacity(RECOGNITION_BATCH_ROWS);
            #[cfg(test)]
            service.recognition_hook(|hooks| &mut hooks.before_batch);
            // The first candidate was paid and validated under the state lock.
            // It must do work even if that observation has since gone stale;
            // the ordinary commit fence still refuses its late result.
            let parent = if matches!(recognizer, Recognizer::Local(_)) {
                root.as_ref()
                    .and_then(|root| service.recognition_parent(root, &work))
            } else {
                None
            };
            let mut next = Some(work);
            let mut processed = 0;
            let mut excluded = false;
            loop {
                if stopped.load(Ordering::Acquire) {
                    break;
                }
                if let Some(work) = next.take() {
                    // A transient failure to prepare the batch parent must not
                    // poison later rows: retry the original bounded walk for
                    // each candidate, under the same recognition payment.
                    let candidate_parent = parent.clone().or_else(|| {
                        root.as_ref()
                            .and_then(|root| service.walking_parent(root, &work))
                    });
                    let result = recognize_one(
                        &recognizer,
                        root.as_ref(),
                        candidate_parent.as_ref(),
                        &work.entry,
                    );
                    completed.push(work.entry.display.clone());
                    results.push((work, result));
                    processed += 1;
                    #[cfg(test)]
                    service.recognition_hook(|hooks| &mut hooks.after_candidate);
                }
                if processed == RECOGNITION_BATCH_ROWS
                    || expired()
                    || stopped.load(Ordering::Acquire)
                {
                    break;
                }
                let mut state = service.state.lock().unwrap_or_else(|p| p.into_inner());
                if !state.live
                    || state.owner != owner
                    || expired()
                    || state.recognizer.as_ref().map(Recognizer::version)
                        != Some(recognizer.version())
                {
                    break;
                }
                let Some(engine) = &mut state.engine else {
                    break;
                };
                let Some((first, _)) = results.first() else {
                    break;
                };
                match with_engine!(
                    engine,
                    browser,
                    browser.next_recognition_in_batch(&owner, first, &completed)
                ) {
                    Ok(step) if step.work.is_some() => next = step.work,
                    Ok(step) if step.progressed => {
                        // An unusable locator is settled without another
                        // blocking task, but consumes one slot and token.
                        excluded = true;
                        processed += 1;
                    }
                    _ => break,
                }
            }
            #[cfg(test)]
            service.recognition_hook(|hooks| &mut hooks.before_final);
            if parent
                .as_ref()
                .is_some_and(|parent| parent.validate().is_err())
            {
                for (_, result) in &mut results {
                    *result = recognition_result(unavailable_result());
                }
            }
            #[cfg(test)]
            service.recognition_hook(|hooks| &mut hooks.after_final);
            (owner, results, excluded)
        })
        .await;
        if let Ok((owner, results, excluded)) = result {
            let made_progress = progressed || !results.is_empty() || excluded;
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            let version = state.recognizer.as_ref().map(Recognizer::version);
            if state.live
                && state.owner == owner
                && results
                    .first()
                    .is_some_and(|(work, _)| version == Some(work.entry.rule_version))
                && let Some(engine) = &mut state.engine
            {
                let _ = with_engine!(
                    engine,
                    browser,
                    browser.commit_recognition_batch(&owner, results, excluded)
                );
            }
            self.wake.notify_one();
            return made_progress;
        }
        progressed
    }
}

/// Only the selected native file path is considered. The HDFS background
/// scheduler still refuses recognition; this performs no body/namespace IO.
pub(super) fn explicit_hdfs_file_hint(
    recognizer: Option<&Recognizer>,
    entry: &EntryWitness,
) -> Option<BrowserRecognition> {
    let recognizer = recognizer.filter(|r| matches!(r, Recognizer::Hdfs(_)))?;
    (entry.native.kind == BrowserEntryKind::File)
        .then(|| recognize_one(recognizer, None, None, entry))
}

fn recognize_one(
    recognizer: &Recognizer,
    root: Option<&Arc<RootHandle>>,
    parent: Option<&Arc<RecognitionParent>>,
    entry: &EntryWitness,
) -> BrowserRecognition {
    let result = match recognizer {
        Recognizer::Local(recognizer) => {
            let candidate = root
                .filter(|_| parent.is_some())
                .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)
                .and_then(|root| local_candidate_with_parent(root, entry, parent));
            match candidate {
                Ok(candidate) => {
                    let result = recognizer.recognize_held(&candidate);
                    if candidate.finish_recognition().is_err() {
                        unavailable_result()
                    } else {
                        result
                    }
                }
                Err(_) => unavailable_result(),
            }
        }
        Recognizer::S3(recognizer)
        | Recognizer::Sftp(recognizer)
        | Recognizer::Ftps(recognizer)
        | Recognizer::Hdfs(recognizer) => recognizer.recognize(
            std::str::from_utf8(entry.locator.bytes()).unwrap_or_default(),
            if entry.native.kind == BrowserEntryKind::File {
                WorkspaceStructuralKind::File
            } else {
                WorkspaceStructuralKind::Directory
            },
        ),
    };
    recognition_result(result)
}

fn recognition_result(result: WorkspaceFormatRecognition) -> BrowserRecognition {
    match result {
        WorkspaceFormatRecognition::NotTarget => BrowserRecognition::NotTarget,
        WorkspaceFormatRecognition::Candidate { format_id } => BrowserRecognition::Candidates {
            candidates: vec![BrowserFormatCandidate {
                format_id,
                callability: BrowserQualificationState::Unknown,
            }],
        },
        WorkspaceFormatRecognition::Unavailable { .. } => BrowserRecognition::Unavailable {
            issue: issue(failure(BrowserErrorCode::UnknownCause)),
        },
    }
}
fn unavailable_result() -> WorkspaceFormatRecognition {
    WorkspaceFormatRecognition::Unavailable {
        code: "localReadFailed".into(),
        retryable: true,
    }
}
