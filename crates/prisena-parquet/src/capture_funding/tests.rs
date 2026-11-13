use super::*;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Ledger {
    used: AtomicUsize,
    peak: AtomicUsize,
    maximum: usize,
    live: AtomicBool,
    reservations: AtomicUsize,
    releases: AtomicUsize,
}
struct Loan {
    ledger: Arc<Ledger>,
    bytes: usize,
}
impl Drop for Loan {
    fn drop(&mut self) {
        crate::funded_allocation_probe::assert_watched_deallocated();
        assert!(self.ledger.used.fetch_sub(self.bytes, Ordering::SeqCst) >= self.bytes);
        self.ledger.releases.fetch_add(1, Ordering::SeqCst);
    }
}
struct Funding(Arc<Ledger>);
impl Funding {
    fn new(maximum: usize) -> Self {
        Self(Arc::new(Ledger {
            used: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            maximum,
            live: AtomicBool::new(true),
            reservations: AtomicUsize::new(0),
            releases: AtomicUsize::new(0),
        }))
    }
    fn used(&self) -> usize {
        self.0.used.load(Ordering::SeqCst)
    }
    fn reserve(&self, layout: Layout) -> std::result::Result<Loan, &'static str> {
        self.check_live()?;
        self.0
            .used
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |used| {
                used.checked_add(layout.size())
                    .filter(|next| *next <= self.0.maximum)
            })
            .map_err(|_| "original account limit")?;
        self.0.reservations.fetch_add(1, Ordering::SeqCst);
        self.0.peak.fetch_max(self.used(), Ordering::SeqCst);
        Ok(Loan {
            ledger: Arc::clone(&self.0),
            bytes: layout.size(),
        })
    }
}
impl ParquetCaptureFunding for Funding {
    type Loan = Loan;
    type Error = &'static str;
    fn check_live(&self) -> std::result::Result<(), Self::Error> {
        self.0
            .live
            .load(Ordering::SeqCst)
            .then_some(())
            .ok_or("source ended")
    }
    fn reserve_working(&self, layout: Layout) -> std::result::Result<Loan, Self::Error> {
        self.reserve(layout)
    }
    fn reserve_retained(&self, layout: Layout) -> std::result::Result<Loan, Self::Error> {
        self.reserve(layout)
    }
}

#[test]
fn original_loans_cover_owned_allocations_until_the_actual_last_private_alias() {
    let funding = Funding::new(1024 * 1024);
    let mut construction = CaptureAllocations::new(&funding);
    let mut values = construction.vec::<String>(2).unwrap();
    values.push(construction.string("alpha").unwrap());
    values.push(
        construction
            .formatted(format_args!("value-{}", 17))
            .unwrap(),
    );
    let captured = construction.seal(values).unwrap();
    assert_eq!(captured.value(), &["alpha", "value-17"]);
    assert_eq!(funding.used(), captured.requested_bytes());
    let requests = funding.0.reservations.load(Ordering::SeqCst);
    let last = captured.clone();
    assert_eq!(funding.0.reservations.load(Ordering::SeqCst), requests);
    let used = funding.used();
    drop(captured);
    assert_eq!(funding.used(), used);
    assert_eq!(last.value()[0], "alpha");
    drop(last);
    assert_eq!(funding.used(), 0);
    assert_eq!(
        funding.0.reservations.load(Ordering::SeqCst),
        funding.0.releases.load(Ordering::SeqCst)
    );
}

#[test]
fn journal_backing_growth_is_itself_prior_paid_and_old_capacity_retires() {
    let funding = Funding::new(1024 * 1024);
    let mut construction = CaptureAllocations::new(&funding);
    for _ in 0..65 {
        construction.retained(Layout::new::<u64>()).unwrap();
    }
    assert!(
        funding.0.releases.load(Ordering::SeqCst) > 0,
        "old journal backing loans retire after actual reallocation"
    );
    let capacity = construction.loans.capacity();
    assert!(capacity >= 65);
    assert_eq!(
        funding.used(),
        65 * std::mem::size_of::<u64>() + capacity * std::mem::size_of::<Allocation<Loan>>()
    );
    drop(construction);
    assert_eq!(funding.used(), 0);
}

#[test]
fn original_refusal_precedes_a_named_constructor() {
    let funding = Funding::new(0);
    let mut construction = CaptureAllocations::new(&funding);
    let mut constructed = false;
    let result = (|| {
        let mut values = construction.vec::<u64>(8)?;
        constructed = true;
        values.push(1);
        Ok::<_, CaptureFundingError<&'static str>>(values)
    })();
    assert!(matches!(
        result,
        Err(CaptureFundingError::Owner("original account limit"))
    ));
    assert!(!constructed);
    assert_eq!(funding.used(), 0);
}

struct ObservedValue {
    bytes: Vec<u8>,
    ledger: Arc<Ledger>,
    destroyed_while_paid: Arc<AtomicBool>,
}
impl Drop for ObservedValue {
    fn drop(&mut self) {
        assert!(!self.bytes.is_empty());
        self.destroyed_while_paid.store(
            self.ledger.used.load(Ordering::SeqCst) > 0,
            Ordering::SeqCst,
        );
    }
}

#[test]
fn value_destruction_precedes_original_loan_release_on_seal_failure() {
    let funding = Funding::new(1024 * 1024);
    let mut construction = CaptureAllocations::new(&funding);
    let mut bytes = construction.vec::<u8>(17).unwrap();
    bytes.push(7);
    let observed = Arc::new(AtomicBool::new(false));
    let value = ObservedValue {
        bytes,
        ledger: Arc::clone(&funding.0),
        destroyed_while_paid: Arc::clone(&observed),
    };
    funding.0.live.store(false, Ordering::SeqCst);
    assert!(matches!(
        construction.seal(value),
        Err(CaptureFundingError::Owner("source ended"))
    ));
    assert!(observed.load(Ordering::SeqCst));
    assert_eq!(funding.used(), 0);
}

#[test]
fn value_destruction_precedes_original_loan_release_on_last_alias() {
    let funding = Funding::new(1024 * 1024);
    let mut construction = CaptureAllocations::new(&funding);
    let mut bytes = construction.vec::<u8>(17).unwrap();
    bytes.push(7);
    let observed = Arc::new(AtomicBool::new(false));
    let value = ObservedValue {
        bytes,
        ledger: Arc::clone(&funding.0),
        destroyed_while_paid: Arc::clone(&observed),
    };
    let captured = construction.seal(value).unwrap();
    let last = captured.clone();
    drop(captured);
    assert!(!observed.load(Ordering::SeqCst));
    drop(last);
    assert!(observed.load(Ordering::SeqCst));
    assert_eq!(funding.used(), 0);
}

#[test]
fn forgetting_a_capture_keeps_the_actual_value_and_original_loans_alive() {
    let funding = Funding::new(1024 * 1024);
    let mut construction = CaptureAllocations::new(&funding);
    let text = construction.string("retained fixture").unwrap();
    let captured = construction.seal(text).unwrap();
    let used = funding.used();
    std::mem::forget(captured);
    assert!(used > 0);
    assert_eq!(funding.used(), used);
    assert!(
        funding.0.reservations.load(Ordering::SeqCst) > funding.0.releases.load(Ordering::SeqCst)
    );
}

#[test]
fn formatting_cannot_grow_past_the_original_requested_extent() {
    struct Changing(Mutex<usize>);
    impl fmt::Display for Changing {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            let mut count = self.0.lock().unwrap();
            *count += 1;
            if *count == 1 {
                formatter.write_str("x")
            } else {
                formatter.write_str("a longer value")
            }
        }
    }
    let funding = Funding::new(1024 * 1024);
    let mut construction = CaptureAllocations::new(&funding);
    let changing = Changing(Mutex::new(0));
    assert_eq!(
        construction.formatted(format_args!("{changing}")),
        Err(CaptureFundingError::Format)
    );
    drop(construction);
    assert_eq!(funding.used(), 0);
}

#[test]
fn unaddressable_layout_refuses_without_funding_or_allocation() {
    let funding = Funding::new(1024 * 1024);
    let mut construction = CaptureAllocations::new(&funding);
    assert_eq!(
        construction.vec::<u64>(usize::MAX),
        Err(CaptureFundingError::Layout)
    );
    assert_eq!(funding.used(), 0);
    assert_eq!(funding.0.reservations.load(Ordering::SeqCst), 0);
}

#[test]
fn dynamic_arena_vector_growth_keeps_one_original_backing_loan_and_retires_old_storage() {
    let funding = Funding::new(1024 * 1024);
    let mut construction = CaptureAllocations::new(&funding);
    let mut values = Vec::new();
    let mut allocation = VectorAllocation::default();
    for value in 0..65 {
        construction
            .push(&mut values, &mut allocation, value as u64)
            .unwrap();
    }
    assert_eq!(values, (0..65).collect::<Vec<_>>());
    assert_eq!(construction.loans.len(), 1);
    assert_eq!(
        construction.requested_bytes,
        values.capacity() * std::mem::size_of::<u64>()
    );
    assert!(funding.0.releases.load(Ordering::SeqCst) > 0);
    let captured = construction.seal(values).unwrap();
    assert_eq!(captured.requested_bytes(), funding.used());
    drop(captured);
    assert_eq!(funding.used(), 0);
}

#[test]
fn dynamic_growth_refusal_keeps_old_rows_and_original_backing_paid() {
    let limit = Layout::array::<Allocation<Loan>>(8).unwrap().size()
        + Layout::array::<u64>(4).unwrap().size();
    let funding = Funding::new(limit);
    let mut construction = CaptureAllocations::new(&funding);
    let mut values = Vec::new();
    let mut allocation = VectorAllocation::default();
    for value in 0..4 {
        construction
            .push(&mut values, &mut allocation, value as u64)
            .unwrap();
    }
    let before = funding.used();
    let address = values.as_ptr();
    assert!(matches!(
        construction.push(&mut values, &mut allocation, 4),
        Err(CaptureFundingError::Owner("original account limit"))
    ));
    assert_eq!(values, [0, 1, 2, 3]);
    assert_eq!(values.as_ptr(), address);
    assert_eq!(funding.used(), before);
    drop(values);
    drop(construction);
    assert_eq!(funding.used(), 0);
}

fn trusted_metadata() -> datafusion::parquet::file::metadata::ParquetMetaData {
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-data/prisena-demo.parquet"
    ));
    let tail = bytes.len() - 8;
    let len = u32::from_le_bytes(bytes[tail..tail + 4].try_into().unwrap()) as usize;
    // Trusted tracked fixture only. This happens BEFORE arena funding and is
    // not a claim that the complete metadata constructor is already qualified.
    datafusion::parquet::file::metadata::ParquetMetaDataReader::decode_metadata(
        &bytes[tail - len..tail],
    )
    .unwrap()
}

#[test]
fn named_funded_arena_summaries_match_existing_evidence_without_changing_the_old_route() {
    let metadata = trusted_metadata();
    let funding = Funding::new(128 * 1024 * 1024);
    let mut journal = CaptureAllocations::new(&funding);
    let summaries = super::arena_summaries::capture_summaries(&metadata, &mut journal).unwrap();
    let captured = journal.seal(summaries).unwrap();
    let expected_rows = metadata
        .row_groups()
        .iter()
        .enumerate()
        .map(|(i, g)| crate::row_group_summary(i, g))
        .collect::<Vec<_>>();
    let expected_columns = metadata
        .row_groups()
        .iter()
        .enumerate()
        .map(|(i, g)| {
            g.columns()
                .iter()
                .enumerate()
                .map(|(j, c)| crate::column_chunk_summary(i, j, c, false))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        serde_json::to_value(&captured.value().0).unwrap(),
        serde_json::to_value(expected_rows).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&captured.value().1).unwrap(),
        serde_json::to_value(expected_columns).unwrap()
    );
    assert_eq!(captured.requested_bytes(), funding.used());
    drop(captured);
    assert_eq!(funding.used(), 0);
}

#[test]
fn original_funding_refuses_before_the_first_arena_vector_or_formatted_summary() {
    let metadata = trusted_metadata();
    let funding = Funding::new(0);
    let mut journal = CaptureAllocations::new(&funding);
    assert!(matches!(
        super::arena_summaries::capture_summaries(&metadata, &mut journal),
        Err(CaptureFundingError::Owner("original account limit"))
    ));
    assert_eq!(funding.used(), 0);
    assert_eq!(funding.0.reservations.load(Ordering::SeqCst), 0);
}

struct FixtureReader;
impl crate::ParquetRandomAccess for FixtureReader {
    fn len(&self) -> u64 {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../test-data/prisena-demo.parquet"
        ))
        .len() as u64
    }
    fn read_range(&self, range: std::ops::Range<u64>) -> crate::ParquetRangeFuture<'_> {
        Box::pin(async move {
            let bytes = include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../test-data/prisena-demo.parquet"
            ));
            let range = usize::try_from(range.start).unwrap()..usize::try_from(range.end).unwrap();
            Ok(bytes::Bytes::from_static(&bytes[range]))
        })
    }
}
#[test]
fn physical_page_capture_reserves_named_storage_and_matches_existing_evidence() {
    let policy = crate::ParquetOpenBudget::default();
    // Trusted pre-existing Subject setup only; this test does not qualify its
    // metadata materializer or an installed native range source.
    let (subject, _) = futures::executor::block_on(crate::inspect_parquet_file_from_random_access(
        &FixtureReader,
        crate::RemoteParquetOverviewProvenance {
            source_name: "fixture.parquet".into(),
            source_path: "fixture:pages".into(),
            source_revision: "fixture-only".into(),
            modified_at: "2026-11-04T00:00:00Z".into(),
        },
        0,
        &policy,
    ))
    .unwrap();
    let funding = Funding::new(128 * 1024 * 1024);
    let mut journal = CaptureAllocations::new(&funding);
    let inventories = futures::executor::block_on(super::arena_pages::capture_pages(
        &subject.metadata,
        subject.stamp.bytes - subject.footer_bytes,
        &super::read::CaptureReader::new(&FixtureReader),
        &policy,
        &funding,
        &mut journal,
    ))
    .unwrap();
    let captured = journal.seal(inventories).unwrap();
    assert_eq!(
        serde_json::to_value(captured.value()).unwrap(),
        serde_json::to_value(&subject.structure.page_inventories).unwrap()
    );
    assert_eq!(captured.requested_bytes(), funding.used());
    drop(captured);
    assert_eq!(funding.used(), 0);
}

#[test]
fn full_capture_prepares_metadata_and_complete_evidence_under_original_loans() {
    let funding = Funding::new(128 * 1024 * 1024);
    let source = CaptureProvenance {
        source_name: "fixture.parquet",
        source_path: "fixture:funded.parquet",
        source_revision: "observed-witness:fixture-only",
        modified_at: "2026-11-04T00:00:00Z",
    };
    let captured = futures::executor::block_on(super::capture_from_random_access(
        &FixtureReader,
        source,
        1,
        &crate::ParquetOpenBudget::default(),
        &funding,
    ))
    .unwrap();
    assert_eq!(captured.overview().row_count, 6000);
    assert_eq!(captured.overview().row_group_count, 12);
    assert_eq!(captured.overview().source_revision, source.source_revision);
    assert_eq!(captured.row_groups().len(), 12);
    assert!(
        captured
            .column_chunks(0)
            .is_some_and(|columns| !columns.is_empty())
    );
    assert!(captured.pages(0, 0).is_some_and(|pages| !pages.is_empty()));
    assert!(captured.schema().children().len() > 0);
    assert_eq!(
        captured.column_storage().len(),
        captured.overview().leaf_column_count
    );
    assert_eq!(
        captured.arrow_schema().fields().len(),
        captured.overview().schema.len()
    );
    assert_eq!(captured.requested_bytes(), funding.used());
    assert!(captured.semantic_retained_bytes() <= 192 * 1024 * 1024);
    let last = captured.clone();
    let used = funding.used();
    drop(captured);
    assert_eq!(funding.used(), used);
    assert_eq!(last.overview().row_count, 6000);
    drop(last);
    assert_eq!(funding.used(), 0);
}

#[test]
fn canonical_arrow_views_and_retirement_observer_share_only_the_original_capture() {
    let funding = Funding::new(128 * 1024 * 1024);
    let captured = futures::executor::block_on(super::capture_from_random_access(
        &FixtureReader,
        CaptureProvenance {
            source_name: "fixture.parquet",
            source_path: "fixture:arrow-ownership",
            source_revision: "fixture-only",
            modified_at: "2026-11-05T00:00:00Z",
        },
        1,
        &crate::ParquetOpenBudget::default(),
        &funding,
    ))
    .unwrap();
    let before = funding.used();
    crate::funded_allocation_probe::watch_deallocation(&captured.allocation_roots());
    let requests = funding.0.reservations.load(Ordering::SeqCst);
    let view = captured.arrow_metadata();
    let last = view.clone();
    let mut retirement = captured.retirement();
    assert_eq!(funding.0.reservations.load(Ordering::SeqCst), requests);
    assert!(!retirement.try_retire());
    assert!(view.schema().fields().all(|field| !field.name().is_empty()));
    assert_eq!(view.row_group_count(), 12);
    drop(captured);
    drop(view);
    funding.0.live.store(false, Ordering::SeqCst);
    assert_eq!(
        funding.used(),
        before,
        "source stop does not retire retained values"
    );
    assert!(!retirement.try_retire());
    assert!(last.schema().fields().len() > 0);
    drop(last);
    assert!(retirement.try_retire());
    crate::funded_allocation_probe::assert_watched_deallocated();
    crate::funded_allocation_probe::clear_deallocation_watch();
    assert_eq!(funding.used(), 0);
    assert!(retirement.try_retire(), "physical retirement is idempotent");
}

#[test]
fn same_capture_column_storage_matches_existing_fold_and_survives_source_retirement() {
    let metadata = trusted_metadata();
    let leaves = metadata
        .file_metadata()
        .schema_descr()
        .columns()
        .iter()
        .map(|column| {
            (
                column.path().string(),
                crate::LeafLevels {
                    max_definition_level: column.max_def_level(),
                    max_repetition_level: column.max_rep_level(),
                },
            )
        })
        .collect::<Vec<_>>();
    let funding = Funding::new(128 * 1024 * 1024);
    let mut journal = CaptureAllocations::new(&funding);
    let (rows, chunks) =
        super::arena_summaries::capture_summaries(&metadata, &mut journal).unwrap();
    let expected = crate::fold_leaf_columns(&leaves, &chunks);
    let storage =
        super::column_storage::capture(&metadata, &chunks, &funding, &mut journal).unwrap();
    assert_eq!(storage, expected);
    let captured = journal.seal((rows, chunks, storage)).unwrap();
    let used = funding.used();
    funding.0.live.store(false, Ordering::SeqCst);
    assert_eq!(
        captured.value().2,
        expected,
        "retained evidence spends no expired Open"
    );
    let last = captured.clone();
    drop(captured);
    assert_eq!(funding.used(), used);
    drop(last);
    assert_eq!(funding.used(), 0);
}

#[test]
fn column_storage_resource_refusal_precedes_tracker_and_output_construction() {
    let metadata = trusted_metadata();
    let funding = Funding::new(0);
    let mut journal = CaptureAllocations::new(&funding);
    let (result, allocations) = crate::funded_allocation_probe::measure(|| {
        super::column_storage::capture(&metadata, &[], &funding, &mut journal)
    });
    assert!(matches!(
        result,
        Err(CaptureFundingError::Owner("original account limit"))
    ));
    assert_eq!(allocations, 0);
    assert_eq!(funding.used(), 0);
}

#[test]
fn arrow_reservation_refusal_precedes_the_actual_reader_metadata_constructor() {
    let metadata = Arc::new(trusted_metadata());
    let funding = Funding::new(0);
    let mut journal = CaptureAllocations::new(&funding);
    super::arrow_capture::CONSTRUCTORS.with(|count| count.set(0));
    let result = super::arrow_capture::construct(metadata, &funding, &mut journal);
    assert!(matches!(
        result,
        Err(CaptureFundingError::Owner("original account limit"))
    ));
    super::arrow_capture::CONSTRUCTORS.with(|count| assert_eq!(count.get(), 0));
    assert_eq!(funding.used(), 0);
}

fn metadata_with_hint(value: String) -> Arc<datafusion::parquet::file::metadata::ParquetMetaData> {
    use datafusion::parquet::file::metadata::{FileMetaData, KeyValue, ParquetMetaData};
    let metadata = trusted_metadata();
    let file = metadata.file_metadata();
    Arc::new(ParquetMetaData::new(
        FileMetaData::new(
            file.version(),
            file.num_rows(),
            file.created_by().map(str::to_owned),
            Some(vec![KeyValue::new("ARROW:schema".into(), Some(value))]),
            file.schema_descr_ptr(),
            file.column_orders().cloned(),
        ),
        metadata.row_groups().to_vec(),
    ))
}

#[test]
fn bounded_hint_capture_preserves_the_canonical_fixture_schema_without_replacing_its_hint() {
    use datafusion::parquet::arrow::arrow_reader::{ArrowReaderMetadata, ArrowReaderOptions};
    let metadata = Arc::new(trusted_metadata());
    assert!(
        metadata
            .file_metadata()
            .key_value_metadata()
            .unwrap()
            .iter()
            .any(|kv| kv.key == "ARROW:schema")
    );
    let expected =
        ArrowReaderMetadata::try_new(metadata.clone(), ArrowReaderOptions::new()).unwrap();
    let funding = Funding::new(128 * 1024 * 1024);
    let mut journal = CaptureAllocations::new(&funding);
    let (actual, calls, requested) = crate::funded_allocation_probe::measure_requested(|| {
        super::arrow_capture::construct(metadata, &funding, &mut journal)
    });
    let actual = actual.unwrap();
    assert!(
        calls > 0 && requested > 0,
        "observe the actual selected constructors"
    );
    assert!(
        requested <= funding.0.peak.load(Ordering::SeqCst),
        "fixture observation cannot exceed its original prior-payment envelope"
    );
    assert_eq!(actual.schema(), expected.schema());
    assert_eq!(actual.schema().metadata(), expected.schema().metadata());
    drop(actual);
    drop(journal);
    assert_eq!(funding.used(), 0);
}

#[test]
fn hint_constructor_census_one_byte_short_refuses_before_the_actual_constructor() {
    let metadata = Arc::new(trusted_metadata());
    let first = Funding::new(128 * 1024 * 1024);
    let mut journal = CaptureAllocations::new(&first);
    let value = super::arrow_capture::construct(metadata.clone(), &first, &mut journal).unwrap();
    let peak = first.0.peak.load(Ordering::SeqCst);
    drop(value);
    drop(journal);
    assert_eq!(first.used(), 0);
    let funding = Funding::new(peak - 1);
    let mut journal = CaptureAllocations::new(&funding);
    super::arrow_capture::CONSTRUCTORS.with(|count| count.set(0));
    assert!(matches!(
        super::arrow_capture::construct(metadata, &funding, &mut journal),
        Err(CaptureFundingError::Owner("original account limit"))
    ));
    super::arrow_capture::CONSTRUCTORS.with(|count| assert_eq!(count.get(), 0));
    drop(journal);
    assert_eq!(funding.used(), 0);
}

#[test]
fn malformed_and_unadmitted_hint_branches_refuse_before_arrow_conversion() {
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    fn encode_arrow_schema(schema: &Schema) -> String {
        use datafusion::arrow::ipc::writer::{
            DictionaryTracker, IpcDataGenerator, IpcWriteOptions,
        };
        let encoded = IpcDataGenerator::default().schema_to_bytes_with_dictionary_tracker(
            schema,
            &mut DictionaryTracker::new(true),
            &IpcWriteOptions::default(),
        );
        let mut bytes = vec![255; 4];
        bytes.extend_from_slice(
            &u32::try_from(encoded.ipc_message.len())
                .unwrap()
                .to_le_bytes(),
        );
        bytes.extend_from_slice(&encoded.ipc_message);
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut output = String::new();
        for chunk in bytes.chunks(3) {
            let a = chunk[0];
            let b = chunk.get(1).copied().unwrap_or(0);
            let c = chunk.get(2).copied().unwrap_or(0);
            output.push(char::from(ALPHABET[usize::from(a >> 2)]));
            output.push(char::from(ALPHABET[usize::from(((a & 3) << 4) | (b >> 4))]));
            output.push(if chunk.len() > 1 {
                char::from(ALPHABET[usize::from(((b & 15) << 2) | (c >> 6))])
            } else {
                '='
            });
            output.push(if chunk.len() > 2 {
                char::from(ALPHABET[usize::from(c & 63)])
            } else {
                '='
            });
        }
        output
    }
    let invalid_decimal = encode_arrow_schema(&Schema::new(vec![Field::new(
        "n",
        DataType::Decimal128(0, 0),
        false,
    )]));
    let deep = (0..34).fold(Field::new("leaf", DataType::Int64, false), |field, _| {
        Field::new(
            "nested",
            DataType::Struct(vec![Arc::new(field)].into()),
            false,
        )
    });
    let deep = encode_arrow_schema(&Schema::new(vec![deep]));
    for hint in [
        "invalid!".to_owned(),
        "AAAA".to_owned(),
        invalid_decimal,
        deep,
    ] {
        let metadata = metadata_with_hint(hint);
        let funding = Funding::new(128 * 1024 * 1024);
        let mut journal = CaptureAllocations::new(&funding);
        super::arrow_capture::CONSTRUCTORS.with(|count| count.set(0));
        assert!(matches!(
            super::arrow_capture::construct(metadata, &funding, &mut journal),
            Err(CaptureFundingError::Invalid(_))
        ));
        super::arrow_capture::CONSTRUCTORS.with(|count| assert_eq!(count.get(), 0));
        drop(journal);
        assert_eq!(funding.used(), 0);
    }
}

#[test]
fn full_capture_refuses_original_resource_limit_without_creating_another_account() {
    let funding = Funding::new(0);
    let source = CaptureProvenance {
        source_name: "fixture.parquet",
        source_path: "fixture:funded.parquet",
        source_revision: "observed-witness:fixture-only",
        modified_at: "2026-11-04T00:00:00Z",
    };
    assert!(matches!(
        futures::executor::block_on(super::capture_from_random_access(
            &FixtureReader,
            source,
            1,
            &crate::ParquetOpenBudget::default(),
            &funding
        )),
        Err(CaptureFundingError::Owner("original account limit"))
    ));
    assert_eq!(funding.used(), 0);
    assert_eq!(funding.0.reservations.load(Ordering::SeqCst), 0);
}

#[test]
fn native_session_correlation_is_original_paid_before_the_capture_is_sealed() {
    let funding = Funding::new(128 * 1024 * 1024);
    let capture = futures::executor::block_on(super::capture_for_session_from_random_access(
        &FixtureReader,
        CaptureProvenance {
            source_name: "fixture.parquet",
            source_path: "fixture:native-session",
            source_revision: "fixture-only",
            modified_at: "2026-11-05T00:00:00Z",
        },
        "session-actual-native-job",
        &crate::ParquetOpenBudget::default(),
        &funding,
    ))
    .unwrap();
    assert_eq!(capture.overview().session_id, "session-actual-native-job");
    assert_eq!(capture.requested_bytes(), funding.used());
    drop(capture);
    assert_eq!(funding.used(), 0);
}

#[test]
fn funded_native_capture_fits_original_reader_range_budget_on_parquet_oracle() {
    use crate::ParquetRandomAccess;
    use std::ops::Range;

    struct RecordingReader {
        cap: usize,
        calls: AtomicUsize,
        admitted: Mutex<Vec<Range<u64>>>,
    }
    impl ParquetRandomAccess for RecordingReader {
        fn len(&self) -> u64 {
            FixtureReader.len()
        }

        fn read_range(&self, range: Range<u64>) -> crate::ParquetRangeFuture<'_> {
            Box::pin(async move {
                if self.calls.fetch_add(1, Ordering::SeqCst) >= self.cap {
                    return Err("original Reader range allowance exhausted".into());
                }
                self.admitted.lock().unwrap().push(range.clone());
                FixtureReader.read_range(range).await
            })
        }
    }
    fn union(mut ranges: Vec<Range<u64>>) -> Vec<Range<u64>> {
        ranges.sort_unstable_by_key(|range| range.start);
        let mut merged: Vec<Range<u64>> = Vec::new();
        for range in ranges {
            if let Some(last) = merged.last_mut()
                && range.start <= last.end
            {
                last.end = last.end.max(range.end);
            } else {
                merged.push(range);
            }
        }
        merged
    }
    fn bytes(ranges: &[Range<u64>]) -> u64 {
        ranges.iter().map(|range| range.end - range.start).sum()
    }

    // The selected Reader has 56 payload NN calls. Initial observation uses
    // one. Each successful Reader range requires its own post-range call.
    let funding = Funding::new(128 * 1024 * 1024);
    let policy = crate::ParquetOpenBudget::default();
    let provenance = CaptureProvenance {
        source_name: "fixture.parquet",
        source_path: "fixture:native-session",
        source_revision: "fixture-only",
        modified_at: "2026-11-05T00:00:00Z",
    };
    let capture = |reader: &RecordingReader| {
        futures::executor::block_on(super::capture_for_session_from_random_access(
            reader,
            provenance,
            "session-actual-native-job",
            &policy,
            &funding,
        ))
    };
    let uncapped = RecordingReader {
        cap: usize::MAX,
        calls: AtomicUsize::new(0),
        admitted: Mutex::new(Vec::new()),
    };
    drop(capture(&uncapped).expect("uncapped funded oracle capture"));
    assert_eq!(funding.used(), 0);
    let uncapped_ranges = uncapped.admitted.into_inner().unwrap();
    let uncapped_bytes = bytes(&uncapped_ranges);
    let uncapped_count = uncapped_ranges.len();
    let uncapped_union = union(uncapped_ranges);
    println!(
        "funded Parquet oracle uncapped: ranges={uncapped_count} bytes={uncapped_bytes} union={uncapped_union:?}"
    );

    let capped = RecordingReader {
        cap: 55,
        calls: AtomicUsize::new(0),
        admitted: Mutex::new(Vec::new()),
    };
    let captured = capture(&capped).unwrap_or_else(|error| {
        panic!(
            "funded capture refused on attempt {} with {} admitted ranges: {error:?}",
            capped.calls.load(Ordering::SeqCst),
            capped.admitted.lock().unwrap().len(),
        )
    });
    let ranges = capped.admitted.into_inner().unwrap();
    assert_eq!(FixtureReader.len(), 346_300);
    assert_eq!(ranges.len(), 26);
    assert_eq!(ranges.len(), capped.calls.load(Ordering::SeqCst));
    assert_eq!(ranges[0], 346_292..346_300);
    assert_eq!(ranges[1], 320_324..346_292);
    assert!(
        ranges[2..]
            .iter()
            .all(|range| range.end - range.start <= 16 * 1024)
    );

    let metadata = trusted_metadata();
    let mut original = std::iter::once(320_324..346_300).collect::<Vec<_>>();
    for chunk in metadata
        .row_groups()
        .iter()
        .flat_map(|group| group.columns())
    {
        let (start, len) = chunk.byte_range();
        original.push(start..start + len);
    }
    let original_bytes = bytes(&original);
    let original_union = union(original);
    assert_eq!(uncapped_union, original_union);
    assert_eq!(uncapped_bytes, original_bytes);
    assert_eq!(bytes(&ranges), original_bytes);
    assert_eq!(union(ranges), original_union);

    // Funded capture only retains the footer and Page-header evidence. Keep
    // the reference scanner on the same evidence when comparing all Pages.
    let reference_policy = crate::ParquetOpenBudget {
        offset_index_bytes_per_subject: 0,
        offset_index_bytes_per_session: 0,
        ..policy
    };
    let (legacy, overview) =
        futures::executor::block_on(crate::inspect_parquet_file_from_random_access(
            &FixtureReader,
            crate::RemoteParquetOverviewProvenance {
                source_name: provenance.source_name.into(),
                source_path: provenance.source_path.into(),
                source_revision: provenance.source_revision.into(),
                modified_at: provenance.modified_at.into(),
            },
            0,
            &reference_policy,
        ))
        .unwrap();
    assert_eq!(captured.overview().row_count, overview.row_count);
    for (row, columns) in legacy.structure.page_inventories.iter().enumerate() {
        for (column, inventory) in columns.iter().enumerate() {
            assert_eq!(
                serde_json::to_value(captured.pages(row, column).unwrap()).unwrap(),
                serde_json::to_value(inventory.pages()).unwrap()
            );
            assert_eq!(
                captured.page_warnings(row, column).unwrap(),
                inventory.warnings()
            );
        }
    }
    drop(captured);
    assert_eq!(funding.used(), 0);
}

#[test]
fn invalid_native_session_id_refuses_before_source_access_or_allocation() {
    struct NoRead;
    impl crate::ParquetRandomAccess for NoRead {
        fn len(&self) -> u64 {
            panic!("invalid native ID must not inspect a source");
        }
        fn read_range(&self, _: std::ops::Range<u64>) -> crate::ParquetRangeFuture<'_> {
            panic!("invalid native ID must not read a source");
        }
    }
    let long = "a".repeat(257);
    for id in [
        "",
        "session with spaces",
        "session:unadmitted",
        "session\nnewline",
        &long,
    ] {
        let funding = Funding::new(0);
        let policy = crate::ParquetOpenBudget::default();
        let mut future = std::pin::pin!(super::capture_for_session_from_random_access(
            &NoRead,
            CaptureProvenance {
                source_name: "fixture.parquet",
                source_path: "fixture:native-session",
                source_revision: "fixture-only",
                modified_at: "2026-11-05T00:00:00Z"
            },
            id,
            &policy,
            &funding
        ));
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        let (result, allocations) = crate::funded_allocation_probe::measure(|| {
            std::future::Future::poll(future.as_mut(), &mut context)
        });
        assert!(matches!(
            result,
            std::task::Poll::Ready(Err(CaptureFundingError::Invalid("native-session-id")))
        ));
        assert_eq!(allocations, 0);
        assert_eq!(funding.used(), 0);
    }
}

#[test]
fn first_tail_read_does_not_allocate_a_second_counting_future() {
    struct Tail;
    struct ReadyTail;
    impl std::future::Future for ReadyTail {
        type Output = crate::CommandResult<bytes::Bytes>;
        fn poll(
            self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Self::Output> {
            std::task::Poll::Ready(Ok(bytes::Bytes::from_static(&[
                1, 0, 0, 0, b'P', b'A', b'R', b'1',
            ])))
        }
    }
    impl crate::ParquetRandomAccess for Tail {
        fn len(&self) -> u64 {
            9
        }
        fn read_range(&self, range: std::ops::Range<u64>) -> crate::ParquetRangeFuture<'_> {
            assert_eq!(range, 1..9);
            Box::pin(ReadyTail) // ZST: source itself requests no Box backing.
        }
    }
    let funding = Funding::new(0);
    let policy = crate::ParquetOpenBudget::default();
    let source = CaptureProvenance {
        source_name: "fixture.parquet",
        source_path: "fixture:tail",
        source_revision: "fixture-only",
        modified_at: "2026-11-04T00:00:00Z",
    };
    let mut future = std::pin::pin!(super::capture_from_random_access(
        &Tail, source, 0, &policy, &funding
    ));
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    let (result, allocations) = crate::funded_allocation_probe::measure(|| {
        std::future::Future::poll(future.as_mut(), &mut context)
    });
    assert!(matches!(
        result,
        std::task::Poll::Ready(Err(CaptureFundingError::Owner("original account limit")))
    ));
    assert_eq!(
        allocations, 0,
        "the paid outer capture Future must contain counting inline; there is no second Box loan"
    );
    assert_eq!(funding.used(), 0);
}

#[test]
fn page_cache_keeps_the_original_range_owner_through_replacement_and_last_drop() {
    use super::read::PageHeaderBlocks;
    use crate::ParquetRandomAccess;
    const BLOCK: usize = crate::inspection::RANDOM_ACCESS_PAGE_SCAN_BLOCK_BYTES as usize;
    struct Owner {
        bytes: Vec<u8>,
        dropped: Arc<AtomicUsize>,
    }
    impl AsRef<[u8]> for Owner {
        fn as_ref(&self) -> &[u8] {
            &self.bytes
        }
    }
    impl Drop for Owner {
        fn drop(&mut self) {
            self.dropped.fetch_add(1, Ordering::SeqCst);
        }
    }
    struct Source {
        bodies: Mutex<std::collections::VecDeque<bytes::Bytes>>,
        dropped: Arc<AtomicUsize>,
        calls: AtomicUsize,
    }
    impl ParquetRandomAccess for Source {
        fn len(&self) -> u64 {
            (2 * BLOCK) as u64
        }
        fn read_range(&self, range: std::ops::Range<u64>) -> crate::ParquetRangeFuture<'_> {
            Box::pin(async move {
                let call = self.calls.fetch_add(1, Ordering::SeqCst);
                assert_eq!(range, (call * BLOCK) as u64..((call + 1) * BLOCK) as u64);
                assert_eq!(
                    self.dropped.load(Ordering::SeqCst),
                    0,
                    "old original body must still be retained when the replacement arrives"
                );
                Ok(self.bodies.lock().unwrap().pop_front().unwrap())
            })
        }
    }
    let dropped = Arc::new(AtomicUsize::new(0));
    let mut bodies = std::collections::VecDeque::new();
    for _ in 0..2 {
        let mut bytes = vec![0; BLOCK];
        // Compact PageHeader: DATA_PAGE, uncompressed=0, compressed=0, STOP.
        bytes[..7].copy_from_slice(&[0x15, 0, 0x15, 0, 0x15, 0, 0]);
        bodies.push_back(bytes::Bytes::from_owner(Owner {
            bytes,
            dropped: Arc::clone(&dropped),
        }));
    }
    let source = Source {
        bodies: Mutex::new(bodies),
        dropped: Arc::clone(&dropped),
        calls: AtomicUsize::new(0),
    };
    let counted = super::read::CaptureReader::new(&source);
    let mut cache = PageHeaderBlocks::new(&counted, source.len());
    futures::executor::block_on(cache.read_header(0, source.len(), 64 * 1024)).unwrap();
    assert_eq!(
        dropped.load(Ordering::SeqCst),
        0,
        "cache must own the original paid Bytes, not an unpriced copy"
    );
    futures::executor::block_on(cache.read_header(0, source.len(), 64 * 1024)).unwrap();
    assert_eq!(
        source.calls.load(Ordering::SeqCst),
        1,
        "cache hit must not read or count another source range"
    );
    assert_eq!(counted.source_bytes().unwrap(), BLOCK as u64);
    futures::executor::block_on(cache.read_header(BLOCK as u64, source.len(), 64 * 1024)).unwrap();
    assert_eq!(
        dropped.load(Ordering::SeqCst),
        1,
        "only replaced original backing retires"
    );
    drop(cache);
    assert_eq!(dropped.load(Ordering::SeqCst), 2);
    assert_eq!(source.calls.load(Ordering::SeqCst), 2);
    assert_eq!(counted.source_bytes().unwrap(), (2 * BLOCK) as u64);
}

#[test]
fn coalesced_page_cache_cannot_finish_a_header_in_the_next_column_chunk() {
    use crate::ParquetRandomAccess;

    struct Source;
    const VALID: [u8; 7] = [0x15, 0, 0x15, 0, 0x15, 0, 0];
    // One valid header, followed by the first six bytes of another header.
    // The final zero byte belongs to the next chunk.
    static INPUT: [u8; 14] = [0x15, 0, 0x15, 0, 0x15, 0, 0, 0x15, 0, 0x15, 0, 0x15, 0, 0];
    impl ParquetRandomAccess for Source {
        fn len(&self) -> u64 {
            INPUT.len() as u64
        }

        fn read_range(&self, range: std::ops::Range<u64>) -> crate::ParquetRangeFuture<'_> {
            assert_eq!(range, 0..14);
            Box::pin(async { Ok(bytes::Bytes::from_static(&INPUT)) })
        }
    }

    assert!(
        crate::inspection::decode_page_header_prefix(&VALID, 7, 64)
            .unwrap()
            .is_some()
    );
    let reader = super::read::CaptureReader::new(&Source);
    let mut headers = super::read::PageHeaderBlocks::new(&reader, Source.len());
    let (size, _) = futures::executor::block_on(headers.read_header(0, 13, 64)).unwrap();
    assert_eq!(size, VALID.len() as u64);
    assert_eq!(
        futures::executor::block_on(headers.read_header(7, 13, 64)).unwrap_err(),
        "page-header-limit"
    );
    assert_eq!(reader.source_bytes().unwrap(), 14);
}

#[test]
fn retained_page_warning_window_borrows_original_evidence_after_source_retirement() {
    let funding = Funding::new(128 * 1024 * 1024);
    let captured = futures::executor::block_on(super::capture_from_random_access(
        &FixtureReader,
        CaptureProvenance {
            source_name: "fixture.parquet",
            source_path: "fixture:warnings",
            source_revision: "observed-witness:fixture-only",
            modified_at: "2026-11-06T00:00:00Z",
        },
        1,
        &crate::ParquetOpenBudget::default(),
        &funding,
    ))
    .unwrap();
    // The expected value is an independent test copy, never a production owner
    // or proof of a new source. The getter must return the original exact window.
    let expected = captured.page_warnings(0, 0).unwrap().to_vec();
    let pointer = captured.page_warnings(0, 0).unwrap().as_ptr();
    let used = funding.used();
    let reservations = funding.0.reservations.load(Ordering::SeqCst);
    funding.0.live.store(false, Ordering::SeqCst);
    let ((same, count), allocations) = crate::funded_allocation_probe::measure(|| {
        let warnings = captured.page_warnings(0, 0).unwrap();
        (warnings == expected, warnings.len())
    });
    assert_eq!(allocations, 0);
    assert!(same);
    assert_eq!(count, expected.len());
    assert_eq!(captured.page_warnings(0, 0).unwrap().as_ptr(), pointer);
    assert!(captured.page_warnings(usize::MAX, 0).is_none());
    assert!(captured.page_warnings(0, usize::MAX).is_none());
    assert_eq!(funding.used(), used);
    assert_eq!(funding.0.reservations.load(Ordering::SeqCst), reservations);
    drop(captured);
    assert_eq!(funding.used(), 0);
}
