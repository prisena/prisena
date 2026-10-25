//! Included below the native importer's one existing System observer.
use super::*;
use std::backtrace::BacktraceStatus;
use std::error::Error as _;
use std::sync::atomic::AtomicBool;

struct PaidCause {
    dropped: Arc<AtomicBool>,
    _payment: CaptureReservation,
}
impl fmt::Debug for PaidCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PaidCause")
    }
}
impl fmt::Display for PaidCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("original paid source cause")
    }
}
impl std::error::Error for PaidCause {}
impl Drop for PaidCause {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Release);
    }
}
#[test]
fn shared_source_conversion_allocates_zero_and_last_error_keeps_original_paid_cause() {
    let current = Current::new();
    // Control plane/state locks are initialized outside input/error observation.
    current.runtime.progress();
    let q = Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<PaidCause>())
        .unwrap()
        .0
        .pad_to_align()
        .size() as u64;
    let permit = current
        .runtime
        .reserve(ResourceDelta::default().working_bytes(q))
        .unwrap();
    let dropped = Arc::new(AtomicBool::new(false));
    let cause = Arc::new(PaidCause {
        dropped: dropped.clone(),
        _payment: permit,
    });
    let original = Arc::as_ptr(&cause);
    let ((first, last), observed) = observed(|| {
        (
            iceberg::Error::from_shared_source(iceberg::ErrorKind::DataInvalid, cause.clone()),
            iceberg::Error::from_shared_source(
                iceberg::ErrorKind::PreconditionFailed,
                cause.clone(),
            ),
        )
    });
    assert_eq!(observed.requested, 0);
    assert_eq!(observed.count, 0);
    assert_eq!(first.message(), "");
    assert_eq!(first.backtrace().status(), BacktraceStatus::Disabled);
    assert_eq!(last.backtrace().status(), BacktraceStatus::Disabled);
    assert_eq!(first.kind(), iceberg::ErrorKind::DataInvalid);
    assert_eq!(last.kind(), iceberg::ErrorKind::PreconditionFailed);
    assert!(std::ptr::eq(
        first.source().unwrap().downcast_ref::<PaidCause>().unwrap(),
        original
    ));
    assert!(std::ptr::eq(
        last.source().unwrap().downcast_ref::<PaidCause>().unwrap(),
        original
    ));
    drop(cause);
    drop(first);
    assert!(!dropped.load(Ordering::Acquire));
    assert_eq!(current.runtime.progress().working_bytes, q);
    drop(last);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(current.runtime.progress().working_bytes, 0);
    assert_eq!(current.runtime.progress().outstanding_reservations, 0);
}
#[test]
fn default_error_message_context_anyhow_cause_and_display_keep_original_behavior() {
    let original = iceberg::Error::new(iceberg::ErrorKind::Unexpected, "default message")
        .with_context("path", "fixture")
        .with_source(std::io::Error::other("original IO cause"));
    assert_eq!(original.message(), "default message");
    assert_eq!(original.kind(), iceberg::ErrorKind::Unexpected);
    assert_eq!(
        original
            .source()
            .unwrap()
            .downcast_ref::<std::io::Error>()
            .unwrap()
            .kind(),
        std::io::ErrorKind::Other
    );
    assert_eq!(
        original.to_string(),
        "Unexpected, context: { path: fixture } => default message, source: original IO cause"
    );
}
