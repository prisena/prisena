use super::*;
use crate::metadata_adapter::FailureClass;
use crate::row_runtime::members::Error as MemberError;
use prisena_capture::{CaptureFailure, CaptureLimits, ResourceAxis, ResourceDelta};

fn captured_rows_failure(
    cause: MemberError,
) -> (
    CaptureRuntime,
    SnapshotCaptureFailure<SourceControlFailure, CaptureReservation>,
) {
    let bytes = u64::try_from(size_of::<
        FailurePayload<SourceControlFailure, CaptureReservation>,
    >())
    .unwrap();
    let runtime = CaptureRuntime::new(
        "captured-member-classification",
        CaptureLimits {
            retained_bytes: 1,
            accounted_high_water_bytes: bytes,
            metadata_source_read_bytes: 1,
            witnessed_subjects: 1,
            provider_paths: 1,
            opaque_handles: 1,
            deadline_millis: 60_000,
            max_blocking_tasks: 1,
            max_open_subjects: 1,
        },
    )
    .unwrap();
    let wrapper = runtime
        .reserve(ResourceDelta::default().working_bytes(bytes))
        .unwrap();
    let failure = captured_failure(
        Cause::Rows(cause),
        Partial::default(),
        runtime.clone(),
        wrapper,
    );
    assert_eq!(runtime.progress().working_bytes, bytes);
    (runtime, failure)
}

fn assert_outcome(cause: MemberError, expected: AdapterFailure) {
    let (runtime, failure) = captured_rows_failure(cause);
    let (class, bytes, requests) =
        crate::ocf_import::observe_test_requests(|| failure.classification());
    assert_eq!(
        (bytes, requests),
        (0, 0),
        "classification only borrows causes"
    );
    assert_eq!(class.outcome(), expected);
    assert!(runtime.progress().working_bytes > 0);
    drop(failure);
    assert_eq!(runtime.progress().working_bytes, 0);
    assert_eq!(runtime.progress().outstanding_reservations, 0);
}

#[test]
fn captured_member_current_keeps_cancellation_deadline_and_budget_outcomes() {
    for (cause, expected) in [
        (CaptureFailure::Canceled, AdapterFailure::canceled()),
        (
            CaptureFailure::DeadlineExceeded { limit_millis: 1 },
            AdapterFailure::new("openDeadlineExceeded", "iceberg"),
        ),
        (
            CaptureFailure::LimitExceeded {
                axis: ResourceAxis::AccountedHighWaterBytes,
                limit: 1,
                attempted: 2,
            },
            AdapterFailure::new("icebergBudgetExceeded", "iceberg-metadata"),
        ),
    ] {
        assert_outcome(
            MemberError::Current(SourceControlFailure::Runtime(cause)),
            expected,
        );
    }
    let expected = AdapterFailure::new("sourceReleased", "original-current-member");
    assert_outcome(
        MemberError::Current(SourceControlFailure::Current(expected.clone())),
        expected,
    );
}

#[test]
fn captured_member_source_borrows_and_preserves_the_exact_original_adapter_dto() {
    for code in ["sourceChanged", "sourceUnavailable", "sourceTreeNotFound"] {
        let original = AdapterFailure::new(code, "original-held-member");
        let (runtime, failure) = captured_rows_failure(MemberError::Source(original.clone()));
        let FailureKind::Captured { payload, .. } = &failure.inner else {
            panic!("actual captured failure required")
        };
        let Cause::Rows(MemberError::Source(held)) = &payload.cause else {
            panic!("actual original source DTO required")
        };
        let (class, bytes, requests) =
            crate::ocf_import::observe_test_requests(|| failure.classification());
        assert_eq!((bytes, requests), (0, 0));
        let FailureClass::Adapter(borrowed) = class else {
            panic!("source DTO must not be classified as Unsupported")
        };
        assert!(std::ptr::eq(borrowed, held));
        assert_eq!(borrowed, &original);
        assert_eq!(FailureClass::Adapter(borrowed).outcome(), original);
        drop(failure);
        assert_eq!(runtime.progress().working_bytes, 0);
        assert_eq!(runtime.progress().outstanding_reservations, 0);
    }
}

#[test]
fn captured_member_reference_preserves_current_and_allocation_but_refusals_stay_unsupported() {
    let original = AdapterFailure::new("sourceChanged", "original-reference-checkpoint");
    assert_outcome(
        MemberError::Reference(ReferenceError::Current(SourceControlFailure::Current(
            original.clone(),
        ))),
        original,
    );
    assert_outcome(
        MemberError::Reference(ReferenceError::Current(SourceControlFailure::Runtime(
            CaptureFailure::Canceled,
        ))),
        AdapterFailure::canceled(),
    );
    assert_outcome(
        MemberError::Reference(ReferenceError::Allocation),
        AdapterFailure::new("icebergBudgetExceeded", "iceberg-metadata"),
    );
    for cause in [
        MemberError::Reference(ReferenceError::Invalid("foreign reference")),
        MemberError::Refused("unsupported Parquet member profile"),
    ] {
        assert_outcome(cause, FailureClass::Unsupported.outcome());
    }
}
