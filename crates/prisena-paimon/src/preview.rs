//! Logical rows for one exact retained table/partition/bucket coordinate.
//! Keep complete native splits so merge, deletes, DVs and schema mapping stay
//! with Paimon's reader. A Manifest's ADD/DELETE entries are never row filters.

use datafusion::arrow::datatypes::SchemaRef;
use paimon::table::ArrowRecordBatchStream;
use serde::Deserialize;

use crate::PaimonSession;

#[derive(Clone, Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PaimonPreviewScope {
    Table,
    Partition { partition_reference: String },
    Bucket { bucket_reference: String },
}

pub(crate) struct PreviewCoordinate {
    pub partition: Vec<u8>,
    pub bucket: Option<(i32, i32)>,
}

pub struct PaimonPreviewRead {
    pub schema: SchemaRef,
    pub total_columns: usize,
    pub stream: ArrowRecordBatchStream,
}

impl PaimonSession {
    pub async fn preview_read(
        &self,
        scope: &PaimonPreviewScope,
    ) -> Result<PaimonPreviewRead, String> {
        let coordinate = self.current_revision.preview_coordinate(scope)?;
        self.ensure_snapshot_present()?;
        self.ensure_live_sources_unchanged()?;
        let table = self.queryable()?;
        let mut builder = table.new_read_builder();
        let total_columns = table.schema().fields().len();
        let names: Vec<&str> = table
            .schema()
            .fields()
            .iter()
            .take(64)
            .map(|field| field.name())
            .collect();
        builder
            .with_projection(&names)
            .map_err(|error| error.to_string())?;
        let mut splits = builder
            .new_scan()
            .plan()
            .await
            .map_err(|error| error.to_string())?
            .into_splits();
        if let Some(coordinate) = coordinate {
            splits.retain(|split| {
                split.partition().to_serialized_bytes() == coordinate.partition
                    && coordinate.bucket.is_none_or(|(bucket, total)| {
                        split.bucket() == bucket && split.total_buckets() == total
                    })
            });
        }
        // Stable page order within the same immutable Revision. Never reorder
        // or subset the files inside one merge split.
        splits.sort_by_cached_key(|split| {
            (
                split.partition().to_serialized_bytes(),
                split.bucket(),
                split.total_buckets(),
                split
                    .data_files()
                    .first()
                    .map(|file| file.file_name.clone()),
            )
        });
        let read = builder.new_read().map_err(|error| error.to_string())?;
        let schema = paimon::arrow::build_target_arrow_schema(read.read_type())
            .map_err(|error| error.to_string())?;
        let stream = read.to_arrow(&splits).map_err(|error| error.to_string())?;
        Ok(PaimonPreviewRead {
            schema,
            total_columns,
            stream,
        })
    }
}
