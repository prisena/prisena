//! Runtime glue of the Parquet plugin.
//!
//! The adapter (`lib.rs`) owns its Session model, private request/result DTOs
//! and Functions. What lives here is the Parquet-specific glue kept beside
//! it: the Parquet target kind, the Job-bound capture control for the public
//! leaf reader, frozen Open-budget validation, generation progress and the
//! Preview window framed as a document `rows` window. Format-neutral glue is
//! the SDK's; the pages themselves are built in `document.rs`.

use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(feature = "generate")]
use prisena_format_plugin_contract::InspectionTargetKindV1;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterReadPolicy, CapturedCopyProvenance, JobExecutionContext,
};
#[cfg(feature = "generate")]
use prisena_generator::{GenerationError, GenerationObserver, WriterProgress};
use prisena_model::document::{
    Breadcrumb, DocumentRowsAnnotation, DocumentRowsAnnotationTarget, DocumentRowsUnavailable,
    MAX_ANNOTATION_TARGETS,
};
use prisena_parquet::{
    ParquetCaptureControl, ParquetDataPreview, ParquetOpenBudget, ParquetPreviewScope,
    RowRangeSource,
};
use prisena_plugin_sdk::document_support::{RowsWindow, encode_rows_frame};

use crate::document::row_group_descriptor;
use crate::source::{COPY_EVIDENCE_LIMITATION, copy_preview_note, copy_undetectable_changes};

const MIB: u64 = 1024 * 1024;

/// The Inspection target the Parquet plugin declares in its manifest
/// (`targetKind`), which its generated outputs open as.
#[cfg(feature = "generate")]
pub(crate) const PARQUET_FILE: InspectionTargetKindV1 =
    InspectionTargetKindV1::from_static("parquetFile");

pub(crate) struct WorkerCaptureControl {
    context: JobExecutionContext,
    started: Instant,
    deadline: Duration,
    maximum_source_bytes: u64,
    retained_headroom: u64,
    admitted: std::sync::atomic::AtomicU64,
    delivered: std::sync::atomic::AtomicU64,
    failure: Mutex<Option<AdapterFailure>>,
}

impl WorkerCaptureControl {
    pub(crate) fn new(
        context: JobExecutionContext,
        deadline: Duration,
        maximum_source_bytes: u64,
        retained_headroom: u64,
    ) -> Self {
        Self {
            context,
            started: Instant::now(),
            deadline,
            maximum_source_bytes,
            retained_headroom,
            admitted: std::sync::atomic::AtomicU64::new(0),
            delivered: std::sync::atomic::AtomicU64::new(0),
            failure: Mutex::new(None),
        }
    }

    fn check(&self) -> Result<(), AdapterFailure> {
        self.context.check_cancelled()?;
        if self.started.elapsed() >= self.deadline {
            Err(AdapterFailure::new("openDeadlineExceeded", "open"))
        } else {
            Ok(())
        }
    }

    fn retain_failure(&self, result: Result<(), AdapterFailure>) -> Result<(), String> {
        if let Err(failure) = &result
            && let Ok(mut retained) = self.failure.lock()
        {
            *retained = Some(failure.clone());
        }
        result.map_err(|failure| format!("{}:{}", failure.code, failure.subject))
    }

    pub(crate) fn failure_or(&self, code: &str, subject: &str) -> AdapterFailure {
        self.failure
            .lock()
            .ok()
            .and_then(|failure| failure.clone())
            .unwrap_or_else(|| AdapterFailure::new(code, subject))
    }
}

impl ParquetCaptureControl for WorkerCaptureControl {
    fn check_live(&self) -> Result<(), String> {
        self.retain_failure(self.check())
    }

    fn checkpoint(&self, completed_units: u64, total_units: Option<u64>) -> Result<(), String> {
        self.context
            .report_progress("capture", completed_units, total_units);
        self.retain_failure(self.check())
    }

    fn before_metadata_read(&self, bytes: u64) -> Result<(), String> {
        let result = self.check().and_then(|()| {
            self.context.authorize_read_attempt()?;
            self.admitted
                .fetch_update(
                    std::sync::atomic::Ordering::AcqRel,
                    std::sync::atomic::Ordering::Acquire,
                    |total| {
                        total
                            .checked_add(bytes)
                            .filter(|next| *next <= self.maximum_source_bytes)
                    },
                )
                .map(|_| ())
                .map_err(|_| AdapterFailure::new("openSourceByteLimit", "open"))
        });
        self.retain_failure(result)
    }

    fn after_metadata_read(&self, requested: u64, delivered: u64) -> Result<(), String> {
        let result = self.context.admit_read_completion().and_then(|()| {
            self.delivered
                .fetch_update(
                    std::sync::atomic::Ordering::AcqRel,
                    std::sync::atomic::Ordering::Acquire,
                    |total| total.checked_add(delivered),
                )
                .map(|_| ())
                .map_err(|_| AdapterFailure::new("openSourceByteLimit", "open"))?;
            if delivered < requested {
                self.admitted
                    .fetch_sub(requested - delivered, std::sync::atomic::Ordering::AcqRel);
            }
            Ok(())
        });
        self.retain_failure(result)
    }

    fn retained_byte_limit(&self) -> Option<u64> {
        Some(self.retained_headroom)
    }
}

#[cfg(feature = "generate")]
pub(crate) struct WorkerGenerationObserver<'a> {
    pub(crate) context: &'a JobExecutionContext,
    pub(crate) total_outputs: u32,
}

#[cfg(feature = "generate")]
impl GenerationObserver for WorkerGenerationObserver<'_> {
    fn checkpoint(&self) -> Result<(), GenerationError> {
        self.context
            .check_cancelled()
            .map_err(|failure| GenerationError::new(&failure.code, failure.subject))
    }

    fn update(&self, progress: WriterProgress) {
        self.context.report_generation_progress(
            "generating",
            Some(progress.table.as_str()),
            Some(progress.format.as_str()),
            progress.rows_written,
            progress.completed_outputs,
            self.total_outputs,
        );
    }
}

#[cfg(feature = "generate")]
pub(crate) fn generation_failure(error: GenerationError) -> AdapterFailure {
    if error.code == "canceled" {
        AdapterFailure::canceled()
    } else {
        AdapterFailure::new(&error.code, "generation")
    }
}

pub(crate) fn resolve_open_budget(
    requested: Option<ParquetOpenBudget>,
    worker: AdapterReadPolicy,
) -> Result<ParquetOpenBudget, AdapterFailure> {
    let maximum = ParquetOpenBudget::default();
    let mut policy = requested.unwrap_or_else(|| maximum.clone());
    let values = [
        policy.subject_retained_bytes,
        policy.footer_bytes,
        policy.schema_fields,
        policy.row_groups,
        policy.column_chunks,
        policy.pages,
        policy.page_header_bytes,
        policy.offset_index_bytes_per_subject,
        policy.offset_index_bytes_per_session,
    ];
    let maxima = [
        maximum.subject_retained_bytes,
        maximum.footer_bytes,
        maximum.schema_fields,
        maximum.row_groups,
        maximum.column_chunks,
        maximum.pages,
        maximum.page_header_bytes,
        maximum.offset_index_bytes_per_subject,
        maximum.offset_index_bytes_per_session,
    ];
    if values.contains(&0)
        || values
            .iter()
            .zip(maxima)
            .any(|(value, maximum)| *value > maximum)
    {
        return Err(AdapterFailure::new("invalidOpenBudget", "parquet"));
    }
    let worker_limit = worker
        .session_retained_mib
        .checked_mul(MIB)
        .ok_or_else(|| AdapterFailure::new("openBudgetOverflow", "session"))?;
    policy.subject_retained_bytes = policy.subject_retained_bytes.min(worker_limit);
    if policy.subject_retained_bytes == 0 {
        return Err(AdapterFailure::new("invalidOpenBudget", "session"));
    }
    Ok(policy)
}

/// Structural scope and display-only source evidence remain separate.
pub(crate) struct PreviewLabels<'a> {
    pub scope: &'a [Breadcrumb],
    pub copy: Option<&'a CapturedCopyProvenance>,
}

/// Frame one read Preview window as a document `rows` window
/// (`prisena-document-rows-v1`): the rows and their Arrow columns, the
/// structural position of each row as annotations beside the rows (never as
/// data columns; a Row Group ordinal names the page it opens), what the rows
/// are rows of as notes, and the scope's leaf capture. An unavailable scope
/// returns an empty window that states why and under which code, so a
/// reader sees the reason rather than an empty-looking page.
///
/// `file_fields` is the file's top-level Arrow field count, the column
/// population of a file or Row Group window.
pub(crate) fn encode_preview_rows(
    scope: &ParquetPreviewScope,
    labels: PreviewLabels<'_>,
    mut preview: ParquetDataPreview,
    offset: u64,
    limit: u64,
    file_fields: u64,
    payload_limit_bytes: u64,
) -> Result<Vec<u8>, AdapterFailure> {
    let mut notes = Vec::new();
    if let Some(copy) = labels.copy {
        notes.push(copy_preview_note(copy));
        let warnings = match &mut preview {
            ParquetDataPreview::Rows { warnings, .. }
            | ParquetDataPreview::Unavailable { warnings, .. } => warnings,
        };
        warnings.insert(0, copy_undetectable_changes(copy));
        warnings.insert(0, COPY_EVIDENCE_LIMITATION.into());
    }
    match preview {
        ParquetDataPreview::Unavailable {
            code,
            message,
            warnings,
            ..
        } => {
            let schema = std::sync::Arc::new(datafusion::arrow::datatypes::Schema::empty());
            let mut warnings = warnings;
            warnings.truncate(prisena_model::document::MAX_WARNINGS);
            let unavailable = DocumentRowsUnavailable {
                code: code.into(),
                message,
            };
            encode_rows_frame(
                schema,
                &[],
                RowsWindow {
                    offset,
                    limit,
                    total: None,
                    scope: labels.scope,
                    unavailable: Some(&unavailable),
                    total_columns: 0,
                    annotations: &[],
                    notes: &notes,
                    warnings: &warnings,
                },
                payload_limit_bytes,
            )
        }
        ParquetDataPreview::Rows {
            offset: first,
            total,
            schema,
            batches,
            row_group_ordinals,
            page_ordinals,
            page_row_offsets,
            captured_leaf_columns,
            total_leaf_columns,
            row_range_source,
            warnings,
            ..
        } => {
            // Each annotation names the level its values count in, whose
            // icon and tone head its column.
            let annotation = |id: &str, label: &str, icon: &str, values: Vec<Option<u64>>| {
                DocumentRowsAnnotation {
                    id: id.into(),
                    label: label.into(),
                    icon: Some(icon.into()),
                    values,
                    targets: Vec::new(),
                }
            };
            // Each Row Group ordinal is a way into that Row Group's page.
            let row_groups = || DocumentRowsAnnotation {
                targets: row_group_ordinals
                    .iter()
                    .copied()
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .take(MAX_ANNOTATION_TARGETS)
                    .map(|ordinal| DocumentRowsAnnotationTarget {
                        value: ordinal as u64,
                        page: row_group_descriptor(ordinal),
                    })
                    .collect(),
                ..annotation(
                    "rowGroup",
                    "Row Group",
                    "rowGroup",
                    row_group_ordinals
                        .iter()
                        .map(|ordinal| Some(*ordinal as u64))
                        .collect(),
                )
            };
            let pages = || {
                annotation(
                    "page",
                    "Page",
                    "page",
                    page_ordinals
                        .iter()
                        .map(|ordinal| ordinal.map(|value| value as u64))
                        .collect(),
                )
            };
            let page_rows = || annotation("pageRow", "Page row", "range", page_row_offsets.clone());
            // A Column Chunk's rows are its values in order, so each row's
            // position in the chunk is the window's first plus its index.
            let chunk_rows = || {
                annotation(
                    "columnChunkRow",
                    "Column Chunk row",
                    "columnChunk",
                    (0..page_row_offsets.len())
                        .map(|index| Some((first + index) as u64))
                        .collect(),
                )
            };
            // A Row Group or Page window fixes that identity already, so it
            // is stated only where the scope spans several.
            let annotations = match scope {
                ParquetPreviewScope::File | ParquetPreviewScope::SchemaField { .. } => {
                    vec![row_groups()]
                }
                ParquetPreviewScope::RowGroup { .. } => Vec::new(),
                ParquetPreviewScope::ColumnChunk { .. } => vec![pages(), chunk_rows(), page_rows()],
                ParquetPreviewScope::Page { .. } => vec![page_rows()],
            };
            // What the rows are is the window's own title (the rows block's);
            // a note states only what the window rests on or falls short of
            // (ADR-0175).
            if let Some(source) = row_range_source {
                notes.push(format!(
                    "Page-to-row mapping from {}.",
                    match source {
                        RowRangeSource::OffsetIndex => "the Parquet Offset Index",
                        RowRangeSource::PageHeader => "the Data Page header",
                        RowRangeSource::FlatValueCount => "the flat-column value count",
                        RowRangeSource::Unknown => "no established evidence",
                    }
                ));
            }
            if captured_leaf_columns < total_leaf_columns {
                notes.push(format!(
                    "This window carries {captured_leaf_columns} of {total_leaf_columns} leaf columns."
                ));
            }
            let total_columns = match scope {
                ParquetPreviewScope::File | ParquetPreviewScope::RowGroup { .. } => {
                    file_fields.max(schema.fields().len() as u64)
                }
                _ => schema.fields().len() as u64,
            };
            encode_rows_frame(
                schema,
                &batches,
                RowsWindow {
                    offset: first as u64,
                    limit,
                    total: Some(total),
                    scope: labels.scope,
                    unavailable: None,
                    total_columns,
                    annotations: &annotations,
                    notes: &notes,
                    warnings: &warnings,
                },
                payload_limit_bytes,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_worker_runtime::{CapturedCopyProtocol, CapturedCopyTimePrecision};
    use prisena_plugin_sdk::tabular_frame::decode_frame;

    #[test]
    fn captured_copy_unavailable_preview_keeps_a_full_scope_and_visible_notes() {
        let scope = ParquetPreviewScope::SchemaField {
            field_path: "a.list.element.b.list.element.c".into(),
        };
        let trail = crate::document::preview_scope(&scope, None);
        assert_eq!(trail.len(), prisena_model::document::MAX_BREADCRUMBS);
        for protocol in [CapturedCopyProtocol::Sftp, CapturedCopyProtocol::Ftps] {
            let copy = crate::source::copy_fixture(1, protocol, CapturedCopyTimePrecision::Seconds);
            let frame = encode_preview_rows(
                &scope,
                PreviewLabels {
                    scope: &trail,
                    copy: Some(&copy),
                },
                ParquetDataPreview::Unavailable {
                    evidence_origin: "fixture",
                    code: "unavailable",
                    message: "not available".into(),
                    warnings: Vec::new(),
                },
                0,
                10,
                1,
                1024 * 1024,
            )
            .unwrap();
            let (header, _, _) = decode_frame(&frame);
            assert_eq!(header["scope"], serde_json::to_value(&trail).unwrap());
            assert!(
                header["notes"][0]
                    .as_str()
                    .unwrap()
                    .contains(&copy.content_revision())
            );
            assert!(
                header["notes"][0]
                    .as_str()
                    .unwrap()
                    .contains("modification time precision: Seconds")
            );
            assert_eq!(header["warnings"].as_array().unwrap().len(), 2);
        }
    }
}
