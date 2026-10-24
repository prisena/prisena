use prisena_ocf::OcfInspection;
#[path = "../src/canonical.rs"]
mod canonical;
#[path = "../src/nested_fixture.rs"]
mod nested_fixture;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static CALLS: AtomicUsize = AtomicUsize::new(0);
static REALLOCS: AtomicUsize = AtomicUsize::new(0);
static LARGEST: AtomicUsize = AtomicUsize::new(0);
static BASE: AtomicUsize = AtomicUsize::new(0);
static ADMITTED: AtomicUsize = AtomicUsize::new(0);
static VIOLATIONS: AtomicUsize = AtomicUsize::new(0);
fn added(size: usize) {
    let live = LIVE.fetch_add(size, Ordering::Relaxed) + size;
    if ACTIVE.load(Ordering::Relaxed) {
        PEAK.fetch_max(live, Ordering::Relaxed);
        if live.saturating_sub(BASE.load(Ordering::Relaxed)) > ADMITTED.load(Ordering::Relaxed) {
            VIOLATIONS.fetch_add(1, Ordering::Relaxed);
        }
        LARGEST.fetch_max(size, Ordering::Relaxed);
        CALLS.fetch_add(1, Ordering::Relaxed);
    }
}
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let result = unsafe { System.alloc(layout) };
        if !result.is_null() {
            added(layout.size());
        }
        result
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let result = unsafe { System.alloc_zeroed(layout) };
        if !result.is_null() {
            added(layout.size());
        }
        result
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
    }
    unsafe fn realloc(&self, ptr: *mut u8, old: Layout, new_size: usize) -> *mut u8 {
        // Conservatively count old+new requested layouts during realloc even
        // if the system allocator extends in place. This is not malloc RSS.
        added(new_size);
        if ACTIVE.load(Ordering::Relaxed) {
            REALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        let result = unsafe { System.realloc(ptr, old, new_size) };
        LIVE.fetch_sub(
            if result.is_null() {
                new_size
            } else {
                old.size()
            },
            Ordering::Relaxed,
        );
        result
    }
}
#[global_allocator]
static ALLOCATOR: Counting = Counting;

struct Sample {
    before: usize,
    after: usize,
    peak: usize,
    calls: usize,
    reallocs: usize,
    largest: usize,
}
fn measure<T>(f: impl FnOnce() -> T) -> (T, Sample) {
    let before = LIVE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    BASE.store(before, Ordering::Relaxed);
    VIOLATIONS.store(0, Ordering::Relaxed);
    CALLS.store(0, Ordering::Relaxed);
    REALLOCS.store(0, Ordering::Relaxed);
    LARGEST.store(0, Ordering::Relaxed);
    ACTIVE.store(true, Ordering::Relaxed);
    let result = f();
    ACTIVE.store(false, Ordering::Relaxed);
    (
        result,
        Sample {
            before,
            after: LIVE.load(Ordering::Relaxed),
            peak: PEAK.load(Ordering::Relaxed),
            calls: CALLS.load(Ordering::Relaxed),
            reallocs: REALLOCS.load(Ordering::Relaxed),
            largest: LARGEST.load(Ordering::Relaxed),
        },
    )
}

use prisena_ocf::complete::{
    CompleteCause as Cause, CompleteCheck as OwnedCheck, CompleteCodec, CompleteControl as Control,
    check_complete,
};
use std::sync::atomic::AtomicU64;
struct Ledger {
    used: AtomicU64,
}
struct Permit {
    ledger: Arc<Ledger>,
    bytes: u64,
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.ledger.used.fetch_sub(self.bytes, Ordering::AcqRel);
        ADMITTED.fetch_sub(self.bytes as usize, Ordering::Relaxed);
    }
}
#[derive(Debug)]
enum Reason {
    Refused,
}
struct Current {
    ledger: Arc<Ledger>,
    reserves: usize,
    fail: Option<usize>,
}
impl Control for Current {
    type Error = Reason;
    type Permit = Permit;
    fn checkpoint(&mut self) -> Result<(), Reason> {
        Ok(())
    }
    fn reserve_working(&mut self, bytes: u64) -> Result<Permit, Reason> {
        self.reserves += 1;
        if self.fail == Some(self.reserves) {
            return Err(Reason::Refused);
        }
        self.ledger.used.fetch_add(bytes, Ordering::AcqRel);
        ADMITTED.fetch_add(bytes as usize, Ordering::Relaxed);
        Ok(Permit {
            ledger: Arc::clone(&self.ledger),
            bytes,
        })
    }
}
fn long(out: &mut Vec<u8>, value: i64) {
    let mut v = ((value as u64) << 1) ^ ((value >> 63) as u64);
    while v >= 128 {
        out.push(v as u8 | 128);
        v >>= 7;
    }
    out.push(v as u8);
}
fn bytes(out: &mut Vec<u8>, value: &[u8]) {
    long(out, value.len() as i64);
    out.extend_from_slice(value);
}
fn ocf(schema: &str, rows: usize, payload: &[u8], extra: Option<(&str, &[u8])>) -> Arc<[u8]> {
    let mut out = b"Obj\x01".to_vec();
    long(&mut out, if extra.is_some() { 2 } else { 1 });
    bytes(&mut out, b"avro.schema");
    bytes(&mut out, schema.as_bytes());
    if let Some((k, v)) = extra {
        bytes(&mut out, k.as_bytes());
        bytes(&mut out, v);
    }
    long(&mut out, 0);
    out.extend_from_slice(b"ocf-admitted-001");
    if rows > 0 {
        long(&mut out, rows as i64);
        bytes(&mut out, payload);
        out.extend_from_slice(b"ocf-admitted-001");
    }
    Arc::from(out)
}
const INT: &str = r#"{"type":"record","name":"R","fields":[{"name":"v","type":"int"}]}"#;
const EMPTY: &str = r#"{"type":"record","name":"R","fields":[]}"#;
fn run(name: &str, source: Arc<[u8]>, expect_ok: bool, fail: Option<usize>) {
    run_kind(name, source, expect_ok, fail, false)
}
fn run_kind(name: &str, source: Arc<[u8]>, expect_ok: bool, fail: Option<usize>, metadata: bool) {
    assert_eq!(ADMITTED.load(Ordering::Acquire), 0);
    let mut control = Current {
        ledger: Arc::new(Ledger {
            used: AtomicU64::new(0),
        }),
        reserves: 0,
        fail,
    };
    let ledger = Arc::clone(&control.ledger);
    let mut aliases = Vec::new();
    let mut alias_owner = None;
    let owned: OwnedCheck<Reason> = Arc::new(|| Ok(()));
    let (result, sample) = measure(|| {
        check_complete(
            Arc::clone(&source),
            (),
            CompleteCodec::Null,
            &mut control,
            Arc::clone(&owned),
            |_, _| Ok(()),
            |b, c| {
                if metadata {
                    let data = b
                        .column(1)
                        .as_any()
                        .downcast_ref::<arrow_array::StructArray>()
                        .unwrap();
                    let rules = [
                        raw_metrics::FieldRule {
                            id: 7,
                            bound: raw_metrics::BoundRule {
                                exact: Some(4),
                                max: 4,
                                utf8: false,
                            },
                        },
                        raw_metrics::FieldRule {
                            id: 8,
                            bound: raw_metrics::BoundRule {
                                exact: None,
                                max: 64 * 1024,
                                utf8: true,
                            },
                        },
                    ];
                    for row in 0..b.num_rows() {
                        raw_metrics::validate(
                            data,
                            row,
                            &rules,
                            raw_metrics::Limits::default(),
                            c,
                        )?;
                    }
                }
                if b.num_columns() > 0 && alias_owner.is_none() {
                    let (container, owner) = fund_alias_container(c)?;
                    aliases = container;
                    alias_owner = Some(owner);
                }
                for column in b.columns() {
                    aliases.push(Arc::clone(column));
                }
                Ok(())
            },
        )
    });
    assert_eq!(result.is_ok(), expect_ok, "{name}: wrong success/refusal");
    let violations = VIOLATIONS.load(Ordering::Acquire);
    assert_eq!(
        violations, 0,
        "{name}: allocated before covering prior admission"
    );
    let held = ledger.used.load(Ordering::Acquire);
    let returned_live = LIVE.load(Ordering::Acquire) - sample.before;
    if expect_ok {
        let token = result.as_ref().unwrap();
        assert_eq!(token.observation().rows, token.inspection().total_rows);
        assert_eq!(token.observation().physical_eof, source.len() as u64);
    } else {
        assert!(matches!(
            result.as_ref().err().unwrap().cause(),
            Cause::Invalid(_) | Cause::Resource(_) | Cause::Unsupported(_)
        ));
    }
    assert!(returned_live as u64 <= held);
    assert!(held > 0);
    drop(control);
    assert_eq!(
        ledger.used.load(Ordering::Acquire),
        held,
        "same prior permit survives Control release"
    );
    // Read actual retained Array aliases after producer and Control release.
    for alias in &aliases {
        assert!(!alias.is_empty());
        if let Some(values) = alias.as_any().downcast_ref::<arrow_array::Int32Array>() {
            assert_eq!(values.value(0), 1);
        }
        if let Some(data) = alias.as_any().downcast_ref::<arrow_array::StructArray>() {
            assert_eq!(
                data.column(3)
                    .as_any()
                    .downcast_ref::<arrow_array::FixedSizeBinaryArray>()
                    .unwrap()
                    .value(0),
                b"ABCD"
            );
        }
        if let Some(values) = alias.as_any().downcast_ref::<arrow_array::StringArray>() {
            assert_eq!(values.value(0).as_bytes(), &[b'x'; 64]);
        }
    }
    drop(aliases);
    drop(alias_owner);
    drop(result);
    assert_eq!(ledger.used.load(Ordering::Acquire), 0);
    assert_eq!(ADMITTED.load(Ordering::Acquire), 0);
    assert_eq!(
        LIVE.load(Ordering::Acquire),
        sample.before,
        "{name}: module-owned allocation survived result/alias release"
    );
    println!(
        "{name}\tbefore={}\treturned={}\tpeakDelta={}\tpriorHeld={}\tcalls={}\treallocs={}\tlargest={}\tviolations={}",
        sample.before,
        returned_live,
        sample.peak - sample.before,
        held,
        sample.calls,
        sample.reallocs,
        sample.largest,
        violations
    );
}
fn main() {
    let fixture_root = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures");
    println!("Requested Rust Layout probe; no allocator usable-size/RSS/native acceptance claim.");
    // Independent positive control: the allocation detector must detect an
    // unadmitted Rust requested Layout. No application resource claim here.
    ADMITTED.store(0, Ordering::Relaxed);
    let (unadmitted, sample) = measure(|| Box::new([0u8; 4096]));
    assert!(VIOLATIONS.load(Ordering::Acquire) > 0);
    assert_eq!(sample.largest, 4096);
    drop(unadmitted);
    // Exact pinned macOS hidden allocation: first lock requests64B native Box.
    let mutex = std::sync::Mutex::new(());
    ADMITTED.store(64, Ordering::Relaxed);
    let (_, native) = measure(|| {
        let lock = mutex.lock().unwrap();
        drop(lock);
    });
    assert_eq!(
        (native.calls, native.largest, native.after - native.before),
        (1, 64, 64)
    );
    assert_eq!(VIOLATIONS.load(Ordering::Acquire), 0);
    drop(mutex);
    ADMITTED.store(0, Ordering::Relaxed);
    println!(
        "nativeMutexFirstLock: requests1 largest64 retained64; detectorpositivecontrol4096 confirmed"
    );
    // Warm known runtime globals before the independent observation epochs.
    run("warmup", ocf(INT, 1, &[2], None), true, None);
    run(
        "caller-alias-prior-refusal",
        ocf(INT, 1, &[2], None),
        false,
        Some(6),
    );
    run("zero-width", ocf(EMPTY, 4096, &[], None), true, None);
    run("header-only", ocf(EMPTY, 0, &[], None), true, None);
    run(
        "all-aliases-int",
        ocf(INT, 4096, &vec![2; 4096], None),
        true,
        None,
    );
    let mut schema = String::from(r#"{"type":"record","name":"R","fields":["#);
    for n in 0..16 {
        if n > 0 {
            schema.push(',');
        }
        schema.push_str(&format!(r#"{{"name":"f{n}","type":"int"}}"#));
    }
    schema.push_str("]}");
    run(
        "wide-all-aliases-int",
        ocf(&schema, 4096, &vec![2; 4096 * 16], None),
        true,
        None,
    );
    let string_schema =
        r#"{"type":"record","name":"R","fields":[{"name":"v","type":["null","string"]}]}"#;
    let mut nullable_strings = Vec::new();
    for _ in 0..4096 {
        nullable_strings.push(2);
        bytes(&mut nullable_strings, &[b'x'; 64]);
    }
    run(
        "all-aliases-strings",
        ocf(string_schema, 4096, &nullable_strings, None),
        true,
        None,
    );
    run(
        "truncated-datum-error",
        ocf(INT, 4096, &vec![2; 4095], None),
        false,
        None,
    );
    run(
        "row-resource-refusal",
        ocf(INT, 1, &[2], None),
        false,
        Some(5),
    );
    let codec = vec![0; 16000];
    run(
        "header-owned-error",
        ocf(EMPTY, 0, &[], Some(("avro.codec", &codec))),
        false,
        None,
    );
    let bad = format!(
        r#"{{"type":"record","name":"R","fields":[{{"name":"v","type":"{}"}}]}}"#,
        "X".repeat(16000)
    );
    run("schema-owned-error", ocf(&bad, 0, &[], None), false, None);
    {
        // Reuse the exact public-entry allocator/permit/last-owner checks.
        let raw_key_schema = r#"{"$serde_json::private::RawValue":"{}"}"#;
        let mut number_key_schema =
            String::from(r#"{"type":"record","name":"R","fields":[],"opaque":{"#);
        number_key_schema.push_str(&" ".repeat(200_000));
        number_key_schema.push_str(r#""\u0024serde_json::private::Number":"0"}}"#);
        let number_offset = number_key_schema
            .find(r#""\u0024serde_json::private::Number""#)
            .unwrap();
        assert!((100_000..256 * 1024).contains(&number_offset));
        for (schema, offset) in [
            (raw_key_schema, 1),
            (number_key_schema.as_str(), number_offset),
        ] {
            let expected =
                format!("Avro schema JSON object key rejected by caller policy at byte {offset}");
            canonical_route_probe(0, ocf(schema, 0, &[], None), None, Some(&expected), false);
            #[cfg(feature = "native-deflate")]
            canonical_route_probe(0, ocf(schema, 0, &[], None), None, Some(&expected), true);
        }
    }
    let one = nested_fixture::nested_payload(false, false);
    let mut all = Vec::new();
    for _ in 0..129 {
        all.extend_from_slice(&one);
    }
    run_kind(
        "metadata-nested-ref-decimal-all-aliases",
        ocf(nested_fixture::NESTED_METADATA, 129, &all, None),
        true,
        None,
        true,
    );
    run_kind(
        "metadata-raw-duplicate-refusal",
        ocf(
            nested_fixture::NESTED_METADATA,
            1,
            &nested_fixture::nested_payload(true, false),
            None,
        ),
        false,
        None,
        true,
    );
    run_kind(
        "metadata-bad-sized-collection",
        ocf(
            nested_fixture::NESTED_METADATA,
            1,
            &nested_fixture::nested_payload(false, true),
            None,
        ),
        false,
        None,
        true,
    );
    run_kind(
        "metadata-row-prior-refusal",
        ocf(nested_fixture::NESTED_METADATA, 1, &one, None),
        false,
        Some(5),
        true,
    );
    for (kind, path) in [canonical::LIST1, canonical::LIST2, canonical::MANIFEST]
        .into_iter()
        .enumerate()
    {
        canonical_probe(kind, Arc::from(std::fs::read(path).unwrap()), None, None);
        canonical_probe(kind, Arc::from(std::fs::read(path).unwrap()), Some(5), None);
    }
    for (label, reason) in [
        (
            "duplicate",
            "raw metric duplicate field ID (before normalization)",
        ),
        (
            "negative",
            "raw negative numeric metric (before normalization)",
        ),
        (
            "unknown",
            "raw metric unknown field ID (before normalization)",
        ),
        ("utf8", "raw metric bound byte representation"),
    ] {
        let path = format!("{fixture_root}/pyiceberg-v2-data-null-{label}.avro");
        canonical_probe(
            2,
            Arc::from(std::fs::read(path).unwrap()),
            None,
            Some(reason),
        );
    }
    #[cfg(feature = "native-deflate")]
    {
        for (kind, name) in [
            "original-manifest-list-v2-1.avro",
            "original-manifest-list-v2-2.avro",
            "new-proper-deflate-pyiceberg-v2-data.avro",
        ]
        .into_iter()
        .enumerate()
        {
            let fixture_root = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures");
            let path = format!("{fixture_root}/{name}");
            canonical_route_probe(
                kind,
                Arc::from(std::fs::read(&path).unwrap()),
                None,
                None,
                true,
            );
            canonical_route_probe(
                kind,
                Arc::from(std::fs::read(path).unwrap()),
                Some(if kind == 2 { 7 } else { 6 }),
                None,
                true,
            );
        }
        canonical_route_probe(
            2,
            Arc::from(
                std::fs::read(format!("{fixture_root}/original-pyiceberg-v2-data.avro")).unwrap(),
            ),
            None,
            Some("Deflate trailing stored bytes"),
            true,
        );
    }
    raw_semantic_probe();
}

// External trusted semantic consumer fixtures, never a neutral OCF format route.
#[path = "../src/raw_fixtures.rs"]
mod raw_metric_fixtures;
#[path = "../src/raw_metrics.rs"]
mod raw_metrics;
fn raw_semantic_probe() {
    use raw_metrics::{BoundRule, FieldRule, Limits};
    let rules = [FieldRule {
        id: 7,
        bound: BoundRule {
            exact: Some(4),
            max: 4,
            utf8: false,
        },
    }];
    for (name, data, valid) in [
        (
            "raw-numeric-valid",
            raw_metric_fixtures::metric_data("value_counts", &[Some(7)], &[Some(11)], None, true),
            true,
        ),
        (
            "raw-duplicate-before-map",
            raw_metric_fixtures::metric_data(
                "value_counts",
                &[Some(7), Some(7)],
                &[Some(11), Some(12)],
                None,
                true,
            ),
            false,
        ),
        (
            "raw-negative-before-filter",
            raw_metric_fixtures::metric_data("value_counts", &[Some(7)], &[Some(-1)], None, true),
            false,
        ),
        (
            "raw-unknown-id-before-filter",
            raw_metric_fixtures::metric_data("value_counts", &[Some(88)], &[Some(1)], None, true),
            false,
        ),
        (
            "raw-bound-byte-width",
            raw_metric_fixtures::metric_data(
                "lower_bounds",
                &[Some(7)],
                &[],
                Some(&[Some(&[1, 2, 3])]),
                true,
            ),
            false,
        ),
    ] {
        let mut control = Current {
            ledger: Arc::new(Ledger {
                used: AtomicU64::new(0),
            }),
            reserves: 0,
            fail: None,
        };
        let (result, meter) =
            measure(|| raw_metrics::validate(&data, 0, &rules, Limits::default(), &mut control));
        assert_eq!(result.is_ok(), valid);
        assert_eq!(meter.calls, 0);
        assert_eq!(meter.peak, meter.before);
        assert_eq!(meter.after, meter.before);
        assert_eq!(control.reserves, 0);
        assert_eq!(ADMITTED.load(Ordering::Acquire), 0);
        println!("{name}\tborrowedTrustedArraySemanticOnly\tallocations0\treserves0");
    }
}

fn canonical_probe(kind: usize, source: Arc<[u8]>, fail: Option<usize>, refusal: Option<&str>) {
    canonical_route_probe(kind, source, fail, refusal, false)
}
fn canonical_route_probe(
    kind: usize,
    source: Arc<[u8]>,
    fail: Option<usize>,
    refusal: Option<&str>,
    native: bool,
) {
    #[cfg(not(feature = "native-deflate"))]
    assert!(!native);
    assert_eq!(ADMITTED.load(Ordering::Acquire), 0);
    let mut c = Current {
        ledger: Arc::new(Ledger {
            used: AtomicU64::new(0),
        }),
        reserves: 0,
        fail,
    };
    let ledger = Arc::clone(&c.ledger);
    let mut aliases = Vec::new();
    let mut alias_owner = None;
    let owned: OwnedCheck<Reason> = Arc::new(|| Ok(()));
    let mut rows = 0;
    let (result, sample) = measure(|| {
        let mut header = |i: &crate::OcfInspection, c: &mut Current| canonical::header(i, kind, c);
        let mut visitor = |b: &arrow_array::RecordBatch, c: &mut Current| {
            canonical::rows(b, kind, &mut rows, c)?;
            if b.num_columns() > 0 && alias_owner.is_none() {
                let (container, owner) = fund_alias_container(c)?;
                aliases = container;
                alias_owner = Some(owner);
            }
            for column in b.columns() {
                aliases.push(Arc::clone(column));
            }
            Ok(())
        };
        #[cfg(feature = "native-deflate")]
        if native {
            return check_complete(
                Arc::clone(&source),
                (),
                CompleteCodec::NativeZlibRsDeflateV1,
                &mut c,
                Arc::clone(&owned),
                &mut header,
                &mut visitor,
            );
        }
        check_complete(
            Arc::clone(&source),
            (),
            CompleteCodec::Null,
            &mut c,
            Arc::clone(&owned),
            &mut header,
            &mut visitor,
        )
    });
    assert_eq!(
        result.is_ok(),
        fail.is_none() && refusal.is_none(),
        "canonical{kind}: unexpected success/refusal"
    );
    assert_eq!(
        VIOLATIONS.load(Ordering::Acquire),
        0,
        "canonical allocation before covering prior permit"
    );
    let held = ledger.used.load(Ordering::Acquire);
    let returned = LIVE.load(Ordering::Acquire) - sample.before;
    assert!(held > 0 && returned as u64 <= held);
    if let Ok(token) = &result {
        assert_eq!(rows, if kind == 2 { 2 } else { 1 });
        assert_eq!(token.observation().rows, rows as u64);
        assert_eq!(token.observation().physical_eof, source.len() as u64);
        assert!(token.matches_source(&source));
    } else if let Some(expected) = refusal {
        assert!(match result.as_ref().err().unwrap().cause() {
            Cause::Unsupported(actual) => *actual == expected,
            Cause::Invalid(actual) => actual == expected,
            _ => false,
        });
    } else {
        assert!(matches!(
            *result.as_ref().err().unwrap().cause(),
            Cause::Resource(Reason::Refused)
        ));
    }
    drop(c);
    assert_eq!(ledger.used.load(Ordering::Acquire), held);
    // Actual naked Array aliases remain readable only while token/error owner lives.
    for alias in &aliases {
        if let Some(path) = alias.as_any().downcast_ref::<arrow_array::StringArray>() {
            assert!(path.value(0).ends_with("-m0.avro"));
        }
        if let Some(data) = alias.as_any().downcast_ref::<arrow_array::StructArray>() {
            let sizes = data
                .column(5)
                .as_any()
                .downcast_ref::<arrow_array::Int64Array>()
                .unwrap();
            assert!((1000..=1001).contains(&sizes.value(0)));
            let paths = data
                .column(1)
                .as_any()
                .downcast_ref::<arrow_array::StringArray>()
                .unwrap();
            assert!(paths.value(0).ends_with(".parquet"));
        }
    }
    drop(aliases);
    drop(alias_owner);
    drop(result);
    assert_eq!(ledger.used.load(Ordering::Acquire), 0);
    assert_eq!(ADMITTED.load(Ordering::Acquire), 0);
    assert_eq!(LIVE.load(Ordering::Acquire), sample.before);
    println!(
        "canonical{kind}-native{native}-fail{fail:?}-refusal{refusal:?}\trows={rows}\treturned={returned}\tpeakDelta={}\tpriorHeld={held}\tcalls={}\treallocs={}\tlargest={}\tviolations0",
        sample.peak - sample.before,
        sample.calls,
        sample.reallocs,
        sample.largest
    );
}

// Caller-side allocation, separate from OCF's internal row/buffer allowance.
// The fixed maximum is <=256 columns *64 batches for this known profile.
fn fund_alias_container(
    c: &mut Current,
) -> Result<(Vec<arrow_array::ArrayRef>, Permit), Cause<Reason>> {
    let slots = 256 * 64;
    let p = c
        .reserve_working((slots * std::mem::size_of::<arrow_array::ArrayRef>()) as u64)
        .map_err(Cause::Resource)?;
    Ok((Vec::with_capacity(slots), p))
}
