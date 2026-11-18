//! Exercise scope boundaries with Jobs and descriptors issued by the runtime.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use prisena_core::LocalSourceSelection;
use prisena_format_plugin_contract::PlatformIdentity;
use prisena_format_plugin_contract::grpc_wire::{JobState, OwnerReference};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext,
};
use prisena_plugin_harness::{state, submit_open};
use prisena_plugin_sdk::adapter::DefaultFormatAdapter;
use prisena_plugin_sdk::catalog::AdapterContribution;
use prisena_plugin_sdk::local_source::LocalSource;
use prisena_plugin_sdk::operation_scope::{LiveReadScope, OpenScope};
use prisena_plugin_sdk::plugin_support::source_access_failure;

use super::document::decode_open_document;
use crate::host_query_tests::plugin_test_support::{HostedPlugin, failure_code};

const WAIT: Duration = Duration::from_secs(20);
const PREVIEW: &[u8] = br#"{"request":{},"offset":0,"limit":10}"#;

#[derive(Clone, Copy)]
enum Intervention {
    CancelOpen,
    CancelRead,
    ChangeRevision,
}

impl Intervention {
    fn operation(self) -> &'static str {
        match self {
            Self::CancelOpen => "csv.open.v1",
            _ => "csv.preview.v1",
        }
    }
}

#[derive(Debug)]
struct GateFailure {
    code: String,
    checked_revision: bool,
}

struct ScopeProbe {
    native: Arc<dyn DefaultFormatAdapter>,
    intervention: Intervention,
    captured: Sender<()>,
    resume: Mutex<Receiver<()>>,
    outcome: Sender<Option<GateFailure>>,
}

impl ScopeProbe {
    fn wait_at_fence(&self) {
        self.captured.send(()).unwrap();
        self.resume.lock().unwrap().recv_timeout(WAIT).unwrap();
    }
}

impl DefaultFormatAdapter for ScopeProbe {
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        self.native.contribution(platform)
    }

    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.operation_key != self.intervention.operation() {
            return self.native.execute(job, context);
        }
        let file = job
            .source
            .as_ref()
            .expect("a source-reading Job owns a source")
            .local_standalone_file()
            .map_err(source_access_failure)?;
        let source = LocalSource::observe(&file)?;
        let mut checked_revision = false;
        let result = match self.intervention {
            Intervention::CancelOpen => {
                let open = OpenScope::for_job(&job, &context)?;
                let deadline = open.deadline()?;
                open.begin_capture()?;
                assert_eq!(
                    open.capture_local(&source, deadline)?.as_slice(),
                    b"key\n1\n"
                );
                open.validate_capture(&source, || {
                    self.wait_at_fence();
                    Ok(())
                })
            }
            _ => {
                let read = LiveReadScope::start(&context)?;
                assert_eq!(source.read_range(0..3)?.as_ref(), b"key");
                self.wait_at_fence();
                read.complete(|| {
                    checked_revision = true;
                    source.ensure_unchanged()
                })
            }
        };
        self.outcome
            .send(result.as_ref().err().map(|error| GateFailure {
                code: error.code.clone(),
                checked_revision,
            }))
            .unwrap();
        result?;
        Err(AdapterFailure::new("unexpectedScopeSuccess", "test"))
    }

    fn release_session(&self, id: &str) {
        self.native.release_session(id);
    }

    fn release_owner(&self, owner: &OwnerReference) {
        self.native.release_owner(owner);
    }
}

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "prisena-csv-scope-{}-{nonce}.csv",
            std::process::id()
        ));
        std::fs::write(&path, b"key\n1\n").unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn runtime_job_scopes_fence_cancellation_and_revision_after_source_io() {
    for intervention in [
        Intervention::CancelOpen,
        Intervention::CancelRead,
        Intervention::ChangeRevision,
    ] {
        let file = Fixture::new();
        let (captured_tx, captured_rx) = channel();
        let (resume, resume_rx) = channel();
        let (outcome_tx, outcome_rx) = channel();
        let hosted = HostedPlugin::start_with_adapter("csv", |native| {
            Arc::new(ScopeProbe {
                native,
                intervention,
                captured: captured_tx,
                resume: Mutex::new(resume_rx),
                outcome: outcome_tx,
            })
        });
        // Drop the sender first if the Host-side assertions unwind.
        let resume_tx = resume;
        let session = match intervention {
            Intervention::CancelOpen => None,
            _ => Some(
                prisena_plugin_harness::HostedWorker::open_file(
                    &hosted,
                    "csv.open.v1",
                    "scope-setup",
                    file.path(),
                    b"{}",
                    decode_open_document,
                )
                .unwrap()
                .0,
            ),
        };
        let job = if let Some(session) = &session {
            hosted
                .submit_live_read("csv.preview.v1", session, PREVIEW)
                .unwrap()
        } else {
            submit_open(
                &hosted.workbench,
                "csv.open.v1",
                "canceled-scope",
                LocalSourceSelection::StandaloneFile(file.path()),
                b"{}",
            )
            .unwrap()
        };

        captured_rx.recv_timeout(WAIT).unwrap();
        let changed = matches!(intervention, Intervention::ChangeRevision);
        if changed {
            std::fs::write(file.path(), b"key\n1\n2\n").unwrap();
        } else {
            hosted.workbench.cancel_job(&job).unwrap();
        }
        resume_tx.send(()).unwrap();
        let gate = outcome_rx
            .recv_timeout(WAIT)
            .unwrap()
            .expect("scope refused the Job");
        let terminal = hosted.wait_terminal(&job);
        if changed {
            assert_eq!(gate.code, "sourceChanged");
            assert!(gate.checked_revision);
            assert_eq!(state(&terminal), JobState::Failed);
            assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
        } else {
            assert_eq!(gate.code, AdapterFailure::canceled().code);
            if matches!(intervention, Intervention::CancelRead) {
                assert!(!gate.checked_revision);
            }
            assert_eq!(state(&terminal), JobState::Canceled);
        }
        if let Some(session) = session {
            assert!(hosted.release_file(&session).unwrap());
        } else {
            hosted.workbench.close_opening("canceled-scope").unwrap();
        }
        let ownership = hosted.workbench.ownership_snapshot();
        assert_eq!(ownership.sessions, 0);
        assert_eq!(ownership.fetched_result_count, 0);
    }
}
