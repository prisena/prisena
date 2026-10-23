use prisena_ocf::complete::{
    CompleteCause as Cause, CompleteCheck, CompleteCodec, CompleteControl, check_complete,
};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
#[derive(Debug, PartialEq, Eq)]
enum Reason {
    Cancel,
}
struct Permit {
    used: Arc<AtomicU64>,
    bytes: u64,
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.used.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}
struct Current {
    used: Arc<AtomicU64>,
}
impl CompleteControl for Current {
    type Error = Reason;
    type Permit = Permit;
    fn checkpoint(&mut self) -> Result<(), Reason> {
        Ok(())
    }
    fn reserve_working(&mut self, bytes: u64) -> Result<Permit, Reason> {
        self.used.fetch_add(bytes, Ordering::AcqRel);
        Ok(Permit {
            used: Arc::clone(&self.used),
            bytes,
        })
    }
}
fn current() -> Current {
    Current {
        used: Arc::new(AtomicU64::new(0)),
    }
}
fn alive() -> CompleteCheck<Reason> {
    Arc::new(|| Ok(()))
}
fn source(path: &str) -> Arc<[u8]> {
    Arc::from(std::fs::read(path).unwrap())
}
fn run(kind: usize, path: &str, codec: CompleteCodec) {
    let bytes = source(path);
    let mut c = current();
    let ledger = Arc::clone(&c.used);
    let mut rows = 0;
    let slots = if kind == 2 { 10usize } else { 14usize };
    let alias_owner = c
        .reserve_working((slots * std::mem::size_of::<arrow_array::ArrayRef>()) as u64)
        .unwrap();
    let mut aliases = Vec::with_capacity(slots);
    let token = check_complete(
        Arc::clone(&bytes),
        (),
        codec,
        &mut c,
        alive(),
        |i, c| super::canonical::header(i, kind, c),
        |b, c| {
            super::canonical::rows(b, kind, &mut rows, c)?;
            for column in b.columns() {
                aliases.push(Arc::clone(column));
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(rows, if kind == 2 { 2 } else { 1 });
    assert_eq!(token.observation().rows, rows as u64);
    assert_eq!(token.observation().physical_eof, bytes.len() as u64);
    assert!(token.matches_source(&bytes));
    let held = ledger.load(Ordering::Acquire);
    assert!(held > 0);
    drop(c);
    assert_eq!(ledger.load(Ordering::Acquire), held);
    assert!(aliases.iter().all(|a| !a.is_empty() && a.len() <= rows));
    for alias in &aliases {
        if let Some(paths) = alias.as_any().downcast_ref::<arrow_array::StringArray>() {
            assert!(paths.value(0).ends_with("-m0.avro"));
        }
        if let Some(data) = alias.as_any().downcast_ref::<arrow_array::StructArray>() {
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
    drop(token);
    assert_eq!(ledger.load(Ordering::Acquire), 0);
}
#[test]
fn new_null_canonical_lists_and_all_raw_manifest_records() {
    for (kind, path) in [
        super::canonical::LIST1,
        super::canonical::LIST2,
        super::canonical::MANIFEST,
    ]
    .into_iter()
    .enumerate()
    {
        run(kind, path, CompleteCodec::Null);
    }
}
#[test]
fn raw_metrics_refuse_every_normalization_loss() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures");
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
        let mut c = current();
        let mut seen = 0;
        let bytes = source(&format!("{base}/pyiceberg-v2-data-null-{label}.avro"));
        let e = check_complete(
            bytes,
            (),
            CompleteCodec::Null,
            &mut c,
            alive(),
            |i, c| super::canonical::header(i, 2, c),
            |b, c| super::canonical::rows(b, 2, &mut seen, c),
        )
        .err()
        .unwrap();
        assert!(matches!(e.cause(),Cause::Unsupported(actual)if *actual==reason));
        assert_eq!(seen, 0);
        let used = Arc::clone(&c.used);
        drop(c);
        assert!(used.load(Ordering::Acquire) > 0);
        drop(e);
        assert_eq!(used.load(Ordering::Acquire), 0);
    }
}
#[test]
fn compiled_codecs_do_not_expand_null_source_policy() {
    for name in [
        "original-manifest-list-v2-1.avro",
        "original-manifest-list-v2-2.avro",
        "original-pyiceberg-v2-data.avro",
    ] {
        let mut c = current();
        let bytes = source(&format!(
            "{}/{name}",
            concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures")
        ));
        let e = check_complete(
            bytes,
            (),
            CompleteCodec::Null,
            &mut c,
            alive(),
            |_, _| Ok(()),
            |_, _| Ok(()),
        )
        .err()
        .unwrap();
        assert!(matches!(
            e.cause(),
            Cause::Unsupported("capture profile requires null codec")
        ));
        drop(e);
        assert_eq!(c.used.load(Ordering::Acquire), 0);
    }
}
#[cfg(feature = "native-deflate")]
#[test]
fn original_java_and_new_proper_deflate_manifest_succeed_but_original_py_tail_is_refused() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures");
    for (kind, name) in [
        "original-manifest-list-v2-1.avro",
        "original-manifest-list-v2-2.avro",
        "new-proper-deflate-pyiceberg-v2-data.avro",
    ]
    .into_iter()
    .enumerate()
    {
        run(
            kind,
            &format!("{base}/{name}"),
            CompleteCodec::NativeZlibRsDeflateV1,
        );
    }
    let mut c = current();
    let e = check_complete(
        source(&format!("{base}/original-pyiceberg-v2-data.avro")),
        (),
        CompleteCodec::NativeZlibRsDeflateV1,
        &mut c,
        alive(),
        |_, _| panic!("must refuse before Header policy and schema"),
        |_, _| panic!("must refuse before row decode"),
    )
    .err()
    .unwrap();
    assert!(matches!(e.cause(),Cause::Invalid(s)if s=="Deflate trailing stored bytes"));
    drop(e);
    assert_eq!(c.used.load(Ordering::Acquire), 0);
}
#[test]
fn every_legacy_avro_type_alias_is_the_shared_ocf_identity() {
    use std::any::TypeId;
    assert_eq!(
        TypeId::of::<prisena_avro::AvroOpenBudget>(),
        TypeId::of::<prisena_ocf::OcfOpenBudget>()
    );
    assert_eq!(
        TypeId::of::<prisena_avro::AvroInspection>(),
        TypeId::of::<prisena_ocf::OcfInspection>()
    );
    assert_eq!(
        TypeId::of::<prisena_avro::AvroMetadata>(),
        TypeId::of::<prisena_ocf::OcfMetadata>()
    );
    assert_eq!(
        TypeId::of::<prisena_avro::AvroBlock>(),
        TypeId::of::<prisena_ocf::OcfBlock>()
    );
    assert_eq!(
        TypeId::of::<prisena_avro::AvroSchemaNode>(),
        TypeId::of::<prisena_ocf::OcfSchemaNode>()
    );
    assert_eq!(
        TypeId::of::<prisena_avro::AvroReadBudget>(),
        TypeId::of::<prisena_ocf::OcfReadBudget>()
    );
}

#[test]
fn borrowed_metric_work_and_typed_cancel_are_preserved_without_normalization() {
    use super::raw_metrics::{BoundRule, FieldRule, Limits};
    let data =
        super::raw_fixtures::metric_data("value_counts", &[Some(7)], &[Some(11)], None, true);
    let rules = [FieldRule {
        id: 7,
        bound: BoundRule {
            exact: Some(4),
            max: 4,
            utf8: false,
        },
    }];
    let mut c = current();
    let e = super::raw_metrics::validate(
        &data,
        0,
        &rules,
        Limits {
            max_pairs: 1024,
            max_comparisons: 0,
        },
        &mut c,
    )
    .err()
    .unwrap();
    assert!(matches!(
        e,
        Cause::Unsupported("raw metric comparison/work ceiling")
    ));
    struct Cancel(Current);
    impl CompleteControl for Cancel {
        type Error = Reason;
        type Permit = Permit;
        fn checkpoint(&mut self) -> Result<(), Reason> {
            Err(Reason::Cancel)
        }
        fn reserve_working(&mut self, n: u64) -> Result<Permit, Reason> {
            self.0.reserve_working(n)
        }
    }
    let mut c = Cancel(current());
    let e = super::raw_metrics::validate(&data, 0, &rules, Limits::default(), &mut c)
        .err()
        .unwrap();
    assert!(matches!(e, Cause::Interrupted(Reason::Cancel)));
    assert_eq!(c.0.used.load(Ordering::Acquire), 0);
}
