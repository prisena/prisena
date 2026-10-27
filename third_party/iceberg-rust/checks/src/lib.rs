use std::sync::Arc;

use datafusion::catalog::TableProvider;
use iceberg::table::Table;
use iceberg_datafusion::IcebergStaticTableProvider;

/// Compile-time proof that the official successor exposes a snapshot-pinned
/// provider in the application's DataFusion 55.1.0 trait family.
pub async fn exact_snapshot_provider(
    table: Table,
    snapshot_id: i64,
) -> datafusion::error::Result<Arc<dyn TableProvider>> {
    let provider =
        IcebergStaticTableProvider::try_new_from_table_snapshot(table, snapshot_id).await?;
    Ok(Arc::new(provider))
}

pub mod frozen_storage;

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_df55_provider<T: TableProvider>() {}

    #[test]
    fn exact_revision_implements_the_workspace_provider_trait() {
        assert_df55_provider::<IcebergStaticTableProvider>();
    }
}

#[cfg(test)]
mod checked_metadata_reader;
#[cfg(test)]
mod exact_snapshot_query;

#[cfg(test)]
mod checked_record_values;

#[cfg(test)]
mod ocf_bridge;

#[cfg(test)]
mod classified_file_reads;

#[cfg(test)]
mod scan_stream_hook;

#[cfg(test)]
mod inline_planning;

#[cfg(test)]
mod inline_planning_source_quote;

#[cfg(test)]
mod disabled_cache;
