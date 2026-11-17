//! Best-effort records for the native Worker process. No log I/O occurs on
//! adapter threads, in the panic hook, or under the runtime state lock.

use std::cell::RefCell;
use std::fs::File;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, OnceLock};

use prisena_worker_diagnostics::failure_log::{
    FailureLogRecord, FailureOrigin, FailureScope, LogFrame, MAX_FRAME_BYTES, READY,
};

use crate::AdapterFailure;

const QUEUE_CAPACITY: usize = 32;
const ID_BYTES: usize = 128;
static REPORTER: OnceLock<Reporter> = OnceLock::new();
thread_local! {
    static AT_CALLBACK: RefCell<Option<Scope>> = const { RefCell::new(None) };
}

struct Reporter {
    queue: SyncSender<PendingFrame>,
    lost: Arc<AtomicU64>,
}

struct PendingFrame {
    bytes: [u8; MAX_FRAME_BYTES],
    length: usize,
}

impl PendingFrame {
    fn encode(frame: LogFrame<'_>) -> Option<Self> {
        let mut bytes = [0; MAX_FRAME_BYTES];
        let length = frame.encode(&mut bytes)?;
        Some(Self { bytes, length })
    }

    fn write(self, writer: &mut File) -> bool {
        writer
            .write(&self.bytes[..self.length])
            .is_ok_and(|written| written == self.length)
    }
}

pub(crate) fn install(mut writer: File) {
    let (queue, receiver) = sync_channel::<PendingFrame>(QUEUE_CAPACITY);
    let lost = Arc::new(AtomicU64::new(0));
    let sender_loss = Arc::clone(&lost);
    if std::thread::Builder::new()
        .name("prisena-worker-log-sender".into())
        .spawn(move || {
            // The first record proves the post-confinement reader/sender path.
            if !writer
                .write(READY)
                .is_ok_and(|written| written == READY.len())
            {
                return;
            }
            // The Worker's exit may drop the tail. Business shutdown never
            // joins this optional sender or waits for either buffer.
            while let Ok(frame) = receiver.recv() {
                let count = sender_loss.swap(0, Ordering::Relaxed);
                if let Some(lost_frame) = PendingFrame::encode(LogFrame::Lost(count))
                    && !lost_frame.write(&mut writer)
                {
                    add_loss(&sender_loss, count);
                }
                if !frame.write(&mut writer) {
                    add_loss(&sender_loss, 1);
                }
            }
        })
        .is_ok()
        && REPORTER.set(Reporter { queue, lost }).is_ok()
    {
        std::panic::set_hook(Box::new(observe_panic));
    }
}

fn add_loss(counter: &AtomicU64, amount: u64) {
    let _ = counter.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
        Some(count.saturating_add(amount))
    });
}

fn emit(record: FailureLogRecord<'_>) {
    let Some(reporter) = REPORTER.get() else {
        return;
    };
    if PendingFrame::encode(LogFrame::Failure(record))
        .is_none_or(|frame| reporter.queue.try_send(frame).is_err())
    {
        add_loss(&reporter.lost, 1);
    }
}

fn observe_panic(info: &std::panic::PanicHookInfo<'_>) {
    let origin = info.location().and_then(FailureOrigin::from_location);
    if !with_callback_scope(|scope| {
        scope.report("adapterPanic", "callback", origin, true);
    }) {
        emit(FailureLogRecord {
            scope: FailureScope::Worker,
            operation: "",
            code: "workerPanic",
            subject: "process",
            origin,
            panic: true,
        });
    }
}

fn with_callback_scope(callback: impl FnOnce(&Scope)) -> bool {
    AT_CALLBACK
        .try_with(|slot| {
            let Ok(current) = slot.try_borrow() else {
                return false;
            };
            if let Some(scope) = current.as_ref() {
                callback(scope);
                true
            } else {
                false
            }
        })
        .unwrap_or(false)
}

#[inline(never)]
pub(crate) fn report_failure(scope: FailureScope<'_>, operation: &str, failure: &AdapterFailure) {
    if REPORTER.get().is_some() {
        emit(FailureLogRecord {
            scope,
            operation,
            code: &failure.code,
            subject: &failure.subject,
            origin: failure.origin(),
            panic: false,
        });
    }
}

pub(crate) fn report_projection_failure(failure: &AdapterFailure) {
    if REPORTER.get().is_some() {
        with_callback_scope(|scope| {
            if scope.projection {
                scope.report(&failure.code, &failure.subject, failure.origin(), false);
            }
        });
    }
}

/// Callback identities live in TLS. The business frame retains only a guard
/// flag, including while running a deeply nested adapter or engine callback.
#[inline(never)]
pub(crate) fn enter_callback(scope: FailureScope<'_>, operation: &str) -> ScopeGuard {
    if REPORTER.get().is_none() {
        return ScopeGuard(false);
    }
    let installed = AT_CALLBACK
        .try_with(|slot| {
            let Ok(mut current) = slot.try_borrow_mut() else {
                return false;
            };
            if current.is_some() {
                return false;
            }
            *current = Scope::new(scope, operation);
            current.is_some()
        })
        .unwrap_or(false);
    ScopeGuard(installed)
}

/// Store only the bounded callback correlation on its own thread. The scope
/// grants no source authority and is independent of the owning panic value.
struct Scope {
    reference: Id,
    operation: Id,
    projection: bool,
}

impl Scope {
    fn new(scope: FailureScope<'_>, operation: &str) -> Option<Self> {
        let (reference, projection) = match scope {
            FailureScope::Job(reference) => (reference, false),
            FailureScope::Projection(reference) => (reference, true),
            FailureScope::Worker => return None,
        };
        Some(Self {
            reference: Id::new(reference)?,
            operation: Id::new(operation)?,
            projection,
        })
    }

    fn report(&self, code: &str, subject: &str, origin: Option<FailureOrigin<'_>>, panic: bool) {
        emit(FailureLogRecord {
            scope: if self.projection {
                FailureScope::Projection(self.reference.as_str())
            } else {
                FailureScope::Job(self.reference.as_str())
            },
            operation: self.operation.as_str(),
            code,
            subject,
            origin,
            panic,
        });
    }
}

pub(crate) struct ScopeGuard(bool);

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        if self.0 {
            let _ = AT_CALLBACK.try_with(|slot| {
                if let Ok(mut current) = slot.try_borrow_mut() {
                    *current = None;
                }
            });
        }
    }
}

struct Id {
    bytes: [u8; ID_BYTES],
    length: usize,
}

impl Id {
    fn new(value: &str) -> Option<Self> {
        let mut bytes = [0; ID_BYTES];
        bytes
            .get_mut(..value.len())?
            .copy_from_slice(value.as_bytes());
        Some(Self {
            bytes,
            length: value.len(),
        })
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.length]).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    #[ignore = "isolated child for the process-wide panic hook"]
    fn panic_hook_fixture() {
        let Some(path) = std::env::var_os("PRISENA_FAILURE_HOOK_TEST_LOG") else {
            return;
        };
        install(File::create(&path).unwrap());
        {
            let _scope = enter_callback(FailureScope::Job("job-42"), "parquet.open.v1");
            assert!(std::panic::catch_unwind(|| panic!("private-value-sentinel")).is_err());
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let bytes = std::fs::read(&path).unwrap();
            if bytes
                .strip_prefix(READY)
                .and_then(LogFrame::decode)
                .is_some()
            {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn native_hook_keeps_the_callback_and_origin_without_retaining_the_payload() {
        let temporary = tempfile::tempdir().unwrap();
        let log = temporary.path().join("panic.log");
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "failure_reporter::tests::panic_hook_fixture",
            ])
            .env("PRISENA_FAILURE_HOOK_TEST_LOG", &log)
            .output()
            .unwrap();
        assert!(result.status.success(), "{:?}", result.status);
        let bytes = std::fs::read(log).unwrap();
        let frame = LogFrame::decode(bytes.strip_prefix(READY).unwrap()).unwrap();
        let LogFrame::Failure(record) = frame else {
            panic!("expected a panic observation from the child");
        };
        assert!(record.panic);
        assert_eq!(record.scope, FailureScope::Job("job-42"));
        assert_eq!(record.operation, "parquet.open.v1");
        assert!(
            record
                .origin
                .unwrap()
                .to_string()
                .contains("failure_reporter.rs:")
        );
        assert!(!String::from_utf8_lossy(&bytes).contains("private-value-sentinel"));
    }
}
