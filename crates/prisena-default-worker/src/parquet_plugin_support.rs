//! Worker glue shared by the statically compiled Parquet plugin adapters.
//!
//! Each Parquet plugin owns its Session model, private request/result DTOs and
//! routes in its own adapter module. What lives here is Parquet-specific and
//! shared by those adapters: the Parquet target kind and operation scope, the
//! Job-bound capture control for the public leaf reader, frozen Open-budget
//! validation, generation progress and the framed Arrow Preview result.
//! Format-neutral glue lives in `plugin_support.rs`.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::{
    InspectionTargetKindV1, OperationAuthorityKindV1, OperationClassV1,
};
use prisena_format_worker_runtime::{AdapterFailure, AdapterReadPolicy, JobExecutionContext};
#[cfg(feature = "generate")]
use prisena_generator::{GenerationError, GenerationObserver, WriterProgress};
use prisena_model::{OpenBudgetPolicy, ParquetOpenBudget};
use prisena_parquet::{
    PREVIEW_CELL_CHARACTERS, PREVIEW_RESPONSE_BYTES, ParquetCaptureControl, ParquetDataPreview,
    ParquetPreviewScope, PreviewColumn, PreviewSemantics, RowRangeSource,
};
use prisena_query::{RowRetainer, TabularRetention, empty_ipc_stream};
use serde::Serialize;

use crate::catalog::{AdapterOperationDeclaration, PrivateProfileDeclaration};
use crate::plugin_support::{OperationScope, production_operation};
use crate::tabular_frame::{PREVIEW_ROWS_SCHEMA, body_allowance, encode_frame, encode_header};

const MIB: u64 = 1024 * 1024;

/// The Inspection target every Parquet plugin declares in its manifest
/// (`targetKind`); the Worker checks that the two agree.
pub(crate) const PARQUET_FILE: InspectionTargetKindV1 =
    InspectionTargetKindV1::from_static("parquetFile");

/// One operation of a Parquet plugin, declared through the format-neutral
/// builder with the Parquet format and target.
pub(crate) fn parquet_operation(
    editor_profile_id: Option<&str>,
    operation_key: &str,
    function_id: &str,
    class: OperationClassV1,
    requires: &[&str],
    required_authority: Vec<OperationAuthorityKindV1>,
    profiles: &mut Vec<PrivateProfileDeclaration>,
) -> AdapterOperationDeclaration {
    production_operation(
        &OperationScope {
            format_id: "parquet",
            target: &PARQUET_FILE,
            editor_profile_id,
        },
        operation_key,
        function_id,
        class,
        requires,
        required_authority,
        profiles,
    )
}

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
    let maximum = OpenBudgetPolicy::default().parquet;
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

/// Frame one read Preview window: bound its rows by the Parquet Preview
/// cell and response budgets (never above the Job allowance), trim its row
/// positions with them and restate the scope, window and bounds in a
/// `prisena-preview-rows-v2` header over the Arrow IPC rows.
pub(crate) fn encode_preview_frame(
    scope: &ParquetPreviewScope,
    preview: ParquetDataPreview,
    payload_limit_bytes: u64,
) -> Result<Vec<u8>, AdapterFailure> {
    let maximum = payload_limit_bytes.min(PREVIEW_RESPONSE_BYTES as u64);
    let arrow = |_| AdapterFailure::new("privateResult", "arrow");
    let (
        evidence_origin,
        semantics,
        offset,
        limit,
        total,
        columns,
        schema,
        batches,
        row_group_ordinals,
        page_ordinals,
        page_row_offsets,
        captured_leaf_columns,
        total_leaf_columns,
        row_range_source,
        warnings,
    ) = match preview {
        ParquetDataPreview::Unavailable {
            evidence_origin,
            code,
            message,
            warnings,
        } => {
            return encode_unavailable(scope, evidence_origin, code, &message, &warnings, maximum);
        }
        ParquetDataPreview::Rows {
            evidence_origin,
            semantics,
            offset,
            limit,
            total,
            columns,
            schema,
            batches,
            row_group_ordinals,
            page_ordinals,
            page_row_offsets,
            captured_leaf_columns,
            total_leaf_columns,
            row_range_source,
            warnings,
        } => (
            evidence_origin,
            semantics,
            offset,
            limit,
            total,
            columns,
            schema,
            batches,
            row_group_ordinals,
            page_ordinals,
            page_row_offsets,
            captured_leaf_columns,
            total_leaf_columns,
            row_range_source,
            warnings,
        ),
    };
    let mut retainer = RowRetainer::new(
        std::sync::Arc::clone(&schema),
        TabularRetention {
            rows: usize::MAX,
            cell_characters: PREVIEW_CELL_CHARACTERS,
            bytes: maximum,
        },
    )
    .map_err(arrow)?;
    for batch in &batches {
        retainer.offer(batch).map_err(arrow)?;
    }
    let mut retained = retainer.finish();
    let header = |retained_rows: usize, byte_limited: bool, truncated_cells: u64| {
        encode_header(&PreviewHeader {
            schema_version: PREVIEW_ROWS_SCHEMA,
            scope,
            body: PreviewHeaderBody::Rows {
                evidence_origin,
                semantics,
                offset,
                limit,
                total,
                columns: &columns,
                positions: PreviewPositions {
                    row_group_ordinals: &row_group_ordinals[..retained_rows],
                    page_ordinals: &page_ordinals[..retained_rows],
                    page_row_offsets: &page_row_offsets[..retained_rows],
                    row_range_source,
                },
                captured_leaf_columns,
                total_leaf_columns,
                retained_rows: retained_rows as u64,
                byte_limited,
                cell_character_limit: PREVIEW_CELL_CHARACTERS as u64,
                truncated_cells,
                warnings: &warnings,
            },
        })
    };
    let rows = |retained: &prisena_query::RetainedRows| {
        usize::try_from(retained.rows)
            .ok()
            .filter(|rows| *rows <= row_group_ordinals.len())
            .ok_or_else(|| AdapterFailure::new("privateResult", "preview-positions"))
    };
    let first = header(
        rows(&retained)?,
        retained.byte_limited,
        retained.truncated_cells,
    )?;
    let fits = match body_allowance(&first, maximum) {
        Some(allowance) => retained.trim_to(allowance).map_err(arrow)?,
        None => false,
    };
    if !fits {
        return encode_unavailable(
            scope,
            evidence_origin,
            "previewMetadataBudgetExceeded",
            &format!(
                "The projected Arrow column metadata exceeds the {maximum}-byte inline preview response budget. Select a narrower field or Column Chunk."
            ),
            &warnings,
            maximum,
        );
    }
    let header = header(
        rows(&retained)?,
        retained.byte_limited,
        retained.truncated_cells,
    )?;
    encode_frame(&header, &retained.encode().map_err(arrow)?, maximum)
}

fn encode_unavailable(
    scope: &ParquetPreviewScope,
    evidence_origin: &'static str,
    code: &'static str,
    message: &str,
    warnings: &[String],
    maximum: u64,
) -> Result<Vec<u8>, AdapterFailure> {
    let header = encode_header(&PreviewHeader {
        schema_version: PREVIEW_ROWS_SCHEMA,
        scope,
        body: PreviewHeaderBody::Unavailable {
            evidence_origin,
            code,
            message,
            warnings,
        },
    })?;
    let stream = empty_ipc_stream().map_err(|_| AdapterFailure::new("privateResult", "arrow"))?;
    encode_frame(&header, &stream, maximum)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviewHeader<'a> {
    schema_version: &'static str,
    scope: &'a ParquetPreviewScope,
    #[serde(flatten)]
    body: PreviewHeaderBody<'a>,
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum PreviewHeaderBody<'a> {
    Rows {
        evidence_origin: &'static str,
        semantics: PreviewSemantics,
        offset: usize,
        limit: usize,
        total: u64,
        columns: &'a [PreviewColumn],
        positions: PreviewPositions<'a>,
        captured_leaf_columns: usize,
        total_leaf_columns: usize,
        retained_rows: u64,
        byte_limited: bool,
        cell_character_limit: u64,
        truncated_cells: u64,
        warnings: &'a [String],
    },
    Unavailable {
        evidence_origin: &'static str,
        code: &'static str,
        message: &'a str,
        warnings: &'a [String],
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviewPositions<'a> {
    row_group_ordinals: &'a [usize],
    page_ordinals: &'a [Option<usize>],
    page_row_offsets: &'a [Option<u64>],
    #[serde(skip_serializing_if = "Option::is_none")]
    row_range_source: Option<RowRangeSource>,
}
