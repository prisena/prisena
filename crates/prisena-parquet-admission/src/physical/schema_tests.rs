use super::*;
use crate::adversarial::count_allocations;
use crate::physical::{
    ExactRangeSource, PhysicalLimits, PhysicalOptions, RangeLimits, RangePurpose, prepare_owned,
    prepare_owned_with_options, prepare_ranges,
};
use bytes::Bytes;
use parquet::file::properties::{EnabledStatistics, WriterProperties, WriterVersion};
use parquet::file::writer::SerializedFileWriter;
use parquet::schema::parser::parse_message_type;
use std::ops::Range;
use std::sync::Mutex;
use std::sync::Weak;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[derive(Default)]
struct Ledger {
    live: AtomicU64,
    peak: AtomicU64,
    next: AtomicU64,
    watch: Mutex<Option<(u64, Weak<Schema>)>>,
    schema_dropped_before_payment: AtomicBool,
}
struct Permit {
    ledger: Arc<Ledger>,
    bytes: u64,
    id: u64,
}
impl Drop for Permit {
    fn drop(&mut self) {
        if let Some((id, schema)) = self.ledger.watch.lock().unwrap().as_ref()
            && *id == self.id
        {
            assert_eq!(schema.strong_count(), 0, "schema outlived original payment");
            self.ledger
                .schema_dropped_before_payment
                .store(true, Ordering::SeqCst);
        }
        let old = self.ledger.live.fetch_sub(self.bytes, Ordering::SeqCst);
        assert!(old >= self.bytes);
    }
}
struct Control {
    ledger: Arc<Ledger>,
    checks: usize,
    stop: Option<usize>,
    panic: Option<usize>,
    refuse: bool,
    limit: u64,
}
impl Control {
    fn new() -> Self {
        let ledger = Arc::<Ledger>::default();
        // Initialize the test observer's native mutex before allocation probes.
        drop(ledger.watch.lock().unwrap());
        Self {
            ledger,
            checks: 0,
            stop: None,
            panic: None,
            refuse: false,
            limit: PhysicalLimits::default().max_working_bytes,
        }
    }
    fn live(&self) -> u64 {
        self.ledger.live.load(Ordering::SeqCst)
    }
}
impl PhysicalControl for Control {
    type Error = &'static str;
    type Permit = Permit;
    fn checkpoint(&mut self) -> std::result::Result<(), Self::Error> {
        let ordinal = self.checks;
        self.checks += 1;
        assert_ne!(
            self.panic,
            Some(ordinal),
            "original schema checkpoint panic"
        );
        if self.stop == Some(ordinal) {
            return Err("original schema checkpoint");
        }
        Ok(())
    }
    fn reserve(&mut self, bytes: u64) -> std::result::Result<Permit, Self::Error> {
        if self.refuse {
            return Err("original schema reservation");
        }
        let previous = self
            .ledger
            .live
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                n.checked_add(bytes).filter(|n| *n <= self.limit)
            })
            .map_err(|_| "original schema capacity")?;
        self.ledger
            .peak
            .fetch_max(previous + bytes, Ordering::SeqCst);
        Ok(Permit {
            ledger: Arc::clone(&self.ledger),
            bytes,
            id: self.ledger.next.fetch_add(1, Ordering::SeqCst),
        })
    }
}
fn fixture(text: &str) -> Arc<[u8]> {
    // A real physical footer with a real schema, zero Row Groups. This is not a
    // schema invented for a table with no physical member (such as v6_empty).
    let schema = Arc::new(parse_message_type(text).unwrap());
    let properties = Arc::new(
        WriterProperties::builder()
            .set_writer_version(WriterVersion::PARQUET_1_0)
            .set_statistics_enabled(EnabledStatistics::None)
            .build(),
    );
    let mut bytes = Vec::new();
    SerializedFileWriter::new(&mut bytes, schema, properties)
        .unwrap()
        .close()
        .unwrap();
    bytes.into()
}
fn flat() -> Arc<[u8]> {
    fixture(
        "message source { REQUIRED INT64 exact_name = 2147483647; OPTIONAL BINARY label (UTF8); }",
    )
}
struct Source {
    bytes: Arc<[u8]>,
    deny: Arc<AtomicBool>,
}
struct SourceOwner(Arc<AtomicBool>);
impl Drop for SourceOwner {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}
struct Response<P> {
    bytes: Vec<u8>,
    _permit: P,
}
impl<P> AsRef<[u8]> for Response<P> {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
impl ExactRangeSource for Source {
    type Error = &'static str;
    fn length(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn read_exact<C: PhysicalControl<Error = Self::Error>>(
        &self,
        _: RangePurpose,
        range: Range<u64>,
        scratch_bytes: u64,
        control: &mut C,
    ) -> std::result::Result<Bytes, Self::Error>
    where
        C::Permit: Send + 'static,
    {
        assert!(
            !self.deny.load(Ordering::SeqCst),
            "schema constructor attempted source I/O"
        );
        control.checkpoint()?;
        let permit = control.reserve(scratch_bytes)?;
        let start = usize::try_from(range.start).map_err(|_| "source interval")?;
        let end = usize::try_from(range.end).map_err(|_| "source interval")?;
        let bytes = self
            .bytes
            .get(start..end)
            .ok_or("source interval")?
            .to_vec();
        Ok(Bytes::from_owner(Response {
            bytes,
            _permit: permit,
        }))
    }
}

#[test]
fn same_original_schema_payment_outlives_source_and_prepared_metadata() {
    let mut control = Control::new();
    let dropped = Arc::new(AtomicBool::new(false));
    let deny = Arc::new(AtomicBool::new(false));
    let bytes = flat();
    let source_bytes = Arc::downgrade(&bytes);
    let prepared = prepare_ranges(
        Source {
            bytes,
            deny: deny.clone(),
        },
        SourceOwner(dropped.clone()),
        RangeLimits::bounded_columns(),
        &mut control,
    )
    .unwrap();
    let before = prepared.io_stats();
    deny.store(true, Ordering::SeqCst);
    let owner = prepared.owned_arrow_schema(&mut control).unwrap();
    assert_eq!(prepared.io_stats(), before);
    assert_eq!(owner.schema().field(0).name(), "exact_name");
    assert_eq!(
        owner
            .schema()
            .field(0)
            .metadata()
            .get("PARQUET:field_id")
            .map(String::as_str),
        Some("2147483647")
    );
    let same = owner.clone();
    assert!(Arc::ptr_eq(&owner, &same));
    assert!(Arc::ptr_eq(owner.schema(), same.schema()));
    let schema = Arc::downgrade(owner.schema());
    *control.ledger.watch.lock().unwrap() = Some((owner._permit.id, schema.clone()));
    let original_bytes = owner._permit.bytes;
    drop(prepared);
    assert!(dropped.load(Ordering::SeqCst));
    assert!(source_bytes.upgrade().is_none());
    assert_eq!(control.live(), original_bytes);
    drop(owner);
    assert!(schema.upgrade().is_some());
    assert_eq!(control.live(), original_bytes);
    drop(same);
    assert!(schema.upgrade().is_none());
    assert!(
        control
            .ledger
            .schema_dropped_before_payment
            .load(Ordering::SeqCst)
    );
    assert_eq!(control.live(), 0);
}

#[test]
fn original_refusal_precedes_every_arrow_and_owner_allocation() {
    let mut control = Control::new();
    let prepared = prepare_owned(flat(), (), PhysicalLimits::default(), &mut control).unwrap();
    let before = control.live();
    let handoffs = CONSTRUCTORS.with(std::cell::Cell::get);
    control.refuse = true;
    let (result, stats) = count_allocations(|| prepared.owned_arrow_schema(&mut control));
    assert_eq!(
        result.err().unwrap().into_interrupted(),
        Some("original schema reservation")
    );
    assert_eq!(CONSTRUCTORS.with(std::cell::Cell::get), handoffs);
    assert_eq!(stats.calls, 0, "{stats:?}");
    assert_eq!(control.live(), before);
    drop(prepared);
    assert_eq!(control.live(), 0);
}

#[test]
fn every_schema_checkpoint_preserves_original_error_and_releases_new_payment() {
    let mut control = Control::new();
    let prepared = prepare_owned(flat(), (), PhysicalLimits::default(), &mut control).unwrap();
    let before = control.live();
    control.checks = 0;
    drop(prepared.owned_arrow_schema(&mut control).unwrap());
    let checkpoints = control.checks;
    for ordinal in 0..checkpoints {
        control.checks = 0;
        control.stop = Some(ordinal);
        let result = prepared.owned_arrow_schema(&mut control);
        assert_eq!(
            result.err().unwrap().into_interrupted(),
            Some("original schema checkpoint")
        );
        assert_eq!(control.live(), before);
    }
    control.stop = None;
    control.checks = 0;
    control.panic = Some(checkpoints - 1);
    let fault = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = prepared.owned_arrow_schema(&mut control);
    }));
    assert!(fault.is_err());
    assert_eq!(control.live(), before);
    drop(prepared);
    assert_eq!(control.live(), 0);
}

#[test]
fn source_derived_quote_covers_actual_constructor_layouts_and_overlap() {
    let mut definitions = vec!["message source { REQUIRED INT64 id = -2147483648; }".to_owned()];
    for width in [1, 7, 64, 128] {
        let mut text = "message source {".to_owned();
        for i in 0..width {
            text.push_str(&format!(
                " OPTIONAL BINARY field_{i}_{} (UTF8) = {i};",
                "n".repeat(96)
            ));
        }
        text.push('}');
        definitions.push(text);
    }
    let mut nested = "message source {".to_owned();
    for i in 0..20 {
        nested.push_str(&format!(" OPTIONAL GROUP level_{i} {{"));
    }
    nested.push_str(" OPTIONAL INT64 actual;");
    for _ in 0..21 {
        nested.push('}');
    }
    definitions.push(nested);
    definitions.push("message source { OPTIONAL GROUP names (LIST) { REPEATED GROUP list { OPTIONAL BINARY element (UTF8); } } OPTIONAL GROUP pairs (MAP) { REPEATED GROUP key_value { REQUIRED BINARY key (UTF8); OPTIONAL BINARY value (UTF8); } } }".to_owned());
    for definition in definitions {
        let mut control = Control::new();
        let prepared = prepare_owned(
            fixture(&definition),
            (),
            PhysicalLimits::default(),
            &mut control,
        )
        .unwrap();
        let before = control.live();
        let (quote, stats) = count_allocations(|| {
            let owner = prepared.owned_arrow_schema(&mut control).unwrap();
            let quote = owner._permit.bytes;
            assert!(!owner.schema().fields().is_empty());
            drop(owner);
            quote
        });
        assert!(
            stats.peak_requested_bytes as u64 <= quote,
            "{quote}: {stats:?}"
        );
        assert!(stats.requested_bytes as u64 <= quote, "{quote}: {stats:?}");
        assert_eq!(stats.live_requested_bytes, 0, "{stats:?}");
        assert_eq!(stats.unmatched_deallocation_bytes, 0, "{stats:?}");
        assert_eq!(control.live(), before);
        drop(prepared);
        assert_eq!(control.live(), 0);
    }
}

#[test]
fn exact_hudi_profile_uses_the_same_type_and_collection_admission() {
    let bytes = fixture(
        "message source { OPTIONAL FLOAT f; OPTIONAL DOUBLE d; OPTIONAL INT32 day (DATE); OPTIONAL INT64 stamp (TIMESTAMP(MICROS,true)); OPTIONAL FIXED_LEN_BYTE_ARRAY(5) amount (DECIMAL(10,5)); OPTIONAL GROUP names (LIST) { REPEATED GROUP array { OPTIONAL INT32 n; OPTIONAL BINARY s (UTF8); } } OPTIONAL GROUP lookup (MAP) { REPEATED GROUP key_value { REQUIRED BINARY key (UTF8); OPTIONAL GROUP value { OPTIONAL INT32 n; OPTIONAL BINARY s (UTF8); } } } }",
    );
    let mut control = Control::new();
    // Existing default metadata preparation still accepts declarations; it is
    // the new complete Arrow-schema constructor that refuses unadmitted types.
    let flat_declaration = fixture(
        "message source { OPTIONAL FLOAT f; OPTIONAL DOUBLE d; OPTIONAL INT32 day (DATE); OPTIONAL INT64 stamp (TIMESTAMP(MICROS,true)); OPTIONAL FIXED_LEN_BYTE_ARRAY(5) amount (DECIMAL(10,5)); }",
    );
    let old = prepare_owned(
        flat_declaration,
        (),
        PhysicalLimits::default(),
        &mut control,
    )
    .unwrap();
    let handoffs = CONSTRUCTORS.with(std::cell::Cell::get);
    let (refused, stats) = count_allocations(|| old.owned_arrow_schema(&mut control));
    assert!(matches!(refused, Err(PhysicalError::Unsupported(_))));
    assert_eq!(CONSTRUCTORS.with(std::cell::Cell::get), handoffs);
    assert_eq!(stats.calls, 0);
    drop(old);
    assert_eq!(control.live(), 0);
    let prepared = prepare_owned_with_options(
        bytes,
        (),
        PhysicalLimits::default(),
        PhysicalOptions::hudi_v6_cow(),
        &mut control,
    )
    .unwrap();
    let (owner, stats) = count_allocations(|| prepared.owned_arrow_schema(&mut control).unwrap());
    assert!(
        stats.peak_requested_bytes as u64 <= owner._permit.bytes,
        "{stats:?}"
    );
    assert!(
        stats.requested_bytes as u64 <= owner._permit.bytes,
        "{stats:?}"
    );
    let fields = owner.schema().fields();
    assert_eq!(fields[0].data_type(), &DataType::Float32);
    assert_eq!(fields[1].data_type(), &DataType::Float64);
    assert_eq!(fields[2].data_type(), &DataType::Date32);
    assert_eq!(
        fields[3].data_type(),
        &DataType::Timestamp(arrow_schema::TimeUnit::Microsecond, Some("UTC".into()))
    );
    assert_eq!(fields[4].data_type(), &DataType::Decimal128(10, 5));
    assert!(
        matches!(fields[5].data_type(), DataType::List(element) if matches!(element.data_type(),DataType::Struct(_)))
    );
    assert!(matches!(fields[6].data_type(), DataType::Map(_, false)));
    drop(owner);
    drop(prepared);
    assert_eq!(control.live(), 0);
}

#[test]
fn borrowed_schema_is_independent_and_empty_physical_schema_is_not_invented() {
    let mut control = Control::new();
    let owner = {
        let bytes = flat();
        let prepared =
            crate::physical::prepare(&bytes, PhysicalLimits::default(), &mut control).unwrap();
        prepared.owned_arrow_schema(&mut control).unwrap()
    };
    assert_eq!(owner.schema().field(0).name(), "exact_name");
    assert_eq!(control.live(), owner._permit.bytes);
    drop(owner);
    assert_eq!(control.live(), 0);
    let bytes = fixture("message source {}");
    let prepared = prepare_owned(bytes, (), PhysicalLimits::default(), &mut control).unwrap();
    let handoffs = CONSTRUCTORS.with(std::cell::Cell::get);
    let (result, stats) = count_allocations(|| prepared.owned_arrow_schema(&mut control));
    assert!(matches!(
        result,
        Err(PhysicalError::Unsupported("nonempty-leaf-projection"))
    ));
    assert_eq!(CONSTRUCTORS.with(std::cell::Cell::get), handoffs);
    assert_eq!(stats.calls, 0);
    drop(prepared);
    assert_eq!(control.live(), 0);
}

#[test]
fn original_capacity_one_byte_below_quote_refuses_before_construction() {
    let mut control = Control::new();
    let prepared = prepare_owned(flat(), (), PhysicalLimits::default(), &mut control).unwrap();
    let baseline = control.live();
    let owner = prepared.owned_arrow_schema(&mut control).unwrap();
    let quote = owner._permit.bytes;
    drop(owner);
    control.limit = baseline + quote - 1;
    let handoffs = CONSTRUCTORS.with(std::cell::Cell::get);
    let (result, stats) = count_allocations(|| prepared.owned_arrow_schema(&mut control));
    assert_eq!(
        result.err().unwrap().into_interrupted(),
        Some("original schema capacity")
    );
    assert_eq!(CONSTRUCTORS.with(std::cell::Cell::get), handoffs);
    assert_eq!(stats.calls, 0);
    assert_eq!(control.live(), baseline);
    drop(prepared);
    assert_eq!(control.live(), 0);
}

#[test]
fn hudi_int64_decimal_keeps_original_decimal_schema_and_does_not_widen_main_flat_modes() {
    let bytes = fixture("message source { OPTIONAL INT64 amount (DECIMAL(10,5)); }");
    let mut control = Control::new();
    let prepared = crate::physical::prepare_with_options(
        &bytes,
        PhysicalLimits::default(),
        PhysicalOptions::hudi_v6_cow(),
        &mut control,
    )
    .unwrap();
    let handoffs = CONSTRUCTORS.with(std::cell::Cell::get);
    for flat_owned in [false, true] {
        let (result, stats) = count_allocations(|| {
            if flat_owned {
                crate::physical::schema_only::quote_flat_owned::<Permit, (), _>(
                    &prepared.view(),
                    &mut control,
                )
            } else {
                crate::physical::schema_only::quote::<Permit, (), _>(&prepared.view(), &mut control)
            }
        });
        assert!(matches!(result, Err(PhysicalError::Unsupported(_))));
        assert_eq!(stats.calls, 0);
        assert_eq!(CONSTRUCTORS.with(std::cell::Cell::get), handoffs);
    }
    let (flat, stats) = count_allocations(|| {
        crate::physical::levels::estimate_flat_owned_with_options(
            prepared.schema(),
            &[0],
            &PhysicalLimits::default(),
            crate::physical::scalar::ScalarPolicy::Original,
            &mut Work::new(100000),
            &mut control,
            PhysicalOptions::hudi_v6_cow(),
        )
    });
    assert!(matches!(flat, Err(PhysicalError::Unsupported(_))));
    assert_eq!(stats.calls, 0);
    let (owner, stats) = count_allocations(|| prepared.owned_arrow_schema(&mut control).unwrap());
    assert_eq!(
        owner.schema().field(0).data_type(),
        &DataType::Decimal128(10, 5)
    );
    assert!(stats.requested_bytes as u64 <= owner._permit.bytes);
    assert!(stats.peak_requested_bytes as u64 <= owner._permit.bytes);
    drop(owner);
    drop(prepared);
    assert_eq!(control.live(), 0);
    for options in [PhysicalOptions::default(), PhysicalOptions::gzip_pages()] {
        let prepared = crate::physical::prepare_with_options(
            &bytes,
            PhysicalLimits::default(),
            options,
            &mut control,
        )
        .unwrap();
        let (result, stats) = count_allocations(|| prepared.owned_arrow_schema(&mut control));
        assert!(matches!(result, Err(PhysicalError::Unsupported(_))));
        assert_eq!(stats.calls, 0);
        drop(prepared);
        assert_eq!(control.live(), 0);
    }
}
