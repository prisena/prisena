//! Paid, offline recognition of the current observed candidate. It cannot
//! enumerate a directory, acquire credentials or authorize a Session.
use super::*;
use crate::workspace_root::{
    BoundWorkspaceFormatRecognizer, RemoteRecognition, WorkspaceFormatRecognition,
    WorkspaceStructuralKind,
};
use prisena_format_plugin_host::root_handle::{
    CandidateWitness, DirectoryIdentity, HeldCandidate, RootHandle,
};
use std::os::unix::ffi::OsStrExt;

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
    root.observed_candidate(
        observed,
        std::path::Path::new(std::ffi::OsStr::from_bytes(bytes)),
        CandidateWitness {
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
        },
    )
    .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)
}

impl ApplicationBrowser {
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
                progressed |= step.progressed;
                step.work
                    .map(|work| (owner.clone(), root.clone(), recognizer.clone(), work))
            });
            (next, progressed)
        };
        let Some((owner, root, recognizer, work)) = next else {
            return progressed;
        };
        // The blocking job owns its original observation/work reservations
        // until it exits, including after document retirement or Root close.
        let result = tokio::task::spawn_blocking(move || {
            let result = match &recognizer {
                Recognizer::Local(recognizer) => {
                    let candidate = root
                        .as_ref()
                        .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)
                        .and_then(|root| local_candidate(root, &work.entry));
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
                    std::str::from_utf8(work.entry.locator.bytes()).unwrap_or_default(),
                    if work.entry.native.kind == BrowserEntryKind::File {
                        WorkspaceStructuralKind::File
                    } else {
                        WorkspaceStructuralKind::Directory
                    },
                ),
            };
            let result = match result {
                WorkspaceFormatRecognition::NotTarget => BrowserRecognition::NotTarget,
                WorkspaceFormatRecognition::Candidate { format_id } => {
                    BrowserRecognition::Candidates {
                        candidates: vec![BrowserFormatCandidate {
                            format_id,
                            callability: BrowserQualificationState::Unknown,
                        }],
                    }
                }
                WorkspaceFormatRecognition::Unavailable { .. } => BrowserRecognition::Unavailable {
                    issue: issue(failure(BrowserErrorCode::UnknownCause)),
                },
            };
            (owner, work, result)
        })
        .await;
        if let Ok((owner, work, result)) = result {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            let version = state.recognizer.as_ref().map(Recognizer::version);
            if version == Some(work.entry.rule_version)
                && let Some(engine) = &mut state.engine
            {
                let _ = with_engine!(
                    engine,
                    browser,
                    browser.commit_recognition(&owner, &work, result)
                );
            }
            self.wake.notify_one();
            return true;
        }
        false
    }
}
fn unavailable_result() -> WorkspaceFormatRecognition {
    WorkspaceFormatRecognition::Unavailable {
        code: "localReadFailed".into(),
        retryable: true,
    }
}
