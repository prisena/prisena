use super::*;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Ledger {
    used: AtomicUsize,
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
        assert!(self.ledger.used.fetch_sub(self.bytes, Ordering::SeqCst) >= self.bytes);
        self.ledger.releases.fetch_add(1, Ordering::SeqCst);
    }
}
struct Funding(Arc<Ledger>);
impl Funding {
    fn new(maximum: usize) -> Self {
        Self(Arc::new(Ledger {
            used: AtomicUsize::new(0),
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
        subject.stamp.bytes,
        &FixtureReader,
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
