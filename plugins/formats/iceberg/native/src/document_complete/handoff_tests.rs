//! Shared-owner allocation/order tests with a finite typed current-control probe.
//! This does not mint a real Open/Query/projection account or publish a Session.
use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Payment {
    bytes: usize,
    live: Arc<AtomicUsize>,
}
impl Drop for Payment {
    fn drop(&mut self) {
        self.live.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}
struct Current {
    limit: usize,
    live: Arc<AtomicUsize>,
    calls: usize,
    checkpoints: usize,
    stop_at: usize,
}
impl CompleteControl for Current {
    type Error = &'static str;
    type Permit = Payment;
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        self.checkpoints += 1;
        if self.checkpoints == self.stop_at {
            Err("canceled")
        } else {
            Ok(())
        }
    }
    fn reserve_working(&mut self, bytes: u64) -> Result<Payment, Self::Error> {
        self.calls += 1;
        let bytes = usize::try_from(bytes).unwrap();
        if bytes > self.limit {
            return Err("budget");
        }
        self.live.fetch_add(bytes, Ordering::AcqRel);
        Ok(Payment {
            bytes,
            live: self.live.clone(),
        })
    }
}
fn current(limit: usize) -> Current {
    Current {
        limit,
        live: Arc::new(AtomicUsize::new(0)),
        calls: 0,
        checkpoints: 0,
        stop_at: usize::MAX,
    }
}
fn encoded() -> (Encoded<Payment>, Arc<AtomicUsize>) {
    let bytes = b"exact prepaid encoding".to_vec();
    let live = Arc::new(AtomicUsize::new(bytes.capacity()));
    (
        Encoded {
            _payment: Payment {
                bytes: bytes.capacity(),
                live: live.clone(),
            },
            bytes,
        },
        live,
    )
}

#[test]
fn exact_shared_owner_quote_moves_original_bytes_and_both_payments_through_last_alias() {
    let (encoded, original_live) = encoded();
    let ptr = encoded.bytes().as_ptr();
    let (quote, quote_bytes, quote_allocations) = crate::ocf_import::observe_test_requests(
        Encoded::<Payment>::response_owner_bytes::<Payment>,
    );
    let q = quote.unwrap();
    assert_eq!((quote_bytes, quote_allocations), (0, 0));
    let mut current = current(q);
    let current_live = current.live.clone();
    let (result, requested, allocations) =
        crate::ocf_import::observe_test_requests(|| encoded.into_payload(&mut current));
    let payload = result.unwrap();
    assert_eq!(
        (requested, allocations),
        (q, 1),
        "actual shared owner Layout matches its prior quote"
    );
    assert_eq!(current.calls, 1);
    assert_eq!(current_live.load(Ordering::Acquire), q);
    assert_eq!(payload.as_slice().as_ptr(), ptr);
    let (alias, requested, allocations) =
        crate::ocf_import::observe_test_requests(|| payload.clone());
    assert_eq!(
        (requested, allocations),
        (0, 0),
        "owned payload aliasing reuses the original Arc"
    );
    drop(payload);
    drop(current);
    assert!(original_live.load(Ordering::Acquire) > 0);
    assert_eq!(current_live.load(Ordering::Acquire), q);
    assert_eq!(alias.as_slice(), b"exact prepaid encoding");
    drop(alias);
    assert_eq!(original_live.load(Ordering::Acquire), 0);
    assert_eq!(current_live.load(Ordering::Acquire), 0);
}

#[test]
fn q_minus_one_and_current_checkpoint_stop_keep_the_original_owning_failure() {
    let q = Encoded::<Payment>::response_owner_bytes::<Payment>().unwrap();
    for (limit, stop_at, cause, expected_calls) in [
        (q - 1, usize::MAX, "budget", 1),
        (q, 1, "canceled", 0),
        (q, 2, "canceled", 1),
    ] {
        let (encoded, original_live) = encoded();
        let ptr = encoded.bytes().as_ptr();
        let mut current = current(limit);
        current.stop_at = stop_at;
        let current_live = current.live.clone();
        let (result, requested, allocations) =
            crate::ocf_import::observe_test_requests(|| encoded.into_payload(&mut current));
        let failed = result.unwrap_err();
        assert_eq!(
            (requested, allocations),
            (0, 0),
            "refusal precedes the shared owner allocation"
        );
        assert!(matches!(failed.cause(), ProjectionFailure::Current(value) if *value == cause));
        assert_eq!(current.calls, expected_calls);
        assert_eq!(failed.bytes().as_ptr(), ptr);
        assert!(original_live.load(Ordering::Acquire) > 0);
        assert_eq!(current_live.load(Ordering::Acquire), 0);
        drop(failed);
        assert_eq!(original_live.load(Ordering::Acquire), 0);
    }
}

#[test]
fn source_paid_encoding_cannot_borrow_a_fake_open_receiver_from_a_fixture_control() {
    use prisena_capture::{CaptureLimits, CaptureRuntime, ResourceDelta};
    let runtime = CaptureRuntime::new(
        "receiver-refusal-fixture",
        CaptureLimits {
            retained_bytes: 128,
            accounted_high_water_bytes: 256,
            metadata_source_read_bytes: 128,
            witnessed_subjects: 1,
            provider_paths: 1,
            opaque_handles: 1,
            deadline_millis: 1000,
            max_blocking_tasks: 1,
            max_open_subjects: 1,
        },
    )
    .unwrap();
    let original = runtime
        .reserve(ResourceDelta::default().working_bytes(8))
        .unwrap();
    let bytes = b"original".to_vec();
    assert_eq!(bytes.capacity(), 8);
    let encoded = Encoded {
        bytes,
        _payment: original,
    };
    let ptr = encoded.bytes().as_ptr();
    let (quote, allocated, requests) =
        crate::ocf_import::observe_test_requests(|| encoded.open_response_bytes());
    assert!(quote.unwrap() > encoded.bytes().len());
    assert_eq!((allocated, requests), (0, 0));
    let mut fixture = OriginalCaptureControl::fixture(runtime.clone());
    let failed = encoded.into_open_payload(&mut fixture).unwrap_err();
    assert!(matches!(
        failed.cause(),
        ProjectionFailure::Current(OpenHandoffCause::MissingOpenReceiver)
    ));
    assert_eq!(failed.bytes().as_ptr(), ptr);
    assert_eq!(runtime.progress().working_bytes, 8);
    // A refusal is the same owning encoding, not a new allocation or a detached
    // permit. Recovery and a legitimate subsequent attempt retain its identity.
    let (encoded, allocated, requests) =
        crate::ocf_import::observe_test_requests(|| failed.into_encoded());
    assert_eq!((allocated, requests), (0, 0));
    assert_eq!(encoded.bytes().as_ptr(), ptr);
    assert_eq!(runtime.progress().working_bytes, 8);
    assert!(runtime.request_cancel());
    let (result, allocated, requests) =
        crate::ocf_import::observe_test_requests(|| encoded.into_open_payload(&mut fixture));
    assert_eq!((allocated, requests), (0, 0));
    let failed = result.unwrap_err();
    assert!(matches!(
        failed.cause(),
        ProjectionFailure::Current(OpenHandoffCause::Current(SourceControlFailure::Runtime(
            prisena_capture::CaptureFailure::Canceled
        )))
    ));
    assert_eq!(failed.bytes().as_ptr(), ptr);
    assert_eq!(runtime.progress().working_bytes, 8);
    drop(failed);
    assert_eq!(runtime.progress().working_bytes, 0);
}
