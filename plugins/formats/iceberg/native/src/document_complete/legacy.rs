//! Fund the unchanged legacy renderer through the actual current projection.
//! Complete Sessions retain their original JSON without reopening any source.
use super::*;
use crate::document;

fn quote(
    inspection: &IcebergInspection,
    raw: &[u8],
    section: Option<document::Section>,
    offset: u32,
) -> Result<WorkingQuote, Refusal> {
    let mut budget = Budget::default();
    budget.shell()?;
    budget.storage::<DocumentPageResultV1>(1)?;
    budget.storage::<KeyValueRow>(5)?;
    budget.storage::<Value>(5)?;
    // Existing fixed shell/coverage/navigation literals, IDs and decimal offsets.
    for n in [128, 256, 256, 128, 64, 64, 64, 64] {
        budget.text(n)?;
    }
    budget.descriptor()?; // coverage's original JSON link
    budget.descriptor()?; // raw next/previous descriptors
    budget.descriptor()?;
    match section {
        Some(section) => {
            let d = document::legacy_dimensions(inspection, section, offset)
                .map_err(|_| Refusal::InvalidWindow)?;
            // Vec::collect's outer row vector may grow4/8/16/32; pay all
            // requests with2*32 slots. Each row has exactly2 Value slots.
            budget.storage::<Vec<Value>>(64)?;
            budget.storage::<Value>(d.rows * 2)?;
            budget.storage::<TableColumn>(2)?;
            budget.text(128)?;
            budget.text(128)?;
            budget.operation()?;
            budget.operation()?;
            budget.model = plus(budget.model, d.temporary_requests)?;
            budget.model = plus(budget.model, d.iterator_bytes)?;
            // These source cells are encoded ONCE. Budget::text's eight-copy
            // envelope is for descriptors/validator copies, not32 large cells.
            budget.model = plus(budget.model, times(8, d.rendered_text)?)?;
            budget.strings = plus(budget.strings, times(6, d.rendered_text)?)?;
        }
        None => {
            let code =
                document::legacy_raw_code_bytes(raw, offset).map_err(|_| Refusal::InvalidWindow)?;
            budget.model = plus(budget.model, times(8, code.max(8))?)?;
            budget.strings = plus(budget.strings, times(6, code)?)?;
        }
    }
    budget.finish()
}
pub(crate) fn legacy_page<C: CompleteControl>(
    snapshot: &RetainedSnapshot,
    section: Option<document::Section>,
    offset: u32,
    control: &mut C,
) -> Result<Projection<DocumentPageResultV1, C::Permit>, ProjectionFailure<C::Error>> {
    let raw = snapshot
        .captured_metadata()
        .map_err(|_| ProjectionFailure::Refused(Refusal::InconsistentCapture))?;
    project(snapshot.inspection(), raw, section, offset, control)
}
fn project<C: CompleteControl>(
    inspection: &IcebergInspection,
    raw: &[u8],
    section: Option<document::Section>,
    offset: u32,
    control: &mut C,
) -> Result<Projection<DocumentPageResultV1, C::Permit>, ProjectionFailure<C::Error>> {
    let quote = quote(inspection, raw, section, offset).map_err(ProjectionFailure::Refused)?;
    control.checkpoint().map_err(ProjectionFailure::Current)?;
    let payment = control
        .reserve_working(quote.total as u64)
        .map_err(ProjectionFailure::Current)?;
    control.checkpoint().map_err(ProjectionFailure::Current)?;
    let page = match section {
        Some(section) => document::section(inspection, section, offset),
        None => document::raw(raw, offset),
    }
    .map_err(|_| ProjectionFailure::Refused(Refusal::InvalidWindow))?;
    control.checkpoint().map_err(ProjectionFailure::Current)?;
    Ok(Projection {
        value: DocumentPageResultV1::new(page),
        quote,
        payment,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source_control::OriginalCaptureControl;
    use prisena_capture::{CaptureLimits, CaptureRuntime};
    fn current(bytes: u64) -> CaptureRuntime {
        CaptureRuntime::new(
            "legacy-current-projection-fixture",
            CaptureLimits {
                retained_bytes: bytes,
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
        .unwrap()
    }
    fn inspection(raw: &[u8]) -> IcebergInspection {
        prisena_iceberg::inspect(raw, || Ok::<_, std::convert::Infallible>(())).unwrap()
    }
    fn properties() -> Vec<u8> {
        let mut properties = serde_json::Map::new();
        for index in 0..70 {
            properties.insert(
                format!("{index:03}-{}", "skipped-key".repeat(20)),
                Json::String(if index < 5 {
                    "large-original".repeat(320)
                } else {
                    "\u{0000}\u{007f}\u{0080}escaped".repeat(8)
                }),
            );
        }
        let raw = serde_json::to_vec(&serde_json::json!({
            "format-version":2,
            "schemas":[{"type":"struct","schema-id":0,"fields":[]}],
            "current-schema-id":0,
            "partition-specs":[{"spec-id":0,"fields":[]}],
            "default-spec-id":0,
            "sort-orders":[{"order-id":0,"fields":[]}],
            "default-sort-order-id":0,
            "properties":properties
        }))
        .unwrap();
        assert!(raw.len() <= prisena_iceberg::MAX_METADATA_BYTES);
        raw
    }
    #[test]
    fn original_legacy_full_serialization_skipped_keys_and_raw_windows_are_prepaid_without_quote_allocations()
     {
        let raw = properties();
        let inspection = inspection(&raw);
        for (section, offset) in [
            (Some(document::Section::Properties), 0),
            (Some(document::Section::Properties), 32),
            (Some(document::Section::Properties), 64),
            (None, 0),
            (None, 8192),
        ] {
            let (q, requested, allocations) = crate::ocf_import::observe_test_requests(|| {
                quote(&inspection, &raw, section, offset)
            });
            let q = q.unwrap();
            assert_eq!((requested, allocations), (0, 0), "borrowed source quote");
            let runtime = current(q.total as u64);
            let _ = runtime.progress();
            let mut control = OriginalCaptureControl::fixture(runtime.clone());
            let (value, requested, _) = crate::ocf_import::observe_test_requests(|| {
                project(&inspection, &raw, section, offset, &mut control)
                    .unwrap()
                    .encode()
                    .unwrap()
            });
            assert!(
                requested <= q.total,
                "actual legacy constructor+validator+encoding requests {requested} <= {q:?}"
            );
            assert_eq!(runtime.progress().working_bytes, q.total as u64);
            let decoded: DocumentPageResultV1 = serde_json::from_slice(value.bytes()).unwrap();
            decoded.validate().unwrap();
            drop(decoded);
            drop(value);
            assert_eq!(runtime.progress().working_bytes, 0);
            assert_eq!(runtime.progress().outstanding_reservations, 0);
        }
    }
    #[test]
    fn legacy_q_minus_one_refuses_before_model_and_keeps_no_working_owner() {
        let raw = properties();
        let inspection = inspection(&raw);
        let q = quote(&inspection, &raw, Some(document::Section::Properties), 32).unwrap();
        let runtime = current(q.total as u64 - 1);
        let _ = runtime.progress();
        let mut control = OriginalCaptureControl::fixture(runtime.clone());
        let (result, requested, allocations) = crate::ocf_import::observe_test_requests(|| {
            project(
                &inspection,
                &raw,
                Some(document::Section::Properties),
                32,
                &mut control,
            )
        });
        assert!(matches!(result, Err(ProjectionFailure::Current(_))));
        assert_eq!((requested, allocations), (0, 0));
        assert_eq!(runtime.progress().working_bytes, 0);
    }
}
