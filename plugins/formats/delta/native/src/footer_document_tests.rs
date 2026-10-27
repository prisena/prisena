//! Trusted writer construction precedes the measured source-model operation.
//! This memory-only unit fixture grants no native descriptor or Session authority.
use super::*;
use crate::checked_rows::query_validation::tests::{Requests, observed};
use bytes::Bytes;
use deltalake_core::datafusion::execution::TaskContext;
use deltalake_core::parquet::{
    basic::Compression,
    data_type::Int64Type,
    file::{
        properties::{EnabledStatistics, WriterProperties},
        writer::SerializedFileWriter,
    },
    schema::parser::parse_message_type,
};
use prisena_parquet_admission::physical::{
    self, ExactRangeSource, PhysicalControl, RangeLimits, RangePurpose,
};
use prisena_plugin_sdk::query_funding::{FundingError, QueryPlanningOwner};
use std::{
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[derive(Clone)]
struct Source {
    bytes: Bytes,
    calls: Arc<AtomicUsize>,
}
impl ExactRangeSource for Source {
    type Error = &'static str;
    fn length(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn read_exact<C: PhysicalControl<Error = Self::Error>>(
        &self,
        purpose: RangePurpose,
        range: Range<u64>,
        _: u64,
        control: &mut C,
    ) -> Result<Bytes, Self::Error>
    where
        C::Permit: Send + 'static,
    {
        if purpose != RangePurpose::FramingAndFooter {
            return Err("metadata-only unit fixture");
        }
        control.checkpoint()?;
        self.calls.fetch_add(1, Ordering::AcqRel);
        let start = usize::try_from(range.start).map_err(|_| "extent")?;
        let end = usize::try_from(range.end).map_err(|_| "extent")?;
        if start > end || end > self.bytes.len() {
            return Err("extent");
        }
        Ok(self.bytes.slice(start..end))
    }
}
struct Control;
impl PhysicalControl for Control {
    type Error = &'static str;
    type Permit = ();
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
    // Trusted reference fixture: actual native P is exercised separately by
    // the submitted Host. This control is never used in the production route.
    fn reserve(&mut self, _: u64) -> Result<(), Self::Error> {
        Ok(())
    }
}
fn fixture() -> Source {
    let schema = Arc::new(parse_message_type("message source_physical { REQUIRED INT64 original_id = 91; OPTIONAL INT64 source_optional = 92; }").unwrap());
    let props = Arc::new(
        WriterProperties::builder()
            .set_dictionary_enabled(false)
            .set_compression(Compression::UNCOMPRESSED)
            .set_statistics_enabled(EnabledStatistics::Chunk)
            .set_offset_index_disabled(true)
            .build(),
    );
    let mut out = Vec::new();
    let mut writer = SerializedFileWriter::new(&mut out, schema, props).unwrap();
    for values in [&[1i64, 2, 3][..], &[4, 5][..]] {
        let mut group = writer.next_row_group().unwrap();
        let mut first = group.next_column().unwrap().unwrap();
        first
            .typed::<Int64Type>()
            .write_batch(values, None, None)
            .unwrap();
        first.close().unwrap();
        let defs = vec![1; values.len()];
        let mut second = group.next_column().unwrap().unwrap();
        second
            .typed::<Int64Type>()
            .write_batch(values, Some(&defs), None)
            .unwrap();
        second.close().unwrap();
        group.close().unwrap();
    }
    let metadata = writer.close().unwrap();
    assert!(metadata.row_group(0).column(0).statistics().is_some());
    Source {
        bytes: Bytes::from(out),
        calls: Arc::new(AtomicUsize::new(0)),
    }
}
fn request(section: Section) -> Request {
    Request {
        active_file: 3,
        section,
        offset: 0,
        row_group: (section == Section::Columns).then_some(1),
        revision: "rev-immutable-real-held-input".to_owned(),
    }
}
#[test]
fn footer_model_real_two_group_declarations_q_and_one_less_original_p() {
    let source = fixture();
    let prepared = physical::prepare_ranges(
        source.clone(),
        (),
        RangeLimits::bounded_columns(),
        &mut Control,
    )
    .unwrap();
    let calls = source.calls.load(Ordering::Acquire);
    let task = TaskContext::default();
    for section in [
        Section::Overview,
        Section::Schema,
        Section::RowGroups,
        Section::Columns,
    ] {
        let request = request(section);
        let (q, sample) =
            observed(|| quote(prepared.footer_evidence(), &request, [123, 0]).unwrap());
        assert_eq!(
            sample,
            Requests::default(),
            "pure borrowed quote has no lazy/model allocation"
        );
        let upper = upper_quote().unwrap();
        assert!(q.model <= upper.model);
        let short = QueryPlanningOwner::admit(
            &task,
            QueryPlanningOwner::control_bytes().unwrap() + q.model - 1,
        )
        .unwrap();
        let (refused, requests) = observed(|| short.reserve(q.model));
        assert!(matches!(refused, Err(FundingError::Capacity)));
        assert_eq!(
            requests,
            Requests::default(),
            "q-1 precedes the model and all its constructors"
        );
        drop(short);
        let exact = QueryPlanningOwner::admit(
            &task,
            QueryPlanningOwner::control_bytes().unwrap() + q.model,
        )
        .unwrap();
        let fee = exact.reserve(q.model).unwrap();
        let (value, requests) = observed(|| {
            let value = page(
                prepared.footer_evidence(),
                &request,
                q,
                [None, None],
                [123, 0],
            )
            .unwrap();
            value.validate().unwrap();
            serde_json::to_writer(std::io::sink(), &value).unwrap();
            value
        });
        assert!(
            requests.bytes <= q.model,
            "{section:?}: {requests:?}, q={q:?}"
        );
        // Values remain real owned model storage while the original fee is held.
        assert!(exact.reserve(1).is_err());
        let encoded = serde_json::to_value(&value).unwrap();
        assert!(encoded.to_string().contains("NotCaptured") || section != Section::Columns);
        drop(encoded);
        drop(value);
        drop(fee);
        assert!(exact.reserve(q.model).is_ok());
        drop(exact);
    }
    assert_eq!(
        source.calls.load(Ordering::Acquire),
        calls,
        "projection performs no new source call"
    );
}
#[test]
fn footer_page_identity_includes_member_role_section_group_and_window() {
    let a = request(Section::Columns);
    let first = id(&a);
    for other in [
        Request {
            active_file: 4,
            ..request(Section::Columns)
        },
        Request {
            offset: 8,
            ..request(Section::Columns)
        },
        Request {
            row_group: Some(0),
            ..request(Section::Columns)
        },
        request(Section::Schema),
    ] {
        assert_ne!(first, id(&other));
    }
    assert!(first.contains("-data-3-columns-rg-1-window-0"));
}
#[test]
fn footer_request_is_closed_and_preserves_missing_ids_and_declarations() {
    for raw in [
        r#"{"activeFile":0,"revision":"r","offset":-1}"#,
        r#"{"activeFile":0,"revision":"r","offset":null}"#,
        r#"{"activeFile":0,"revision":"r","offset":0,"offset":0}"#,
        r#"{"activeFile":0,"revision":"r","path":"other.parquet"}"#,
        r#"{"activeFile":0,"revision":"r","section":"logicalRows"}"#,
        r#"{"activeFile":4294967296,"revision":"r"}"#,
    ] {
        assert!(crate::request::<Request>(raw.as_bytes(), "footer").is_err());
    }
    let source = fixture();
    let prepared =
        physical::prepare_ranges(source, (), RangeLimits::bounded_columns(), &mut Control).unwrap();
    let r = request(Section::Schema);
    let q = quote(prepared.footer_evidence(), &r, [90, 0]).unwrap();
    let page = page(prepared.footer_evidence(), &r, q, [None, None], [90, 0]).unwrap();
    let json = serde_json::to_string(&page).unwrap();
    assert!(
        json.contains("original_id")
            && json.contains("source_optional")
            && json.contains("91")
            && json.contains("92")
    );
    assert!(!json.contains("logicalRows"));
}
