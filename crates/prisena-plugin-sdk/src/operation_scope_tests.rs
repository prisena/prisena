use std::cell::Cell;

use datafusion::arrow::array::{ArrayRef, Int32Array};
use datafusion::arrow::error::ArrowError;
use datafusion::arrow::record_batch::RecordBatchIterator;

use super::*;
use crate::local_source::tests::{observed, scratch};
use crate::session_admission::SessionAdmission;

#[test]
fn session_and_window_refusals_precede_source_access() {
    let store = SessionStore::new(Arc::new(SessionAdmission::default()));
    let policy = AdapterReadPolicy {
        session_retained_mib: 1,
        process_retained_mib: 1,
        process_sessions: 1,
        open_deadline_seconds: 30,
        evidence_window_rows: 10,
    };
    store.publish("s", "owner", 0, policy, ()).unwrap();
    for (id, window, expected) in [
        ("absent", None, "unknownSession"),
        ("s", None, "sessionOwnerMismatch"),
        ("s", Some("other"), "sessionOwnerMismatch"),
        ("s", Some("owner"), "sourceUnavailable"),
    ] {
        let result = bind_local_file_session(&store, id, window, None, "preview", |_| {
            panic!("a refused binding must not inspect Session source facts")
        });
        let failure = result.unwrap_err();
        assert_eq!(
            (failure.code.as_str(), failure.subject.as_str()),
            (expected, "preview")
        );
    }
}

fn batch(values: Vec<i32>) -> RecordBatch {
    RecordBatch::try_from_iter([("id", Arc::new(Int32Array::from(values)) as ArrayRef)]).unwrap()
}

#[test]
fn a_range_requires_admission_before_reading_and_before_delivery() {
    let path = scratch("gated-range", b"source");
    let source = observed(&path);
    let refused = AdapterFailure::new("sourceUnavailable", "source");
    let result = read_gated_range(
        &source,
        20..30,
        || Err(refused.clone()),
        || panic!("the read was refused before touching the descriptor"),
    );
    assert_eq!(result.unwrap_err(), refused);

    let result = read_gated_range(&source, 0..2, || Ok(()), || Err(AdapterFailure::canceled()));
    assert_eq!(result.unwrap_err(), AdapterFailure::canceled());
    let bytes = read_gated_range(&source, 0..2, || Ok(()), || Ok(())).unwrap();
    assert_eq!(&bytes[..], b"so");
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn window_skips_slices_and_stops_at_the_limit() {
    let path = scratch("live-window", b"file");
    let source = observed(&path);
    let first = batch(vec![0, 1, 2, 3]);
    let schema = first.schema();
    let decoded = Cell::new(0);
    let reader = RecordBatchIterator::new(
        [Ok(first), Ok(batch(vec![4, 5])), Ok(batch(vec![6, 7]))]
            .into_iter()
            .inspect(|_| decoded.set(decoded.get() + 1)),
        schema,
    );
    let rows = read_batch_window(
        reader,
        3,
        2,
        || Ok(()),
        &source,
        |_| panic!("valid batches"),
    )
    .unwrap();
    assert_eq!(rows, [batch(vec![3]), batch(vec![4])]);
    assert_eq!(decoded.get(), 2);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn a_streamed_window_is_lazy_and_preserves_the_first_failure() {
    let probes = Cell::new(0);
    let original = AdapterFailure::new("avroReadFailed", "preview");
    let reader = [
        Ok(batch(vec![0, 1, 2])),
        Err(original.clone()),
        Ok(batch(vec![3])),
    ]
    .into_iter()
    .inspect(|_| probes.set(probes.get() + 1));
    let mut window = batch_window(reader, 1, 4);
    assert_eq!(probes.get(), 0);
    assert_eq!(window.next().unwrap().unwrap(), batch(vec![1, 2]));
    assert_eq!(probes.get(), 1);
    assert_eq!(window.next().unwrap().unwrap_err(), original);
    assert!(window.next().is_none());
    assert_eq!(probes.get(), 2);
}

#[test]
fn a_refused_checkpoint_stops_the_window_at_the_current_batch() {
    let path = scratch("cancel-window", b"file");
    let source = observed(&path);
    for refusal in [
        AdapterFailure::canceled(),
        AdapterFailure::operation_memory_limit(),
    ] {
        let first = batch(vec![0]);
        let schema = first.schema();
        let decoded = Cell::new(0);
        let reader = RecordBatchIterator::new(
            [Ok(first), Ok(batch(vec![1]))].into_iter().inspect(|_| {
                decoded.set(decoded.get() + 1);
            }),
            schema,
        );
        let error = read_batch_window(
            reader,
            0,
            2,
            || {
                if decoded.get() == 0 {
                    Ok(())
                } else {
                    Err(refusal.clone())
                }
            },
            &source,
            |_| panic!("the checkpoint keeps its refusal"),
        )
        .unwrap_err();
        assert_eq!(error, refusal);
        assert_eq!(decoded.get(), 1);
    }
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn a_decode_failure_uses_the_observed_revision_failure_if_present() {
    let path = scratch("changed-window", b"file");
    let source = observed(&path);
    let read_failure = || {
        let reader = RecordBatchIterator::new(
            [Err(ArrowError::ParseError(
                "the decoder refused the bytes".into(),
            ))],
            batch(vec![0]).schema(),
        );
        read_batch_window(
            reader,
            0,
            1,
            || Ok(()),
            &source,
            |cause| {
                assert!(matches!(cause, ArrowError::ParseError(_)));
                AdapterFailure::new("previewFailed", "csv")
            },
        )
        .unwrap_err()
    };
    assert_eq!(read_failure(), AdapterFailure::new("previewFailed", "csv"));
    std::fs::write(&path, b"changed contents").unwrap();
    assert_eq!(
        read_failure(),
        AdapterFailure::new("sourceChanged", "revision")
    );
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}
