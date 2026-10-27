//! Same-source call multiplicity and first-error proof for the narrow P bill.
//! Trusted fixtures supply objects, never a native allowance or source grant.
use super::checked_metadata_reader::CheckedCatalog;
use super::exact_snapshot_query::{SNAPSHOT_ID, build_fixture, build_v1_fixture, freeze_fixture};
use iceberg::scan::{InlineScanMetadataReader, TableScanBuilder};
use iceberg::spec::{Manifest, ManifestFile, ManifestList, SnapshotRef, TableMetadataRef};
use iceberg::{Error, ErrorKind, Runtime, TableIdent};
use std::fmt;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Debug)]
struct Stop;
impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("original inline stop")
    }
}
impl std::error::Error for Stop {}
#[derive(Debug)]
struct Counted {
    inner: Arc<CheckedCatalog>,
    fail_at: usize,
    checks: AtomicUsize,
    lists: AtomicUsize,
    manifests: AtomicUsize,
    stop: Arc<Stop>,
}
impl Counted {
    fn new(inner: Arc<CheckedCatalog>, fail_at: usize) -> Self {
        Self {
            inner,
            fail_at,
            checks: AtomicUsize::new(0),
            lists: AtomicUsize::new(0),
            manifests: AtomicUsize::new(0),
            stop: Arc::new(Stop),
        }
    }
}
impl InlineScanMetadataReader for Counted {
    fn check_live(&self) -> iceberg::Result<()> {
        let call = self.checks.fetch_add(1, Ordering::SeqCst) + 1;
        if call == self.fail_at {
            Err(Error::from_shared_source(
                ErrorKind::PreconditionFailed,
                self.stop.clone(),
            ))
        } else {
            Ok(())
        }
    }
    fn manifest_list_now(
        &self,
        snapshot: &SnapshotRef,
        metadata: &TableMetadataRef,
    ) -> iceberg::Result<Arc<ManifestList>> {
        self.lists.fetch_add(1, Ordering::SeqCst);
        // Match native MetadataReader's current() at the callback entrance.
        self.check_live()?;
        self.inner.manifest_list_now(snapshot, metadata)
    }
    fn manifest_now(&self, parent: &ManifestFile) -> iceberg::Result<Arc<Manifest>> {
        self.manifests.fetch_add(1, Ordering::SeqCst);
        self.check_live()?;
        self.inner.manifest_now(parent)
    }
}
#[test]
fn explicit_parallelism_inline_family_has_one_list_one_per_occurrence_and_all_first_error_prefixes()
{
    let fixtures = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    for v1 in [false, true] {
        let fixture = if v1 {
            fixtures.block_on(build_v1_fixture())
        } else {
            fixtures.block_on(build_fixture())
        };
        let inventory = freeze_fixture(fixture._temp.path());
        let source = Arc::new(CheckedCatalog::trusted_fixture(&inventory));
        let table_metadata = Arc::new(fixture.metadata);
        let snapshot = table_metadata.snapshot_by_id(SNAPSHOT_ID).unwrap().clone();
        let list = source
            .manifest_list_now(&snapshot, &table_metadata)
            .unwrap();
        let mut entries = 0;
        for parent in list.entries() {
            entries += source.manifest_now(parent).unwrap().entries().len();
        }
        let checks = 2 + 2 * list.entries().len() + entries;
        let undriven = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let data_only = inventory.data_only();
        let table = iceberg::table::Table::builder()
            .metadata(table_metadata)
            .identifier(TableIdent::from_strs(["probe", "prior_quote"]).unwrap())
            .file_io(data_only.file_io())
            .runtime(Runtime::new(&undriven))
            .readonly(true)
            .disable_cache()
            .build()
            .unwrap();
        let scan = TableScanBuilder::new_with_parallelism(&table, NonZeroUsize::new(1).unwrap())
            .snapshot_id(SNAPSHOT_ID)
            .select_all()
            .build()
            .unwrap();
        let success = Counted::new(source.clone(), usize::MAX);
        let actual = scan.plan_files_inline(&success).unwrap();
        assert!(!actual.is_empty());
        assert_eq!(success.lists.load(Ordering::SeqCst), 1);
        assert_eq!(
            success.manifests.load(Ordering::SeqCst),
            list.entries().len()
        );
        assert_eq!(success.checks.load(Ordering::SeqCst), checks);
        assert_eq!(undriven.metrics().num_alive_tasks(), 0);
        assert_eq!(data_only.reads(), 0);
        for fail_at in 1..=checks {
            let refused = Counted::new(source.clone(), fail_at);
            let original = Arc::as_ptr(&refused.stop);
            let error = scan.plan_files_inline(&refused).unwrap_err();
            assert_eq!(refused.checks.load(Ordering::SeqCst), fail_at);
            assert!(refused.lists.load(Ordering::SeqCst) <= 1);
            assert!(refused.manifests.load(Ordering::SeqCst) <= list.entries().len());
            use std::error::Error as _;
            assert!(std::ptr::eq(
                error.source().unwrap().downcast_ref::<Stop>().unwrap(),
                original
            ));
            assert_eq!(undriven.metrics().num_alive_tasks(), 0);
        }
    }
}

#[test]
fn requested_private_layouts_are_real_type_facts_without_constructing_an_index_or_cache() {
    let layouts = iceberg::scan::checked_inline_planning_layouts();
    assert_eq!(layouts.len(), 9);
    for (index, value) in layouts.iter().enumerate() {
        assert!(value.layout.size() > 0);
        assert!(value.layout.align().is_power_of_two());
        assert!(!layouts[..index].iter().any(|old| old.name == value.name));
    }
}
