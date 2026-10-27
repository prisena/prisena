//! Real cached/uncached default-source compatibility after removing moka(0).
//! Trusted fixture bootstrap is outside native source/P/W admission.
use std::sync::Arc;

use futures::TryStreamExt;
use iceberg::table::Table;
use iceberg::{Runtime, TableIdent};

use super::exact_snapshot_query::{SNAPSHOT_ID, build_fixture, freeze_fixture};

#[test]
fn disabled_table_constructor_and_clone_need_no_entered_runtime_or_cache() {
    let fixtures = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let fixture = fixtures.block_on(build_fixture());
    let metadata = Arc::new(fixture.metadata);
    let inventory = freeze_fixture(fixture._temp.path());
    let undriven = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    assert!(tokio::runtime::Handle::try_current().is_err());
    for zero_capacity in [false, true] {
        let builder = Table::builder()
            .metadata(metadata.clone())
            .identifier(TableIdent::from_strs(["probe", "no_cache"]).unwrap())
            .file_io(inventory.file_io())
            .runtime(Runtime::new(&undriven))
            .readonly(true);
        let table = if zero_capacity {
            builder.cache_size_bytes(0)
        } else {
            builder.disable_cache()
        }
        .build()
        .unwrap();
        assert!(!table.metadata_cache_enabled());
        assert!(!table.clone().metadata_cache_enabled());
        assert_eq!(undriven.metrics().num_alive_tasks(), 0);
        assert_eq!(inventory.reads(), 0);
    }
}

#[tokio::test]
async fn default_enabled_cache_still_hits_and_disabled_reloads_actual_metadata() {
    let fixture = build_fixture().await;
    let metadata = Arc::new(fixture.metadata);
    let inventory = freeze_fixture(fixture._temp.path());
    for enabled in [false, true] {
        let builder = Table::builder()
            .metadata(metadata.clone())
            .identifier(TableIdent::from_strs(["probe", "cache_hits"]).unwrap())
            .file_io(inventory.file_io())
            .runtime(Runtime::try_current().unwrap())
            .readonly(true);
        let table = if enabled {
            builder
        } else {
            builder.disable_cache()
        }
        .build()
        .unwrap();
        assert_eq!(table.metadata_cache_enabled(), enabled);
        let scan = table
            .scan()
            .snapshot_id(SNAPSHOT_ID)
            .select_all()
            .build()
            .unwrap();
        let before = inventory.reads();
        let first = scan
            .plan_files()
            .await
            .unwrap()
            .try_collect::<Vec<_>>()
            .await
            .unwrap();
        let after = inventory.reads();
        assert!(after > before);
        let second = scan
            .plan_files()
            .await
            .unwrap()
            .try_collect::<Vec<_>>()
            .await
            .unwrap();
        assert_eq!(first.len(), second.len());
        assert!(!first.is_empty());
        if enabled {
            assert_eq!(
                inventory.reads(),
                after,
                "same cache hit does not repeat raw metadata IO"
            );
        } else {
            assert!(
                inventory.reads() > after,
                "disabled path reloads the actual selected metadata"
            );
        }
        assert_eq!(inventory.denied_reads(), 0);
    }
}
