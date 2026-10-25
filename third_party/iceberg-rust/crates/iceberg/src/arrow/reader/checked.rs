// Licensed to the Apache Software Foundation (ASF) under one
// or more contributor license agreements.  See the NOTICE file
// distributed with this work for additional information
// regarding copyright ownership.  The ASF licenses this file
// to you under the Apache License, Version 2.0 (the
// "License"); you may not use this file except in compliance
// with the License.  You may obtain a copy of the License at
//
//   http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing,
// software distributed under the License is distributed on an
// "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
// KIND, either express or implied.  See the License for the
// specific language governing permissions and limitations
// under the License.

//! Checked physical injection before any stock Parquet materializer/decoder.
use std::any::Any;
use std::fmt::Debug;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use arrow_array::{BooleanArray, RecordBatch};
use arrow_schema::SchemaRef;
use arrow_select::filter::filter_record_batch;
use futures::stream::BoxStream;
use futures::{Stream, TryStreamExt};
use parquet::arrow::PARQUET_FIELD_ID_META_KEY;
use parquet::schema::types::SchemaDescriptor;

use super::{
    ArrowReader, add_fallback_field_ids_to_arrow_schema, apply_name_mapping_to_arrow_schema,
};
use crate::arrow::ScanMetrics;
use crate::arrow::caching_delete_file_loader::CachingDeleteFileLoader;
use crate::arrow::record_batch_transformer::RecordBatchTransformerBuilder;
use crate::metadata_columns::is_metadata_field;
use crate::scan::{ArrowRecordBatchStream, FileScanTask};
use crate::spec::{DataContentType, DataFileFormat};
use crate::{Error, Result};

/// An explicit checked-route refusal; no unknown case selects a stock fallback.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CheckedReadRefusal {
    /// The checked subset does not cover this split or virtual-column request.
    TaskProfile,
    /// The checked subset does not cover this physical shape/schema.
    SchemaProfile,
    /// A delete is malformed or outside the checked Parquet subset.
    DeleteProfile,
    /// Physical row ordinals cannot be represented safely.
    RowPosition,
    /// An existing shared delete-state lock is unavailable.
    DeleteState,
}
/// One already-admitted raw physical batch and its original file row ordinal.
/// The injected reader must attach covering owners to every raw Arrow alias;
/// this value does not create or recover a lost P/W/decoder/source reservation.
pub struct CheckedPhysicalBatch {
    /// Unfiltered physical columns in the declared file schema.
    pub batch: RecordBatch,
    /// Ordinal before any predicate or positional/equality delete filtering.
    pub first_physical_row: u64,
}
/// An admitted all-column file stream and schema, without a raw metadata handle.
/// Callers prepay original owners, returned schema/stream and every alias/error.
pub struct CheckedParquetFile {
    /// Schema descriptor from the admitted preparation, not a raw materializer.
    pub parquet_schema: Arc<SchemaDescriptor>,
    /// Exact schema of the returned physical batches.
    pub arrow_schema: SchemaRef,
    /// Checked batch stream whose values already retain original owners.
    pub batches: BoxStream<'static, Result<CheckedPhysicalBatch>>,
    /// Original paid schema/descriptor owner. The closed stream drops every
    /// internal file Schema/Field alias before this owner; it is not emitted.
    pub schema_owner: Arc<dyn Any + Send + Sync>,
}
impl CheckedParquetFile {
    /// Actual Box request for this concrete iterator stream, plus the closed
    /// schema stream's Box. Callers acquire the original P before either one.
    /// Decoder, parser, predicate, transformation and alias storage are extra.
    pub fn iterator_control_bytes<I>() -> usize {
        std::mem::size_of::<futures::stream::Iter<I>>() + std::mem::size_of::<SchemaOwnedStream>()
    }
    /// Consume already-paid immutable schema/owner and a synchronous checked
    /// iterator; no new executor/runtime or physical plan is created.
    pub fn from_iterator<I>(
        parquet_schema: Arc<SchemaDescriptor>,
        arrow_schema: SchemaRef,
        schema_owner: Arc<dyn Any + Send + Sync>,
        batches: I,
    ) -> Self
    where
        I: Iterator<Item = Result<CheckedPhysicalBatch>> + Send + 'static,
    {
        Self {
            parquet_schema,
            arrow_schema,
            schema_owner,
            batches: Box::pin(futures::stream::iter(batches)),
        }
    }
}

/// One actual execution's checked data/delete reader, with no FileIO fallback.
///
/// Implementations bind the original held member/role/extent, same P and actual
/// callback W, prior decoder/official-processing/error payments, current Job,
/// source activity and all output aliases. Unknown profiles must return their
/// original typed refusal. Purpose, this trait and a stock Arrow batch grant
/// no native physical authority. Both data and delete openings are routed here
/// before stock metadata/materializer construction when explicitly selected.
pub trait CheckedParquetReader: Debug + Send + Sync {
    /// Open one exact data or delete declaration with its real scan metrics.
    fn open(
        &self,
        path: &str,
        extent: u64,
        role: DataContentType,
        key_metadata: Option<&[u8]>,
        metrics: &ScanMetrics,
    ) -> Result<CheckedParquetFile>;
    /// Same-root projected output schema, with its original P owner retained
    /// through all relevant aliases. File/transform schema is never published.
    fn expected_schema(&self) -> &SchemaRef;
    /// Preserve an original already-paid typed refusal without late formatting.
    fn refusal(&self, reason: CheckedReadRefusal) -> Error;
}

pub(super) async fn process(
    task: FileScanTask,
    reader: Arc<dyn CheckedParquetReader>,
    deletes: CachingDeleteFileLoader,
    metrics: ScanMetrics,
) -> Result<ArrowRecordBatchStream> {
    if task.data_file_format() != DataFileFormat::Parquet
        || task.key_metadata().is_some()
        || (task.start() != 0 || (task.length() != 0 && task.length() != task.file_size_in_bytes()))
        || task
            .project_field_ids()
            .iter()
            .any(|id| is_metadata_field(*id))
    {
        return Err(reader.refusal(CheckedReadRefusal::TaskProfile));
    }
    for delete in task.deletes() {
        if !matches!(
            delete.file_type(),
            DataContentType::PositionDeletes | DataContentType::EqualityDeletes
        ) || delete.file_format() != DataFileFormat::Parquet
            || delete.key_metadata().is_some()
            || (delete.file_type() == DataContentType::EqualityDeletes
                && delete.equality_ids().is_none_or(|ids| ids.is_empty()))
        {
            return Err(reader.refusal(CheckedReadRefusal::DeleteProfile));
        }
    }
    let file = reader.open(
        task.data_file_path(),
        task.file_size_in_bytes(),
        DataContentType::Data,
        task.key_metadata(),
        &metrics,
    )?;
    // This first checked profile applies the existing flat Arrow predicate
    // visitor. Nested predicate/projection mapping needs its own qualification.
    if file
        .arrow_schema
        .fields()
        .iter()
        .any(|field| field.data_type().is_nested())
        || file.arrow_schema.fields().len() != file.parquet_schema.num_columns()
    {
        return Err(reader.refusal(CheckedReadRefusal::SchemaProfile));
    }
    let missing_ids = file
        .arrow_schema
        .fields()
        .iter()
        .next()
        .is_some_and(|field| !field.metadata().contains_key(PARQUET_FIELD_ID_META_KEY));
    let position_fallback = missing_ids && task.name_mapping().is_none();
    let schema = if missing_ids {
        match task.name_mapping() {
            Some(mapping) => {
                apply_name_mapping_to_arrow_schema(file.arrow_schema.clone(), mapping)?
            }
            None => add_fallback_field_ids_to_arrow_schema(&file.arrow_schema),
        }
    } else {
        file.arrow_schema.clone()
    };
    // Reuse official field-ID/projection/type-promotion validation. The checked
    // decoder has already selected all physical columns; no second decoder runs.
    ArrowReader::get_arrow_projection_mask(
        task.project_field_ids(),
        task.schema(),
        &file.parquet_schema,
        &schema,
        position_fallback,
    )?;
    let delete_filter = deletes
        .load_deletes_inline(task.deletes(), task.schema_ref())
        .await?;
    let equality = delete_filter.build_equality_delete_predicate(&task).await?;
    let predicate = match (task.predicate(), equality) {
        (None, None) => None,
        (Some(value), None) => Some(value.clone()),
        (None, Some(value)) => Some(value),
        (Some(value), Some(delete)) => Some(value.clone().and(delete)),
    };
    let mut predicates = if let Some(predicate) = predicate {
        let (ids, map) = ArrowReader::build_field_id_set_and_map(
            &file.parquet_schema,
            &schema,
            &predicate,
            position_fallback,
        )?;
        ArrowReader::get_row_filter(&predicate, &file.parquet_schema, &ids, &map)?.into_predicates()
    } else {
        Vec::new()
    };
    let positions = delete_filter.get_delete_vector(&task);
    let mut transform =
        RecordBatchTransformerBuilder::new(task.schema_ref(), task.project_field_ids());
    if let (Some(spec), Some(partition)) = (task.partition_spec(), task.partition()) {
        transform = transform.with_partition(spec.clone(), partition.clone())?;
    }
    let mut transform = transform.build();
    let source_schema = file.arrow_schema;
    let stream = file.batches.and_then(move |physical| {
        let result = (|| {
            if physical.batch.schema() != source_schema {
                return Err(reader.refusal(CheckedReadRefusal::SchemaProfile));
            }
            let mut batch = physical.batch.with_schema(schema.clone())?;
            if let Some(positions) = &positions {
                let end = physical
                    .first_physical_row
                    .checked_add(batch.num_rows() as u64)
                    .ok_or_else(|| reader.refusal(CheckedReadRefusal::RowPosition))?;
                let positions = positions
                    .lock()
                    .map_err(|_| reader.refusal(CheckedReadRefusal::DeleteState))?;
                let selected = BooleanArray::from_iter_values(
                    (physical.first_physical_row..end)
                        .map(|position| !positions.contains(position)),
                );
                batch = filter_record_batch(&batch, &selected)?;
            }
            // Positions are applied before row filtering: a filtered row rank
            // must never be mistaken for its original physical file ordinal.
            for predicate in &mut predicates {
                let columns = (0..schema.fields().len())
                    .filter(|index| predicate.projection().leaf_included(*index))
                    .collect::<Vec<_>>();
                let selected = predicate.evaluate(batch.project(&columns)?)?;
                batch = filter_record_batch(&batch, &selected)?;
            }
            let batch = transform.process_record_batch(batch)?;
            let expected = reader.expected_schema();
            if !expected.contains(batch.schema_ref()) {
                return Err(reader.refusal(CheckedReadRefusal::SchemaProfile));
            }
            // This flat profile cannot carry nested file Field references in
            // ArrayData. Only the same-root paid expected schema leaves here.
            batch.with_schema(expected.clone()).map_err(Into::into)
        })();
        futures::future::ready(result)
    });
    Ok(retain_schema(Box::pin(stream), file.schema_owner))
}

// Drop order is intentional: the whole combinator/decoder closure (including
// every private file/transform SchemaRef and descriptor) dies before its permit.
struct SchemaOwnedStream {
    inner: ArrowRecordBatchStream,
    _owner: Arc<dyn Any + Send + Sync>,
}
impl Stream for SchemaOwnedStream {
    type Item = Result<RecordBatch>;
    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.get_mut().inner.as_mut().poll_next(cx)
    }
}
pub(crate) fn retain_schema(
    inner: ArrowRecordBatchStream,
    owner: Arc<dyn Any + Send + Sync>,
) -> ArrowRecordBatchStream {
    Box::pin(SchemaOwnedStream {
        inner,
        _owner: owner,
    })
}
