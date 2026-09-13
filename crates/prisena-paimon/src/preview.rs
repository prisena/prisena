//! Logical rows for one exact retained table/partition/bucket coordinate.
//! Keep complete native splits so merge, deletes, DVs and schema mapping stay
//! with Paimon's reader. A Manifest's ADD/DELETE entries are never row filters.

use datafusion::arrow::datatypes::SchemaRef;
use futures_util::{StreamExt, stream};
use paimon::DataSplit;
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
    /// Prepare a logical Preview without performing synchronous source checks.
    /// The caller must validate the snapshot and live sources before preparing
    /// and after consuming this stream, under its live-read execution guard.
    /// Later splits are opened only when reached, so their reader-specific
    /// failures are deferred; a successful window does not certify a full scan.
    pub async fn prepare_preview_read(
        &self,
        scope: &PaimonPreviewScope,
    ) -> Result<PaimonPreviewRead, String> {
        let coordinate = self.current_revision.preview_coordinate(scope)?;
        let table = self.queryable()?;
        prepare_preview_read(table, coordinate).await
    }

    /// The same logical population and ordered reader over a fresh, caller-
    /// supplied remote Live Read Operator. Core validates and budgets its
    /// complete frozen object closure before and after consuming the window.
    pub async fn prepare_remote_preview_read(
        &self,
        scope: &PaimonPreviewScope,
        operator: opendal::Operator,
    ) -> Result<PaimonPreviewRead, String> {
        if !self.is_remote() {
            return Err("This Paimon Session is not remote".to_owned());
        }
        self.prepare_operator_preview_read(scope, operator).await
    }

    /// Prepare the same logical Preview for any Operator-backed Session. The
    /// caller validates and budgets the matching external source authority.
    pub async fn prepare_operator_preview_read(
        &self,
        scope: &PaimonPreviewScope,
        operator: opendal::Operator,
    ) -> Result<PaimonPreviewRead, String> {
        let coordinate = self.current_revision.preview_coordinate(scope)?;
        let table = self.queryable_with_operator(operator).await?;
        prepare_preview_read(&table, coordinate).await
    }
}

async fn prepare_preview_read(
    table: &paimon::Table,
    coordinate: Option<PreviewCoordinate>,
) -> Result<PaimonPreviewRead, String> {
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
    let splits = order_preview_splits(splits)?;
    let read = builder.new_read().map_err(|error| error.to_string())?;
    let schema = paimon::arrow::build_target_arrow_schema(read.read_type())
        .map_err(|error| error.to_string())?;
    let names: Vec<String> = names.into_iter().map(str::to_owned).collect();
    let table = table.clone();
    let stream = read_splits_in_order(splits, move |split| {
        let mut builder = table.new_read_builder();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        builder.with_projection(&names)?;
        builder.new_read()?.to_arrow(std::slice::from_ref(&split))
    });
    Ok(PaimonPreviewRead {
        schema,
        total_columns,
        stream,
    })
}

fn order_preview_splits(splits: Vec<DataSplit>) -> Result<Vec<DataSplit>, String> {
    // The first file alone is not a total key. The complete native encoding
    // also distinguishes subsequent files, deletion files, and row ranges;
    // equal encodings describe interchangeable reads, not planner positions.
    let mut keyed = splits
        .into_iter()
        .map(|split| {
            let key = (
                split.partition().to_serialized_bytes(),
                split.bucket(),
                split.total_buckets(),
                split
                    .data_files()
                    .first()
                    .map(|file| file.file_name.clone()),
                split.serialize_split_v1().map_err(|error| {
                    format!("Cannot establish Paimon Preview split order: {error}")
                })?,
            );
            Ok((key, split))
        })
        .collect::<Result<Vec<_>, String>>()?;
    keyed.sort_unstable_by(|left, right| left.0.cmp(&right.0));
    Ok(keyed.into_iter().map(|(_, split)| split).collect())
}

fn read_splits_in_order(
    splits: Vec<DataSplit>,
    start_read: impl FnMut(DataSplit) -> paimon::Result<ArrowRecordBatchStream> + Send + 'static,
) -> ArrowRecordBatchStream {
    // One call with mixed raw/KV splits lets the pinned reader select whichever
    // stream is ready first. Start only the next complete split after exhausting
    // the current one, so page offsets cannot follow I/O completion order and
    // stopping a bounded Preview never starts subsequent split readers.
    // The pinned raw reader itself exhausts each file in its native list order;
    // keep every split intact, including merge inputs and positional DVs.
    stream::try_unfold(
        (
            splits.into_iter(),
            None::<ArrowRecordBatchStream>,
            start_read,
        ),
        |(mut splits, mut current, mut start_read)| async move {
            loop {
                if let Some(active) = &mut current
                    && let Some(batch) = active.next().await
                {
                    return Ok(Some((batch?, (splits, current, start_read))));
                }
                drop(current.take());
                let Some(split) = splits.next() else {
                    return Ok(None);
                };
                current = Some(start_read(split)?);
            }
        },
    )
    .boxed()
}

#[cfg(test)]
#[path = "preview_tests.rs"]
mod tests;
