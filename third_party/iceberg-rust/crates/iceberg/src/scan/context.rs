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

use std::collections::HashMap;
use std::sync::Arc;

use futures::channel::mpsc::Sender;
use futures::{SinkExt, TryFutureExt};

use crate::delete_file_index::DeleteFileIndex;
use crate::expr::{Bind, BoundPredicate, Predicate};
use crate::io::object_cache::ObjectCache;
use crate::scan::{
    BoundPredicates, ColumnStatsColumns, ExpressionEvaluatorCache, FileScanTask,
    FileScanTaskColumnStats, ManifestEvaluatorCache, PartitionFilterCache, ScanMetadataReader,
};
use crate::spec::{
    Manifest, ManifestContentType, ManifestEntryRef, ManifestFile, ManifestList, NameMapping,
    PartitionSpecRef, PrimitiveType, SchemaRef, SnapshotRef, SortOrderRef, StructType,
    TableMetadataRef,
};
use crate::{Error, ErrorKind, Result};

/// Wraps a [`ManifestFile`] alongside the objects that are needed
/// to process it in a thread-safe manner
pub(crate) struct ManifestFileContext {
    manifest_file: ManifestFile,

    sender: Option<Sender<ManifestEntryContext>>,

    field_ids: Arc<Vec<i32>>,
    bound_predicates: Option<Arc<BoundPredicates>>,
    object_cache: Arc<ObjectCache>,
    metadata_reader: Option<Arc<dyn ScanMetadataReader>>,
    snapshot_schema: SchemaRef,
    expression_evaluator_cache: Arc<ExpressionEvaluatorCache>,
    delete_file_index: Option<DeleteFileIndex>,
    name_mapping: Option<Arc<NameMapping>>,
    case_sensitive: bool,
    partition_spec: Option<PartitionSpecRef>,
    unified_partition_type: Option<Arc<StructType>>,
    sort_orders: Arc<HashMap<i64, SortOrderRef>>,
    column_stats_columns: Option<ColumnStatsColumns>,
}

/// Wraps a [`ManifestEntryRef`] alongside the objects that are needed
/// to process it in a thread-safe manner
pub(crate) struct ManifestEntryContext {
    pub manifest_entry: ManifestEntryRef,

    pub expression_evaluator_cache: Arc<ExpressionEvaluatorCache>,
    pub field_ids: Arc<Vec<i32>>,
    pub bound_predicates: Option<Arc<BoundPredicates>>,
    pub partition_spec_id: i32,
    pub snapshot_schema: SchemaRef,
    pub delete_file_index: Option<DeleteFileIndex>,
    pub name_mapping: Option<Arc<NameMapping>>,
    pub case_sensitive: bool,
    pub partition_spec: Option<PartitionSpecRef>,
    pub unified_partition_type: Option<Arc<StructType>>,
    pub sort_order_id: Option<i32>,
    pub sort_order: Option<SortOrderRef>,
    pub column_stats_columns: Option<ColumnStatsColumns>,
}

/// Returns whether any `int` or `float` field of `written` is widened in `current`, to
/// `long`/`double` or to `unknown` once its source column is dropped, i.e. partition
/// values written with `written` need normalizing before they compare against predicates
/// bound to the current schema or against delete-file partitions.
fn partition_types_differ(current: &StructType, written: &StructType) -> bool {
    current.fields().iter().zip(written.fields()).any(|(c, w)| {
        matches!(
            (
                w.field_type.as_primitive_type(),
                c.field_type.as_primitive_type()
            ),
            (
                Some(PrimitiveType::Int),
                Some(PrimitiveType::Long | PrimitiveType::Unknown)
            ) | (
                Some(PrimitiveType::Float),
                Some(PrimitiveType::Double | PrimitiveType::Unknown)
            )
        )
    })
}

impl ManifestFileContext {
    pub(super) fn manifest_file(&self) -> &ManifestFile {
        &self.manifest_file
    }

    /// Returns the current and written partition types when this manifest's entries need
    /// their partition values widened, as [`Self::entry_context`] applies them.
    pub(super) fn promotion_target(
        &self,
        manifest: &Manifest,
    ) -> Result<Option<(StructType, StructType)>> {
        // A manifest written under an older schema stores partition values in that
        // schema's (narrower) types. When the current partition type widens the one the
        // manifest was written with (e.g. an int source column promoted to long), widen
        // each entry's partition tuple here so the pruning evaluator and the delete-file
        // index compare like-typed values. The gate compares the partition types
        // themselves, not schema ids, since v1 may omit them (defaulting to 0). Column
        // bounds are widened lazily where the metrics evaluator compares them.
        match self.partition_spec.as_ref() {
            Some(spec) => {
                let current = spec.partition_type(&self.snapshot_schema)?;
                let written = spec.partition_type(manifest.metadata().schema())?;
                Ok(partition_types_differ(&current, &written).then_some((current, written)))
            }
            None => Ok(None),
        }
    }

    /// Returns the context of one entry of this manifest, or `None` for a deleted entry.
    pub(super) fn entry_context(
        &self,
        entry: &ManifestEntryRef,
        promotion_target: Option<&(StructType, StructType)>,
    ) -> Result<Option<ManifestEntryContext>> {
        if !entry.is_alive() {
            return Ok(None);
        }

        let manifest_entry = match promotion_target {
            Some((current, written)) => {
                let mut entry = entry.as_ref().clone();
                entry.data_file.partition = entry.data_file.promoted_partition(current, written)?;
                Arc::new(entry)
            }
            None => entry.clone(),
        };

        // Carry the raw id through unresolved, resolving only sorted orders.
        // This preserves the physically-sorted/definition-dropped distinction.
        let sort_order_id = manifest_entry.data_file().sort_order_id();
        let sort_order = sort_order_id
            .and_then(|id| self.sort_orders.get(&(id as i64)))
            .filter(|order| !order.is_unsorted())
            .cloned();
        Ok(Some(ManifestEntryContext {
            manifest_entry,
            expression_evaluator_cache: self.expression_evaluator_cache.clone(),
            field_ids: self.field_ids.clone(),
            partition_spec_id: self.manifest_file.partition_spec_id,
            bound_predicates: self.bound_predicates.clone(),
            snapshot_schema: self.snapshot_schema.clone(),
            delete_file_index: self.delete_file_index.clone(),
            name_mapping: self.name_mapping.clone(),
            case_sensitive: self.case_sensitive,
            partition_spec: self.partition_spec.clone(),
            unified_partition_type: self.unified_partition_type.clone(),
            sort_order_id,
            sort_order,
            column_stats_columns: self.column_stats_columns.clone(),
        }))
    }

    /// Fetches the manifest and streams its live entries to the context's channel.
    pub(crate) async fn fetch_manifest_and_stream_manifest_entries(self) -> Result<()> {
        let mut this = self;
        let mut sender = this.sender.take().ok_or_else(|| {
            Error::new(
                ErrorKind::PreconditionFailed,
                "inline manifest context has no channel sender",
            )
        })?;
        let manifest = match &this.metadata_reader {
            Some(reader) => reader.manifest(&this.manifest_file).await?,
            None => this.object_cache.get_manifest(&this.manifest_file).await?,
        };
        let promotion_target = this.promotion_target(&manifest)?;
        for entry in manifest.entries() {
            let Some(context) = this.entry_context(entry, promotion_target.as_ref())? else {
                continue;
            };
            sender
                .send(context)
                .map_err(|_| Error::new(ErrorKind::Unexpected, "mpsc channel SendError"))
                .await?;
        }
        Ok(())
    }
}

impl ManifestEntryContext {
    /// consume this `ManifestEntryContext`, returning a `FileScanTask`
    /// created from it
    pub(crate) async fn into_file_scan_task(self) -> Result<FileScanTask> {
        let deletes = self
            .delete_file_index
            .as_ref()
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::PreconditionFailed,
                    "data entry has no delete index",
                )
            })?
            .get_deletes_for_data_file(
                self.manifest_entry.data_file(),
                self.manifest_entry.sequence_number(),
            )
            .await?;
        self.build_file_scan_task(deletes)
    }

    pub(crate) fn into_file_scan_task_now(self) -> Result<FileScanTask> {
        let deletes = self
            .delete_file_index
            .as_ref()
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::PreconditionFailed,
                    "data entry has no delete index",
                )
            })?
            .get_deletes_for_data_file_now(
                self.manifest_entry.data_file(),
                self.manifest_entry.sequence_number(),
            )?;
        self.build_file_scan_task(deletes)
    }

    fn build_file_scan_task(
        self,
        deletes: Vec<crate::scan::FileScanTaskDeleteFile>,
    ) -> Result<FileScanTask> {
        FileScanTask::builder()
            .with_file_size_in_bytes(self.manifest_entry.file_size_in_bytes())
            .with_start(0)
            .with_length(self.manifest_entry.file_size_in_bytes())
            .with_record_count(Some(self.manifest_entry.record_count()))
            .with_first_row_id(self.manifest_entry.data_file().first_row_id())
            .with_data_sequence_number(self.manifest_entry.sequence_number())
            .with_data_file_path(self.manifest_entry.file_path().to_string())
            .with_data_file_format(self.manifest_entry.file_format())
            .with_schema(self.snapshot_schema)
            .with_project_field_ids(self.field_ids.to_vec())
            .with_predicate(
                self.bound_predicates
                    .map(|x| x.as_ref().snapshot_bound_predicate.clone()),
            )
            .with_deletes(deletes)
            .with_partition(Some(self.manifest_entry.data_file.partition.clone()))
            .with_partition_spec(self.partition_spec.clone())
            .with_name_mapping(self.name_mapping)
            .with_unified_partition_type(self.unified_partition_type.clone())
            .with_case_sensitive(self.case_sensitive)
            .with_key_metadata(self.manifest_entry.data_file.key_metadata().map(Box::from))
            .with_sort_order_id(self.sort_order_id)
            .with_sort_order(self.sort_order)
            .with_column_stats(self.column_stats_columns.as_deref().map(|columns| {
                FileScanTaskColumnStats::from_data_file(self.manifest_entry.data_file(), columns)
            }))
            .build()
    }

    /// Consume this `ManifestEntryContext`, returning a COW rewrite file candidate.
    ///
    /// The scan task keeps everything planned for a normal read (projection,
    /// delete files, partition metadata, ...) except the row predicate: the
    /// candidate was already selected by that predicate during planning, and
    /// the rewrite must read the whole file.
    pub(crate) async fn into_cow_rewrite_file(self) -> Result<crate::cow_rewrite::CowRewriteFile> {
        let old_data_file = self.manifest_entry.data_file().clone();
        let mut scan_task = self.into_file_scan_task().await?;
        scan_task.clear_predicate();

        Ok(crate::cow_rewrite::CowRewriteFile {
            old_data_file,
            scan_task,
        })
    }
}

/// PlanContext wraps a [`SnapshotRef`] alongside all the other
/// objects that are required to perform a scan file plan.
#[derive(Debug)]
pub(crate) struct PlanContext {
    pub snapshot: SnapshotRef,

    pub table_metadata: TableMetadataRef,
    /// The schema the scan projects. For a scan of the current state, this is
    /// the table's current schema, not the snapshot's; for time travel, it is
    /// the schema the snapshot was written with.
    pub snapshot_schema: SchemaRef,
    pub case_sensitive: bool,
    pub predicate: Option<Arc<Predicate>>,
    pub snapshot_bound_predicate: Option<Arc<BoundPredicate>>,
    pub object_cache: Arc<ObjectCache>,
    pub metadata_reader: Option<Arc<dyn ScanMetadataReader>>,
    pub field_ids: Arc<Vec<i32>>,
    pub name_mapping: Option<Arc<NameMapping>>,

    pub partition_filter_cache: Arc<PartitionFilterCache>,
    pub manifest_evaluator_cache: Arc<ManifestEvaluatorCache>,
    pub expression_evaluator_cache: Arc<ExpressionEvaluatorCache>,

    pub unified_partition_type: Option<Arc<StructType>>,

    /// The table's sort orders keyed by id, precomputed once so each
    /// [`ManifestFileContext`] carries only this narrow map rather than the full table
    /// metadata. Mirrors how `unified_partition_type` carries a precomputed value.
    pub sort_orders: Arc<HashMap<i64, SortOrderRef>>,

    /// Field ids whose column statistics each [`FileScanTask`] retains, or `None` to retain none.
    pub column_stats_columns: Option<ColumnStatsColumns>,
}

pub(super) enum ManifestSelection {
    Skip,
    Keep(Option<Arc<BoundPredicate>>),
}

impl PlanContext {
    pub(crate) async fn get_manifest_list(&self) -> Result<Arc<ManifestList>> {
        match &self.metadata_reader {
            Some(reader) => {
                reader
                    .manifest_list(&self.snapshot, &self.table_metadata)
                    .await
            }
            None => {
                self.object_cache
                    .as_ref()
                    .get_manifest_list(&self.snapshot, &self.table_metadata)
                    .await
            }
        }
    }

    /// Returns the partition filter for a manifest. See [`PartitionFilterCache::get`] for the
    /// always-true fallback when the manifest's spec cannot be resolved against the scan schema.
    fn get_partition_filter(&self, manifest_file: &ManifestFile) -> Result<Arc<BoundPredicate>> {
        let partition_spec_id = manifest_file.partition_spec_id;

        let partition_filter = self.partition_filter_cache.get(
            partition_spec_id,
            &self.table_metadata,
            &self.snapshot_schema,
            self.case_sensitive,
            self.predicate
                .as_ref()
                .ok_or_else(|| {
                    Error::new(
                        ErrorKind::Unexpected,
                        "Expected a predicate but none present",
                    )
                })?
                .as_ref()
                .bind(self.snapshot_schema.clone(), self.case_sensitive)?,
        )?;

        Ok(partition_filter)
    }

    pub(crate) fn build_manifest_file_contexts(
        &self,
        manifest_list: Arc<ManifestList>,
        tx_data: Sender<ManifestEntryContext>,
        delete_file_idx: DeleteFileIndex,
        delete_file_tx: Sender<ManifestEntryContext>,
    ) -> Result<Box<impl Iterator<Item = Result<ManifestFileContext>> + 'static>> {
        let mut manifest_files = manifest_list.entries().iter().collect::<Vec<_>>();
        // Sort manifest files to process delete manifests first.
        // This avoids a deadlock where the producer blocks on sending data manifest entries
        // (because the data channel is full) while the delete manifest consumer is waiting
        // for delete manifest entries (which haven't been produced yet).
        // By processing delete manifests first, we ensure the delete consumer can finish,
        // which then allows the data consumer to start draining the data channel.
        manifest_files.sort_by_key(|m| match m.content {
            ManifestContentType::Deletes => 0,
            ManifestContentType::Data => 1,
        });

        // TODO: Ideally we could ditch this intermediate Vec as we return an iterator.
        let mut filtered_mfcs = vec![];
        for manifest_file in manifest_files {
            let tx = if manifest_file.content == ManifestContentType::Deletes {
                delete_file_tx.clone()
            } else {
                tx_data.clone()
            };

            let ManifestSelection::Keep(partition_bound_predicate) =
                self.select_manifest(manifest_file)?
            else {
                continue;
            };

            let mfc = self.create_manifest_file_context(
                manifest_file,
                partition_bound_predicate,
                Some(tx),
                Some(delete_file_idx.clone()),
            );

            filtered_mfcs.push(Ok(mfc));
        }

        Ok(Box::new(filtered_mfcs.into_iter()))
    }

    pub(super) fn select_manifest(
        &self,
        manifest_file: &ManifestFile,
    ) -> Result<ManifestSelection> {
        let has_live_files = manifest_file.has_added_files() || manifest_file.has_existing_files();
        if manifest_file.content == ManifestContentType::Deletes && !has_live_files {
            return Ok(ManifestSelection::Skip);
        }
        let predicate = if self.predicate.is_some() {
            let predicate = self.get_partition_filter(manifest_file)?;
            if !self
                .manifest_evaluator_cache
                .get(manifest_file.partition_spec_id, predicate.clone())
                .eval(manifest_file)?
            {
                return Ok(ManifestSelection::Skip);
            }
            Some(predicate)
        } else {
            None
        };
        if !has_live_files {
            return Ok(ManifestSelection::Skip);
        }
        Ok(ManifestSelection::Keep(predicate))
    }

    pub(super) fn create_manifest_file_context(
        &self,
        manifest_file: &ManifestFile,
        partition_filter: Option<Arc<BoundPredicate>>,
        sender: Option<Sender<ManifestEntryContext>>,
        delete_file_index: Option<DeleteFileIndex>,
    ) -> ManifestFileContext {
        let bound_predicates =
            if let (Some(ref partition_bound_predicate), Some(snapshot_bound_predicate)) =
                (partition_filter, &self.snapshot_bound_predicate)
            {
                Some(Arc::new(BoundPredicates {
                    partition_bound_predicate: partition_bound_predicate.as_ref().clone(),
                    snapshot_bound_predicate: snapshot_bound_predicate.as_ref().clone(),
                }))
            } else {
                None
            };

        ManifestFileContext {
            manifest_file: manifest_file.clone(),
            bound_predicates,
            sender,
            object_cache: self.object_cache.clone(),
            metadata_reader: self.metadata_reader.clone(),
            snapshot_schema: self.snapshot_schema.clone(),
            field_ids: self.field_ids.clone(),
            expression_evaluator_cache: self.expression_evaluator_cache.clone(),
            delete_file_index,
            name_mapping: self.name_mapping.clone(),
            case_sensitive: self.case_sensitive,
            partition_spec: self
                .table_metadata
                .partition_spec_by_id(manifest_file.partition_spec_id)
                .cloned(),
            unified_partition_type: self.unified_partition_type.clone(),
            sort_orders: self.sort_orders.clone(),
            column_stats_columns: self.column_stats_columns.clone(),
        }
    }
}
