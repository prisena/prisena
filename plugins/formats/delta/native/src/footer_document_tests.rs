//! Trusted writer construction precedes the measured source-model operation.
//! This memory-only unit fixture grants no native descriptor or Session authority.
use super::*;
use crate::checked_rows::query_validation::tests::observed;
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
use std::{
    cell::Cell,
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

const NAME: &str = "part-00000-real-held-input.snappy.parquet";
const PAGES: [FooterPage; 5] = [
    FooterPage::File,
    FooterPage::Schema { offset: 0 },
    FooterPage::RowGroups { offset: 0 },
    FooterPage::RowGroup {
        row_group: 1,
        offset: 0,
    },
    FooterPage::ColumnChunk {
        row_group: 1,
        column: 1,
    },
];

fn request(page: FooterPage) -> Request {
    Request {
        active_file: 3,
        section: page.section(),
        offset: page.offset(),
        row_group: page.row_group(),
        column: page.column(),
        revision: "rev-immutable-real-held-input".to_owned(),
    }
}

/// The same original P, with what each request paid added up.
struct Recording<'a> {
    funding: Funding<'a>,
    paid: Cell<usize>,
}
impl Payer for Recording<'_> {
    type Lease = PlanningLease;
    type Error = AdapterFailure;
    fn reserve(&self, kind: RequestKind, bytes: usize) -> Result<PlanningLease, AdapterFailure> {
        let lease = self.funding.reserve(kind, bytes)?;
        self.paid.set(self.paid.get() + bytes);
        Ok(lease)
    }
    fn refused(&self, subject: &'static str) -> AdapterFailure {
        refused(subject)
    }
}

/// A payer with no budget, for pages whose cost is not under test.
struct Free;
impl Payer for Free {
    type Lease = ();
    type Error = AdapterFailure;
    fn reserve(&self, _: RequestKind, _: usize) -> Result<(), AdapterFailure> {
        Ok(())
    }
    fn refused(&self, subject: &'static str) -> AdapterFailure {
        refused(subject)
    }
}

#[test]
fn footer_pages_pay_every_request_from_original_p_q_and_one_less() {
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
    let control = QueryPlanningOwner::control_bytes().unwrap();
    for page in PAGES {
        let request = request(page);
        let wide = QueryPlanningOwner::admit(&task, control + upper().unwrap()).unwrap();
        let recording = Recording {
            funding: Funding(&wide),
            paid: Cell::new(0),
        };
        let mut model = Model::new(&recording, REQUESTS, largest(), error_bytes()).unwrap();
        let controls = recording.paid.get();
        let (value, requests) = observed(|| {
            super::page(
                &mut model,
                prepared.footer_evidence(),
                &request,
                page,
                NAME,
                [None, None],
                [123, 0],
            )
            .unwrap()
        });
        let built = recording.paid.get() - controls;
        assert!(
            requests.bytes <= built,
            "{page:?}: {requests:?} of {built} paid"
        );
        model.validate(&value).unwrap();
        assert!(encoded_len(&value).unwrap() <= serde_json::to_vec(&value).unwrap().len());
        let total = recording.paid.get();
        drop(value);
        drop(model);
        drop(wide);

        // Exactly that much original P builds the page; one byte less is
        // refused at the request it cannot pay, before that request is made.
        let exact = QueryPlanningOwner::admit(&task, control + total).unwrap();
        let funding = Funding(&exact);
        let mut model = Model::new(&funding, REQUESTS, largest(), error_bytes()).unwrap();
        let value = super::page(
            &mut model,
            prepared.footer_evidence(),
            &request,
            page,
            NAME,
            [None, None],
            [123, 0],
        )
        .unwrap();
        // The leases stay paid while the page they bought is alive.
        assert!(exact.reserve(1).is_err());
        drop(value);
        drop(model);
        assert!(exact.reserve(total).is_ok());
        drop(exact);

        let short = QueryPlanningOwner::admit(&task, control + total - 1).unwrap();
        let funding = Funding(&short);
        let refusal =
            Model::new(&funding, REQUESTS, largest(), error_bytes()).and_then(|mut model| {
                super::page(
                    &mut model,
                    prepared.footer_evidence(),
                    &request,
                    page,
                    NAME,
                    [None, None],
                    [123, 0],
                )
                .map(drop)
            });
        assert_eq!(
            refusal.unwrap_err().code,
            "queryMemoryExhausted",
            "{page:?}"
        );
    }
    assert_eq!(
        source.calls.load(Ordering::Acquire),
        calls,
        "projection performs no new source call"
    );
}

#[test]
fn footer_page_identity_names_member_section_group_column_and_window() {
    let mut model = Model::new(&Free, 64, largest(), 0).unwrap();
    let mut ids = Vec::new();
    for (active, page) in [
        (
            3,
            FooterPage::RowGroup {
                row_group: 1,
                offset: 32,
            },
        ),
        (
            4,
            FooterPage::RowGroup {
                row_group: 1,
                offset: 32,
            },
        ),
        (
            3,
            FooterPage::RowGroup {
                row_group: 1,
                offset: 0,
            },
        ),
        (
            3,
            FooterPage::RowGroup {
                row_group: 0,
                offset: 32,
            },
        ),
        (
            3,
            FooterPage::ColumnChunk {
                row_group: 1,
                column: 32,
            },
        ),
        (3, FooterPage::Schema { offset: 32 }),
    ] {
        ids.push(id(&mut model, active, page).unwrap());
    }
    assert!(ids[0].contains("-data-3-row-group-rg-1-col-4294967295-window-32"));
    for (index, first) in ids.iter().enumerate() {
        assert!(ids[index + 1..].iter().all(|other| other != first));
    }
}

#[test]
fn footer_request_is_closed_and_preserves_missing_ids_and_declarations() {
    for raw in [
        r#"{"activeFile":0,"revision":"r","offset":-1}"#,
        r#"{"activeFile":0,"revision":"r","offset":null}"#,
        r#"{"activeFile":0,"revision":"r","offset":0,"offset":0}"#,
        r#"{"activeFile":0,"revision":"r","path":"other.parquet"}"#,
        r#"{"activeFile":0,"revision":"r","section":"logicalRows"}"#,
        // The earlier section names are not this request's.
        r#"{"activeFile":0,"revision":"r","section":"overview"}"#,
        r#"{"activeFile":0,"revision":"r","section":"columns","rowGroup":0}"#,
        r#"{"activeFile":0,"revision":"r","column":-1}"#,
        r#"{"activeFile":4294967296,"revision":"r"}"#,
    ] {
        assert!(
            crate::request::<Request>(raw.as_bytes(), "footer").is_err(),
            "{raw}"
        );
    }
    let source = fixture();
    let prepared =
        physical::prepare_ranges(source, (), RangeLimits::bounded_columns(), &mut Control).unwrap();
    let page = FooterPage::Schema { offset: 0 };
    let mut model = Model::new(&Free, REQUESTS, largest(), error_bytes()).unwrap();
    let value = super::page(
        &mut model,
        prepared.footer_evidence(),
        &request(page),
        page,
        NAME,
        [None, Some(4)],
        [90, 0],
    )
    .unwrap();
    model.validate(&value).unwrap();
    let json = serde_json::to_string(&value).unwrap();
    assert!(
        json.contains("original_id")
            && json.contains("source_optional")
            && json.contains("91")
            && json.contains("92")
    );
    assert!(!json.contains("logicalRows"));
}

#[test]
fn the_data_file_page_links_the_held_adds_beside_it() {
    let source = fixture();
    let prepared =
        physical::prepare_ranges(source, (), RangeLimits::bounded_columns(), &mut Control).unwrap();
    let mut model = Model::new(&Free, REQUESTS, largest(), error_bytes()).unwrap();
    let value = super::page(
        &mut model,
        prepared.footer_evidence(),
        &request(FooterPage::File),
        FooterPage::File,
        NAME,
        [Some(2), Some(4)],
        [90, 0],
    )
    .unwrap();
    model.validate(&value).unwrap();
    let neighbours = value
        .page
        .actions
        .iter()
        .map(|action| match action {
            Value::Link {
                label,
                target: LinkTarget::DeferredPage { page },
                ..
            } => (label.as_str(), page.clone()),
            other => panic!("{other:?}"),
        })
        .collect::<Vec<_>>();
    // Back to the table's page for this file's Add first (D21): the page
    // the Files listing opens, with the same id, title and request.
    let (label, declared) = &neighbours[0];
    assert_eq!(*label, "Declared Add");
    assert_eq!(
        (declared.id.as_str(), declared.title.as_str()),
        ("file-3", "File #3")
    );
    assert_eq!(declared.load.function_id, "delta.files");
    assert_eq!(declared.load.request, serde_json::json!({ "file": 3 }));
    assert_eq!(
        neighbours[1..]
            .iter()
            .map(|(label, page)| (*label, page.load.request["activeFile"].clone()))
            .collect::<Vec<_>>(),
        [
            ("Previous held Add", serde_json::json!(2)),
            ("Next held Add", serde_json::json!(4)),
        ]
    );
    assert_eq!(value.page.title, NAME);
}

#[test]
fn the_longest_private_request_fits_its_operation_bound() {
    let revision = "r".repeat(128);
    let load = Load {
        active_file: u32::MAX,
        section: Section::ColumnChunk,
        offset: u32::MAX,
        row_group: Some(u32::MAX),
        column: Some(u32::MAX),
        revision: &revision,
    };
    assert!(serde_json::to_vec(&load).unwrap().len() <= MAX_OPERATION_JSON);
}

#[test]
fn the_open_link_allocates_within_its_price() {
    let revision = "r".repeat(128);
    let (value, requests) = observed(|| navigation(u32::MAX, &revision).unwrap());
    assert!(requests.bytes <= navigation_bytes(&revision, &[], 1).unwrap());
    value.validate("page action").unwrap();
    match value {
        Value::Link {
            target: LinkTarget::DeferredPage { page },
            ..
        } => assert_eq!(page.load.request["section"], "file"),
        other => panic!("{other:?}"),
    }
}
