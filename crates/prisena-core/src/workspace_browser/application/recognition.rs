//! Paid, offline recognition of the current observed candidate. It cannot
//! enumerate a directory, acquire credentials or authorize a Session.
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
use std::time::Instant;

// D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
// The wall bound stops admission between candidates; an in-flight synchronous
// filesystem call must finish before its original reservations can be released.
const RECOGNITION_BATCH_ROWS: usize = 32;
const RECOGNITION_BATCH_WALL: Duration = Duration::from_millis(20);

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
}
impl Recognizer {
    fn version(&self) -> [u8; 32] {
        match self {
            Self::Local(recognizer) => recognizer.rule_version(),
            Self::S3(recognizer) | Self::Sftp(recognizer) | Self::Ftps(recognizer) => {
                recognizer.rule_version()
            }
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
        entry: &EntryWitness,
    ) -> Option<Arc<RecognitionParent>> {
        let observed = entry.local_directory.as_ref()?;
        let (file_descriptors, bytes) = root.recognition_parent_resources(observed).ok()?;
        let payment = self
            .runtime
            .scheduler
            .reserve(
                Account::observation(&entry.directory, entry.binding.as_ref()),
                LiveResources {
                    file_descriptors,
                    bytes,
                    ..Default::default()
                },
            )
            .ok()?;
        root.recognition_parent(observed, Arc::new(payment)).ok()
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
            let _ = with_engine!(
                engine,
                browser,
                browser.set_recognition_rules(recognizer.version())
            );
            let mut progressed = false;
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
            let started = Instant::now();
            let mut results = Vec::with_capacity(RECOGNITION_BATCH_ROWS);
            let mut completed = Vec::with_capacity(RECOGNITION_BATCH_ROWS);
            let current = {
                let state = service.state.lock().unwrap_or_else(|p| p.into_inner());
                state.live
                    && state.owner == owner
                    && state.recognizer.as_ref().map(Recognizer::version)
                        == Some(recognizer.version())
                    && state.engine.as_ref().is_some_and(|engine| {
                        with_engine!(engine, browser, browser.validate_entry(&owner, &work.entry))
                            .is_ok()
                    })
            };
            if !current || stopped.load(Ordering::Acquire) {
                return (owner, results, false);
            }
            // A deep ancestry may not fit the existing FD budget. Preserve
            // the original per-candidate path rather than weakening checks.
            let parent = if matches!(recognizer, Recognizer::Local(_)) {
                root.as_ref()
                    .and_then(|root| service.recognition_parent(root, &work.entry))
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
                    let result =
                        recognize_one(&recognizer, root.as_ref(), parent.as_ref(), &work.entry);
                    completed.push(work.entry.display.clone());
                    results.push((work, result));
                    processed += 1;
                }
                if processed == RECOGNITION_BATCH_ROWS
                    || started.elapsed() >= RECOGNITION_BATCH_WALL
                    || stopped.load(Ordering::Acquire)
                {
                    break;
                }
                let mut state = service.state.lock().unwrap_or_else(|p| p.into_inner());
                if !state.live
                    || state.owner != owner
                    || started.elapsed() >= RECOGNITION_BATCH_WALL
                    || state.recognizer.as_ref().map(Recognizer::version)
                        != Some(recognizer.version())
                {
                    break;
                }
                let Some(engine) = &mut state.engine else {
                    break;
                };
                match with_engine!(
                    engine,
                    browser,
                    browser.next_recognition_in_batch(&owner, &results[0].0, &completed)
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
            if parent
                .as_ref()
                .is_some_and(|parent| parent.validate().is_err())
            {
                for (_, result) in &mut results {
                    *result = recognition_result(unavailable_result());
                }
            }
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

fn recognize_one(
    recognizer: &Recognizer,
    root: Option<&Arc<RootHandle>>,
    parent: Option<&Arc<RecognitionParent>>,
    entry: &EntryWitness,
) -> BrowserRecognition {
    let result = match recognizer {
        Recognizer::Local(recognizer) => {
            let candidate = root
                .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)
                .and_then(|root| local_candidate_with_parent(root, entry, parent));
            match candidate {
                Ok(candidate) => {
                    let result = recognizer.recognize_held(&candidate);
                    if candidate.open().is_err() {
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
        | Recognizer::Ftps(recognizer) => recognizer.recognize(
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
