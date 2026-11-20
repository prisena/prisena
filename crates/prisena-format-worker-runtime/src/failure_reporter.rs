//! Best-effort records for the native Worker process. No log I/O occurs on
//! adapter threads, in the panic hook, or under the runtime state lock.

use std::cell::RefCell;
use std::fs::File;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, OnceLock};

use prisena_worker_diagnostics::failure_log::{
    CallbackPermit, DevelopmentText, FailureLogRecord, FailureOrigin, FailureScope, LogFrame,
    MAX_FRAME_BYTES, READY,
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

impl Reporter {
    fn offer(&self, frame: Option<PendingFrame>) {
        if frame.is_none_or(|frame| self.queue.try_send(frame).is_err()) {
            add_loss(&self.lost, 1);
        }
    }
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
    if let Some(reporter) = REPORTER.get() {
        reporter.offer(PendingFrame::encode(LogFrame::Failure(record)));
    }
}

fn observe_panic(info: &std::panic::PanicHookInfo<'_>) {
    let origin = info.location().and_then(FailureOrigin::from_location);
    if !with_callback_scope(|scope| {
        scope.report("adapterPanic", "callback", origin, Some(info));
    }) {
        emit(FailureLogRecord {
            scope: FailureScope::Worker,
            operation: "",
            code: "workerPanic",
            subject: "process",
            origin,
            panic: true,
            detail: None,
        });
    }
}

#[cfg(feature = "developer-detail")]
pub fn development_note(render: impl FnOnce(&mut dyn std::fmt::Write) -> std::fmt::Result) {
    use prisena_worker_diagnostics::failure_log::encode_note;

    if let Some(reporter) = REPORTER.get() {
        with_callback_scope(|scope| {
            let Some(permit) = scope.permit() else {
                return;
            };
            let mut bytes = [0; MAX_FRAME_BYTES];
            // Broken formatting is a diagnostic loss, independent of the Job.
            let length = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                encode_note(
                    &mut bytes,
                    scope.reference(),
                    scope.operation.as_str(),
                    permit,
                    false,
                    render,
                )
            }))
            .ok()
            .flatten();
            reporter.offer(length.map(|length| PendingFrame { bytes, length }));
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
            detail: None,
        });
    }
}

pub(crate) fn report_projection_failure(failure: &AdapterFailure) {
    if REPORTER.get().is_some() {
        with_callback_scope(|scope| {
            if scope.projection {
                scope.report(&failure.code, &failure.subject, failure.origin(), None);
            }
        });
    }
}

/// Callback identities live in TLS. The business frame retains only a guard
/// flag, including while running a deeply nested adapter or engine callback.
#[inline(never)]
pub(crate) fn enter_callback(
    scope: FailureScope<'_>,
    operation: &str,
    permit: Option<CallbackPermit<'_>>,
) -> ScopeGuard {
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
            *current = Scope::new(scope, operation, permit);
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
    #[cfg(feature = "developer-detail")]
    permit: Option<LocalPermit>,
}

#[cfg(feature = "developer-detail")]
enum LocalPermit {
    Job(u64),
    Projection(Id),
}

impl Scope {
    fn new(
        scope: FailureScope<'_>,
        operation: &str,
        permit: Option<CallbackPermit<'_>>,
    ) -> Option<Self> {
        let (reference, projection) = match scope {
            FailureScope::Job(reference) => (reference, false),
            FailureScope::Projection(reference) => (reference, true),
            FailureScope::Worker => return None,
        };
        #[cfg(not(feature = "developer-detail"))]
        let _ = permit;
        Some(Self {
            reference: Id::new(reference)?,
            operation: Id::new(operation)?,
            projection,
            #[cfg(feature = "developer-detail")]
            permit: match permit {
                Some(CallbackPermit::Job(request)) => Some(LocalPermit::Job(request)),
                Some(CallbackPermit::Projection(transfer)) => {
                    Id::new(transfer).map(LocalPermit::Projection)
                }
                None => None,
            },
        })
    }

    fn reference(&self) -> FailureScope<'_> {
        if self.projection {
            FailureScope::Projection(self.reference.as_str())
        } else {
            FailureScope::Job(self.reference.as_str())
        }
    }

    #[cfg(feature = "developer-detail")]
    fn permit(&self) -> Option<CallbackPermit<'_>> {
        match self.permit.as_ref()? {
            LocalPermit::Job(request) => Some(CallbackPermit::Job(*request)),
            LocalPermit::Projection(transfer) => {
                Some(CallbackPermit::Projection(transfer.as_str()))
            }
        }
    }

    fn report(
        &self,
        code: &str,
        subject: &str,
        origin: Option<FailureOrigin<'_>>,
        panic: Option<&std::panic::PanicHookInfo<'_>>,
    ) {
        let mut observation = FailureLogRecord {
            scope: self.reference(),
            operation: self.operation.as_str(),
            code,
            subject,
            origin,
            panic: panic.is_some(),
            detail: None,
        };
        let Some(reporter) = REPORTER.get() else {
            return;
        };
        if let Some(detail) = self.panic_detail(panic) {
            observation.detail = Some(detail);
            if let Some(frame) = PendingFrame::encode(LogFrame::Failure(observation)) {
                reporter.offer(Some(frame));
                return;
            }
            // Preserve the location if the optional detail does not fit.
            observation.detail = None;
        }
        reporter.offer(PendingFrame::encode(LogFrame::Failure(observation)));
    }

    fn panic_detail<'a>(
        &'a self,
        info: Option<&'a std::panic::PanicHookInfo<'_>>,
    ) -> Option<DevelopmentText<'a>> {
        #[cfg(feature = "developer-detail")]
        {
            let permit = self.permit()?;
            let message = info?.payload_as_str().filter(|text| !text.is_empty())?;
            Some(DevelopmentText {
                permit,
                message,
                truncated: false,
            })
        }
        #[cfg(not(feature = "developer-detail"))]
        {
            let _ = info;
            None
        }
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
    fn a_full_sender_reports_loss_without_waiting() {
        let (queue, receiver) = sync_channel(1);
        let reporter = Reporter {
            queue,
            lost: Arc::new(AtomicU64::new(0)),
        };
        let frame = || PendingFrame::encode(LogFrame::Lost(1));
        reporter.offer(frame());
        reporter.offer(frame());
        assert_eq!(reporter.lost.load(Ordering::Relaxed), 1);
        assert!(receiver.try_recv().is_ok());
        reporter.offer(frame());
        assert!(receiver.try_recv().is_ok());
    }

    #[test]
    #[ignore = "isolated child for the process-wide panic hook"]
    fn panic_hook_fixture() {
        let Some(path) = std::env::var_os("PRISENA_FAILURE_HOOK_TEST_LOG") else {
            return;
        };
        install(File::create(&path).unwrap());
        {
            let _scope = enter_callback(FailureScope::Job("job-41"), "parquet.open.v1", None);
            let evaluated = std::cell::Cell::new(false);
            crate::development_note!("unknown grant {}", {
                evaluated.set(true);
                "sentinel"
            });
            assert!(!evaluated.get());
        }
        {
            let _scope = enter_callback(
                FailureScope::Job("job-42"),
                "parquet.open.v1",
                Some(CallbackPermit::Job(7)),
            );
            crate::development_note!("bounded note {}", 9);
            assert!(std::panic::catch_unwind(|| panic!("private-value-sentinel")).is_err());
            assert!(
                std::panic::catch_unwind(|| std::panic::panic_any(String::from("owned\ntext")))
                    .is_err()
            );
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        let expected_lines = if cfg!(feature = "developer-detail") {
            4
        } else {
            3
        };
        loop {
            let bytes = std::fs::read(&path).unwrap();
            if bytes.iter().filter(|&&byte| byte == b'\n').count() == expected_lines {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn native_hook_borrows_detail_only_in_a_development_build() {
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
        let mut frames = bytes
            .strip_prefix(READY)
            .unwrap()
            .split_inclusive(|&byte| byte == b'\n')
            .map(|line| LogFrame::decode(line).unwrap());
        if cfg!(feature = "developer-detail") {
            let Some(LogFrame::DevelopmentNote(note)) = frames.next() else {
                panic!("expected a development note from the child");
            };
            assert_eq!(note.scope, FailureScope::Job("job-42"));
            assert_eq!(note.text.message, "bounded note 9");
        }
        for expected in ["private-value-sentinel", "owned\\ntext"] {
            let Some(LogFrame::Failure(record)) = frames.next() else {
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
            assert_eq!(
                record.detail.map(|detail| detail.message),
                cfg!(feature = "developer-detail").then_some(expected),
            );
        }
        assert!(frames.next().is_none());
    }
}
