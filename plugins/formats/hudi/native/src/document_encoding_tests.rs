use super::*;
use std::cell::Cell;
fn overview() -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        session_id: "s".into(),
        source_name: "schema".into(),
        source_path: "/s".into(),
        source_revision: "source-only".into(),
        file_size: None,
        modified_at: None,
        warnings: Vec::new(),
        query_columns: Vec::new(),
        query_tables: Vec::new(),
        query_catalog: None,
    }
}
fn document() -> InspectionDocumentV1 {
    InspectionDocumentV1::new(
        "Schema",
        Vec::new(),
        vec![page(
            "schema".into(),
            "Schema".into(),
            vec![facts(
                "Evidence",
                vec![KeyValueRow::new("Source", Value::text("declared only"))],
                BlockProvenance::DecoderNative,
            )],
        )],
    )
}
#[test]
fn exact_and_one_less_combined_result_are_decided_before_encoded_vec_constructor() {
    let bytes = encode_open(overview(), document(), RESULT_BYTES as u64, || Ok(())).unwrap();
    CONSTRUCTORS.with(|n| n.set(0));
    assert_eq!(
        encode_open(overview(), document(), bytes.len() as u64, || Ok(())).unwrap(),
        bytes
    );
    assert_eq!(CONSTRUCTORS.with(Cell::get), 1);
    CONSTRUCTORS.with(|n| n.set(0));
    assert_eq!(
        encode_open(overview(), document(), bytes.len() as u64 - 1, || Ok(()))
            .unwrap_err()
            .code,
        "resultTooLarge"
    );
    assert_eq!(CONSTRUCTORS.with(Cell::get), 0);
}
#[test]
fn counting_and_encoding_each_preserve_every_original_cancel_prefix_without_retry() {
    let calls = Cell::new(0);
    encode_open(overview(), document(), RESULT_BYTES as u64, || {
        calls.set(calls.get() + 1);
        Ok(())
    })
    .unwrap();
    for stop in 1..=calls.get() {
        let mut original = Some(AdapterFailure::new("originalCancel", "encoder-prefix"));
        let ptr = original.as_ref().unwrap().code.as_ptr();
        let seen = Cell::new(0);
        let error = encode_open(overview(), document(), RESULT_BYTES as u64, || {
            seen.set(seen.get() + 1);
            if seen.get() == stop {
                Err(original.take().unwrap())
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        assert_eq!(error.code.as_ptr(), ptr);
        assert_eq!(seen.get(), stop);
    }
}
#[test]
fn one_counted_vec_reservation_failure_is_error_and_not_partial_success() {
    // Call the real second-pass Vec constructor only after an independent count.
    // Existing model and initial public error/callback owners are outside this
    // requested-Layout observation, not claimed as produced/paid by the helper.
    let value = OpenDocumentResultV1::new(overview(), document());
    let expected = pass(&value, RESULT_BYTES, None, &mut || Ok(())).unwrap();
    let (result, peak, _) =
        crate::test_alloc::measure_with_failure(1, || allocate_output(expected));
    assert!(result.is_err());
    assert!(peak as u64 <= working_quote().unwrap() + crate::error_working_quote());
}
