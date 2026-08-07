//! PROTOTYPE ONLY.
//!
//! This backend answers one question: can a small Tauri shell expose real
//! Parquet structure and fully executed DataFusion plans without moving large
//! Arrow state into the webview? It deliberately keeps all inspection sessions
//! in memory.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, SecondsFormat, Utc};
use datafusion::parquet::arrow::arrow_reader::{
    ArrowReaderOptions, ParquetRecordBatchReaderBuilder,
};
use datafusion::parquet::basic::{ConvertedType, Repetition, Type as PhysicalType};
use datafusion::parquet::file::metadata::{PageIndexPolicy, ParquetMetaData};
use datafusion::parquet::file::statistics::{Statistics, ValueStatistics};
use datafusion::parquet::schema::types::Type as ParquetType;
use datafusion::prelude::{ParquetReadOptions, SQLOptions, SessionContext};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::{Mutex, RwLock};

const TABLE_NAME: &str = "data";
const DEFAULT_PAGE_SIZE: usize = 100;
const MAX_PAGE_SIZE: usize = 500;
const MAX_RETAINED_OFFSET_INDEX_BYTES: u64 = 16 * 1_024 * 1_024;

mod execution_run;
mod paimon_table;
mod parquet_inspection;
mod workspace_root;

use execution_run::{ArrowBatchSummary, PlanEvidence, ResultColumn};
use paimon_table::{
    PaimonManifestEntryPage, PaimonManifestPage, PaimonOverview, PaimonSession, open_paimon_table,
};
use parquet_inspection::{ParquetDataPreview, ParquetPagePage, ParquetPreviewScope};
use workspace_root::{
    PickLocalWorkspaceRootResponse, WorkspaceActivationMode, WorkspaceEntryActivation,
    WorkspaceEntryPage,
};

type CommandResult<T> = Result<T, String>;

#[derive(Default)]
struct AppState {
    sessions: RwLock<BTreeMap<String, InspectionSession>>,
    workspace_roots: RwLock<workspace_root::WorkspaceRootRegistry>,
    run_gate: Mutex<()>,
    session_sequence: AtomicU64,
    run_sequence: AtomicU64,
}

#[tauri::command]
async fn pick_local_workspace_root(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<PickLocalWorkspaceRootResponse> {
    let selected = tauri::async_runtime::spawn_blocking(move || {
        let selected = app
            .dialog()
            .file()
            .set_title("Add a local Workspace Root")
            .blocking_pick_folder();
        let Some(selected) = selected else {
            return Ok(None);
        };
        let path = selected.into_path().map_err(|_| {
            "The selected Workspace Root is not a local filesystem path".to_string()
        })?;
        workspace_root::prepare_local_workspace_root(path).map(Some)
    })
    .await
    .map_err(|error| format!("Workspace Root picker worker failed: {error}"))??;

    let Some((path, display_name)) = selected else {
        return Ok(PickLocalWorkspaceRootResponse::canceled());
    };
    let root =
        workspace_root::register_local_workspace_root(&state.workspace_roots, path, display_name)
            .await?;
    Ok(PickLocalWorkspaceRootResponse::selected(root))
}

#[tauri::command]
async fn list_workspace_entries(
    state: State<'_, AppState>,
    root_id: String,
    parent_entry_id: Option<String>,
    cursor: Option<String>,
    limit: Option<usize>,
) -> CommandResult<WorkspaceEntryPage> {
    workspace_root::list_workspace_entries_inner(
        state.inner(),
        &root_id,
        parent_entry_id.as_deref(),
        cursor.as_deref(),
        limit,
    )
    .await
}

#[tauri::command]
async fn activate_workspace_entry(
    state: State<'_, AppState>,
    root_id: String,
    entry_id: String,
    mode: WorkspaceActivationMode,
) -> CommandResult<WorkspaceEntryActivation> {
    workspace_root::activate_workspace_entry_inner(state.inner(), &root_id, &entry_id, mode).await
}

#[tauri::command]
async fn remove_workspace_root(state: State<'_, AppState>, root_id: String) -> CommandResult<bool> {
    Ok(workspace_root::remove_workspace_root_inner(&state.workspace_roots, &root_id).await)
}

/// One physical Parquet file a Session has authorized reads of.
///
/// A Parquet Session's subject is the file it opened. A Paimon Session mints one
/// of these only when the validated walk resolves a File Reference, which is
/// what extends containment to drill-in by construction (ADR-0026).
#[derive(Clone)]
struct ParquetSubject {
    path: PathBuf,
    stamp: FileStamp,
    metadata: Arc<ParquetMetaData>,
}

#[derive(Clone)]
struct ParquetSession {
    subject: ParquetSubject,
    overview: FileOverview,
}

/// The seam between formats sits here, not at structure (ADR-0026). Everything
/// above this type — open, close, Revision validation, paging, the preview
/// envelope, containment — is shared; everything below it stays format-native.
#[derive(Clone)]
enum InspectionSession {
    Parquet(ParquetSession),
    Paimon(Arc<PaimonSession>),
}

impl InspectionSession {
    fn overview(&self) -> FileOverview {
        match self {
            Self::Parquet(session) => session.overview.clone(),
            Self::Paimon(session) => {
                FileOverview::PaimonTable(Box::new(session.overview().clone()))
            }
        }
    }

    fn session_id(&self) -> &str {
        match self {
            Self::Parquet(session) => session.overview.session_id(),
            Self::Paimon(session) => &session.overview().session_id,
        }
    }

    /// The Parquet file one structure call should read.
    ///
    /// A Parquet Session resolves an absent reference to its own file. A Paimon
    /// Session requires a reference and rejects any its walk did not mint.
    fn parquet_subject(&self, file_reference: Option<&str>) -> CommandResult<ParquetSubject> {
        match (self, file_reference) {
            (Self::Parquet(session), None) => Ok(session.subject.clone()),
            (Self::Parquet(_), Some(_)) => Err(
                "This session is a single Parquet file, so it has no addressable file references"
                    .to_string(),
            ),
            (Self::Paimon(session), Some(reference)) => {
                session.ensure_snapshot_present()?;
                session.parquet_subject(reference)
            }
            (Self::Paimon(_), None) => Err(
                "This session is a Paimon table, so Parquet structure needs the data file to read"
                    .to_string(),
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FileStamp {
    bytes: u64,
    modified_nanos: u128,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenFileResponse {
    canceled: bool,
    overview: Option<FileOverview>,
}

/// Discriminated by target kind rather than widened with optional fields, so no
/// consumer has to decide which fields are meaningful for the target in front of
/// it (ADR-0026).
#[derive(Clone, Serialize)]
#[serde(tag = "targetKind", rename_all = "camelCase")]
enum FileOverview {
    ParquetFile(Box<ParquetOverview>),
    PaimonTable(Box<PaimonOverview>),
}

impl FileOverview {
    fn session_id(&self) -> &str {
        match self {
            Self::ParquetFile(overview) => &overview.session_id,
            Self::PaimonTable(overview) => &overview.session_id,
        }
    }

    /// Reached only by the test suite today; the workspace layer computes a
    /// Parquet revision from the file stamp it already validated.
    #[cfg(test)]
    fn source_path(&self) -> &str {
        match self {
            Self::ParquetFile(overview) => &overview.source_path,
            Self::PaimonTable(overview) => &overview.source_path,
        }
    }

    #[cfg(test)]
    fn source_revision(&self) -> &str {
        match self {
            Self::ParquetFile(overview) => &overview.source_revision,
            Self::PaimonTable(overview) => &overview.source_revision,
        }
    }

    #[cfg(test)]
    fn expect_parquet(&self) -> &ParquetOverview {
        match self {
            Self::ParquetFile(overview) => overview,
            Self::PaimonTable(_) => panic!("expected a Parquet file target"),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ParquetOverview {
    session_id: String,
    source_name: String,
    source_path: String,
    source_revision: String,
    file_size: u64,
    parquet_version: String,
    created_by: String,
    row_count: u64,
    row_group_count: usize,
    leaf_column_count: usize,
    compressed_bytes: u64,
    uncompressed_bytes: u64,
    footer_bytes: u64,
    modified_at: String,
    codec_summary: Vec<String>,
    has_column_index: bool,
    has_offset_index: bool,
    has_bloom_filter: bool,
    schema: Vec<SchemaField>,
    warnings: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SchemaField {
    id: String,
    name: String,
    logical_type: String,
    physical_type: String,
    repetition: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    field_id: Option<i32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    children: Vec<SchemaField>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RowGroupPage {
    offset: usize,
    limit: usize,
    total: usize,
    items: Vec<RowGroup>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RowGroup {
    ordinal: usize,
    rows: u64,
    columns: usize,
    compressed_bytes: u64,
    uncompressed_bytes: u64,
    offset: u64,
    total_byte_size: u64,
    index_coverage: f64,
    bloom_coverage: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    sort_key: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ColumnChunkPage {
    row_group: usize,
    offset: usize,
    limit: usize,
    total: usize,
    items: Vec<ColumnChunk>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ColumnChunk {
    row_group: usize,
    ordinal: usize,
    path: String,
    physical_type: String,
    logical_type: String,
    codec: String,
    encodings: Vec<String>,
    values: u64,
    null_count: Option<u64>,
    compressed_bytes: u64,
    uncompressed_bytes: u64,
    data_offset: i64,
    min: String,
    max: String,
    column_index: &'static str,
    offset_index: &'static str,
    bloom_filter: &'static str,
}

/// What a Run read, recorded on the Run itself.
///
/// A Run Tab outlives the navigation that produced it and is decoupled from the
/// Session that ran it, so the Run has to be able to name its own Target
/// Revision without asking anything else. For a Paimon table that means the
/// bound snapshot and schema as numbers rather than only inside a label, so a
/// reader never has to parse the Revision string back apart (ADR-0027).
#[derive(Serialize)]
#[serde(tag = "targetKind", rename_all = "camelCase")]
enum RunTargetBinding {
    #[serde(rename_all = "camelCase")]
    ParquetFile {
        source_name: String,
        source_revision: String,
    },
    #[serde(rename_all = "camelCase")]
    PaimonTable {
        source_name: String,
        source_revision: String,
        branch: String,
        snapshot_id: i64,
        schema_id: i64,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct QueryResult {
    run_id: String,
    status: RunStatus,
    duration_ms: u64,
    sql: String,
    target_binding: RunTargetBinding,
    plan_evidence: PlanEvidence,
    columns: Vec<ResultColumn>,
    rows: Vec<Vec<Value>>,
    total_rows: u64,
    total_batches: usize,
    batches: Vec<ArrowBatchSummary>,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum RunStatus {
    Completed,
}

#[tauri::command]
async fn pick_parquet(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<OpenFileResponse> {
    let selected = app
        .dialog()
        .file()
        .set_title("Open a Parquet file")
        .add_filter("Apache Parquet", &["parquet", "pq"])
        .blocking_pick_file();

    let Some(selected) = selected else {
        return Ok(OpenFileResponse {
            canceled: true,
            overview: None,
        });
    };

    let path = selected
        .into_path()
        .map_err(|_| "The selected item is not a local filesystem path".to_string())?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let current = tauri::async_runtime::spawn_blocking(move || load_parquet(path, session_number))
        .await
        .map_err(|error| format!("Parquet inspection worker failed: {error}"))??;

    let overview = insert_session(state.inner(), InspectionSession::Parquet(current)).await;

    Ok(OpenFileResponse {
        canceled: false,
        overview: Some(overview),
    })
}

/// The picker entry point. `activate_workspace_entry` in `workspace_root.rs`
/// is the other: it opens a table candidate the Explorer's own discovery
/// already classified (ADR-0021's amendment).
#[tauri::command]
async fn pick_paimon_table(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<OpenFileResponse> {
    let selected = app
        .dialog()
        .file()
        .set_title("Open a Paimon table directory")
        .blocking_pick_folder();

    let Some(selected) = selected else {
        return Ok(OpenFileResponse {
            canceled: true,
            overview: None,
        });
    };

    let path = selected
        .into_path()
        .map_err(|_| "The selected item is not a local filesystem path".to_string())?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let session = open_paimon_table(path, session_number).await?;
    let overview =
        insert_session(state.inner(), InspectionSession::Paimon(Arc::new(session))).await;

    Ok(OpenFileResponse {
        canceled: false,
        overview: Some(overview),
    })
}

#[tauri::command]
async fn open_latest_revision(
    state: State<'_, AppState>,
    session_id: String,
) -> CommandResult<FileOverview> {
    open_latest_revision_inner(state.inner(), &session_id).await
}

async fn open_latest_revision_inner(
    state: &AppState,
    session_id: &str,
) -> CommandResult<FileOverview> {
    // Refresh reads the source again on purpose. The originating session can
    // represent an older revision and remains available until it is closed.
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let opened = match inspection_session(state, session_id).await? {
        InspectionSession::Parquet(session) => {
            let path = session.subject.path;
            let reloaded =
                tauri::async_runtime::spawn_blocking(move || load_parquet(path, session_number))
                    .await
                    .map_err(|error| format!("Parquet inspection worker failed: {error}"))??;
            InspectionSession::Parquet(reloaded)
        }
        InspectionSession::Paimon(session) => {
            // Re-resolving the latest snapshot walks and pins again, so the new
            // Session's evidence and its Revision label describe the same commit.
            let table_dir = session.table_dir().to_path_buf();
            InspectionSession::Paimon(Arc::new(
                open_paimon_table(table_dir, session_number).await?,
            ))
        }
    };
    Ok(insert_session(state, opened).await)
}

#[tauri::command]
async fn close_inspection_session(
    state: State<'_, AppState>,
    session_id: String,
) -> CommandResult<bool> {
    Ok(close_inspection_session_inner(state.inner(), &session_id).await)
}

async fn close_inspection_session_inner(state: &AppState, session_id: &str) -> bool {
    state.sessions.write().await.remove(session_id).is_some()
}

#[tauri::command]
async fn get_row_groups(
    state: State<'_, AppState>,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<RowGroupPage> {
    let current = parquet_subject(state.inner(), &session_id, file_reference.as_deref()).await?;
    ensure_unchanged(&current)?;
    let total = current.metadata.num_row_groups();
    let (start, end, effective_limit) = page_bounds(total, offset, limit);
    let items = current.metadata.row_groups()[start..end]
        .iter()
        .enumerate()
        .map(|(relative, row_group)| row_group_summary(start + relative, row_group))
        .collect();

    Ok(RowGroupPage {
        offset: start,
        limit: effective_limit,
        total,
        items,
    })
}

#[tauri::command]
async fn get_column_chunks(
    state: State<'_, AppState>,
    session_id: String,
    file_reference: Option<String>,
    row_group: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<ColumnChunkPage> {
    let current = parquet_subject(state.inner(), &session_id, file_reference.as_deref()).await?;
    ensure_unchanged(&current)?;
    let group = current
        .metadata
        .row_groups()
        .get(row_group)
        .ok_or_else(|| {
            format!(
                "Row group {row_group} does not exist (file has {} row groups)",
                current.metadata.num_row_groups()
            )
        })?;
    let total = group.num_columns();
    let (start, end, effective_limit) = page_bounds(total, offset, limit);
    let items = group.columns()[start..end]
        .iter()
        .enumerate()
        .map(|(relative, column)| {
            let ordinal = start + relative;
            let offset_index_loaded = column.offset_index_offset().is_some()
                && current
                    .metadata
                    .offset_index()
                    .and_then(|groups| groups.get(row_group))
                    .and_then(|columns| columns.get(ordinal))
                    .is_some();
            column_chunk_summary(row_group, ordinal, column, offset_index_loaded)
        })
        .collect();

    Ok(ColumnChunkPage {
        row_group,
        offset: start,
        limit: effective_limit,
        total,
        items,
    })
}

#[tauri::command]
async fn get_parquet_pages(
    state: State<'_, AppState>,
    session_id: String,
    file_reference: Option<String>,
    row_group: usize,
    column: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<ParquetPagePage> {
    let current = parquet_subject(state.inner(), &session_id, file_reference.as_deref()).await?;
    tauri::async_runtime::spawn_blocking(move || {
        parquet_inspection::get_parquet_pages(&current, row_group, column, offset, limit)
    })
    .await
    .map_err(|error| format!("Parquet Page inspection worker failed: {error}"))?
}

#[tauri::command]
async fn preview_parquet_data(
    state: State<'_, AppState>,
    session_id: String,
    file_reference: Option<String>,
    scope: ParquetPreviewScope,
    offset: usize,
    limit: usize,
) -> CommandResult<ParquetDataPreview> {
    let current = parquet_subject(state.inner(), &session_id, file_reference.as_deref()).await?;
    let through_reference = file_reference.is_some();
    tauri::async_runtime::spawn_blocking(move || {
        let mut preview = parquet_inspection::preview_parquet_data(&current, scope, offset, limit)?;
        if through_reference {
            parquet_inspection::relabel_as_physical_file_rows(&mut preview);
        }
        Ok(preview)
    })
    .await
    .map_err(|error| format!("Parquet data preview worker failed: {error}"))?
}

/// Open one of a Paimon table's data files as its own standalone Parquet Target.
///
/// The standalone Target and the file reached inside the table are distinct
/// Inspection Targets with independent Sessions and no asserted relationship
/// (ADR-0025). Only a File Reference the validated walk minted can name the
/// file, so this cannot become a way to open an arbitrary path.
#[tauri::command]
async fn open_paimon_data_file_as_target(
    state: State<'_, AppState>,
    session_id: String,
    file_reference: String,
) -> CommandResult<FileOverview> {
    let subject = parquet_subject(state.inner(), &session_id, Some(&file_reference)).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let path = subject.path;
    let opened = tauri::async_runtime::spawn_blocking(move || load_parquet(path, session_number))
        .await
        .map_err(|error| format!("Parquet inspection worker failed: {error}"))??;
    Ok(insert_session(state.inner(), InspectionSession::Parquet(opened)).await)
}

#[tauri::command]
async fn get_paimon_manifests(
    state: State<'_, AppState>,
    session_id: String,
    offset: usize,
    limit: usize,
) -> CommandResult<PaimonManifestPage> {
    let session = paimon_session(state.inner(), &session_id).await?;
    session.ensure_snapshot_present()?;
    Ok(session.manifests_page(offset, limit))
}

#[tauri::command]
async fn get_paimon_manifest_entries(
    state: State<'_, AppState>,
    session_id: String,
    manifest: String,
    offset: usize,
    limit: usize,
) -> CommandResult<PaimonManifestEntryPage> {
    let session = paimon_session(state.inner(), &session_id).await?;
    session.ensure_snapshot_present()?;
    session.manifest_entries_page(&manifest, offset, limit)
}

/// Physical File Rows for one data file, addressed by File Reference.
#[tauri::command]
async fn preview_paimon_file_rows(
    state: State<'_, AppState>,
    session_id: String,
    file_reference: String,
    offset: usize,
    limit: usize,
) -> CommandResult<ParquetDataPreview> {
    let current = parquet_subject(state.inner(), &session_id, Some(&file_reference)).await?;
    tauri::async_runtime::spawn_blocking(move || {
        parquet_inspection::preview_physical_file_rows(&current, offset, limit)
    })
    .await
    .map_err(|error| format!("Paimon file row preview worker failed: {error}"))?
}

#[tauri::command]
async fn run_query(
    state: State<'_, AppState>,
    session_id: String,
    sql: String,
    preview_rows: usize,
) -> CommandResult<QueryResult> {
    run_query_inner(state.inner(), &session_id, sql, preview_rows).await
}

async fn run_query_inner(
    state: &AppState,
    session_id: &str,
    sql: String,
    preview_rows: usize,
) -> CommandResult<QueryResult> {
    let sql = sql.trim().to_string();
    if sql.is_empty() {
        return Err("SQL is empty".to_string());
    }

    // The first prototype intentionally allows one complete run at a time.
    let _run_guard = state.run_gate.lock().await;
    let session = inspection_session(state, session_id).await?;
    let run_number = state.run_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let run_id = make_scoped_id("run", run_number);
    let started = Instant::now();

    let context = SessionContext::new();
    // Taken where the target is registered, so the Run records the Revision it
    // actually read rather than whatever the Session says later.
    let target_binding = match session.overview() {
        FileOverview::ParquetFile(overview) => RunTargetBinding::ParquetFile {
            source_name: overview.source_name.clone(),
            source_revision: overview.source_revision.clone(),
        },
        FileOverview::PaimonTable(overview) => RunTargetBinding::PaimonTable {
            source_name: overview.source_name.clone(),
            source_revision: overview.source_revision.clone(),
            branch: overview.branch.clone(),
            // A table with no bound snapshot is never queryable, so this holds
            // by the time a Run can exist.
            snapshot_id: overview
                .snapshot_id
                .ok_or_else(|| "This table has no bound snapshot to run against".to_string())?,
            schema_id: overview.schema_id,
        },
    };
    match &session {
        InspectionSession::Parquet(parquet) => {
            ensure_unchanged(&parquet.subject)?;
            let path = parquet
                .subject
                .path
                .to_str()
                .ok_or_else(|| "The selected file path is not valid UTF-8".to_string())?;
            context
                .register_parquet(TABLE_NAME, path, ParquetReadOptions::default())
                .await
                .map_err(|error| {
                    format!("Could not register selected Parquet file as `{TABLE_NAME}`: {error}")
                })?;
        }
        InspectionSession::Paimon(paimon) => {
            paimon.ensure_snapshot_present()?;
            // Registration accepts only a table this Session already pinned. An
            // unpinned provider re-resolves the latest snapshot on every scan,
            // which would make the Revision label a lie (ADR-0027).
            let pinned = paimon.queryable()?;
            let provider = paimon_datafusion::PaimonTableProvider::try_new(pinned.clone())
                .map_err(|error| {
                    format!("Could not register this Paimon table as `{TABLE_NAME}`: {error}")
                })?;
            context
                .register_table(TABLE_NAME, Arc::new(provider))
                .map_err(|error| {
                    format!("Could not register this Paimon table as `{TABLE_NAME}`: {error}")
                })?;
        }
    }

    // The registered Paimon provider implements `insert_into`. This statement
    // level policy is the only thing standing between a query and that write
    // path; relaxing it touches that guarantee (ADR-0027).
    let sql_options = SQLOptions::new()
        .with_allow_ddl(false)
        .with_allow_dml(false)
        .with_allow_statements(false);
    let dataframe = context
        .sql_with_options(&sql, sql_options)
        .await
        .map_err(|error| format!("SQL planning failed: {error}"))?;

    let output =
        execution_run::execute_datafusion_run(&context, dataframe, &run_id, preview_rows).await?;

    Ok(QueryResult {
        run_id,
        status: RunStatus::Completed,
        duration_ms: elapsed_millis(started),
        sql,
        target_binding,
        plan_evidence: output.plan_evidence,
        columns: output.columns,
        rows: output.rows,
        total_rows: output.total_rows,
        total_batches: output.total_batches,
        batches: output.batches,
    })
}

async fn insert_session(state: &AppState, session: InspectionSession) -> FileOverview {
    let overview = session.overview();
    state
        .sessions
        .write()
        .await
        .insert(session.session_id().to_string(), session);
    overview
}

async fn inspection_session(
    state: &AppState,
    session_id: &str,
) -> CommandResult<InspectionSession> {
    state
        .sessions
        .read()
        .await
        .get(session_id)
        .cloned()
        .ok_or_else(|| format!("Inspection session `{session_id}` is not open"))
}

async fn paimon_session(state: &AppState, session_id: &str) -> CommandResult<Arc<PaimonSession>> {
    match inspection_session(state, session_id).await? {
        InspectionSession::Paimon(session) => Ok(session),
        InspectionSession::Parquet(_) => Err(format!(
            "Inspection session `{session_id}` is not a Paimon table"
        )),
    }
}

async fn parquet_subject(
    state: &AppState,
    session_id: &str,
    file_reference: Option<&str>,
) -> CommandResult<ParquetSubject> {
    inspection_session(state, session_id)
        .await?
        .parquet_subject(file_reference)
}

/// Read one Parquet file's footer into a subject a structure command can serve.
fn load_parquet_subject(path: &Path) -> CommandResult<(ParquetSubject, u64, Option<String>)> {
    let path = path
        .canonicalize()
        .map_err(|error| format!("Could not resolve selected path: {error}"))?;
    let os_metadata = path
        .metadata()
        .map_err(|error| format!("Could not inspect selected path: {error}"))?;
    if !os_metadata.is_file() {
        return Err("The selected path is not a regular file".to_string());
    }
    let stamp = file_stamp(&os_metadata)?;

    let mut file = File::open(&path)
        .map_err(|error| format!("Could not open selected Parquet file: {error}"))?;
    let footer_bytes = read_footer_size(&mut file, stamp.bytes)?;
    file.seek(SeekFrom::Start(0))
        .map_err(|error| format!("Could not rewind selected file: {error}"))?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|error| format!("The selected file is not readable Parquet: {error}"))?;
    let initial_metadata = Arc::clone(builder.metadata());
    let (metadata, offset_index_warning) = retain_bounded_offset_indexes(&path, initial_metadata);

    Ok((
        ParquetSubject {
            path,
            stamp,
            metadata,
        },
        footer_bytes,
        offset_index_warning,
    ))
}

fn load_parquet(path: PathBuf, session_number: u64) -> CommandResult<ParquetSession> {
    let (subject, footer_bytes, offset_index_warning) = load_parquet_subject(&path)?;
    let mut overview = build_overview(
        &subject.path,
        subject.stamp,
        footer_bytes,
        &subject.metadata,
        session_number,
    );
    if let Some(warning) = offset_index_warning {
        overview.warnings.push(warning);
    }
    Ok(ParquetSession {
        subject,
        overview: FileOverview::ParquetFile(Box::new(overview)),
    })
}

fn retain_bounded_offset_indexes(
    path: &Path,
    initial_metadata: Arc<ParquetMetaData>,
) -> (Arc<ParquetMetaData>, Option<String>) {
    let declared_bytes = match declared_offset_index_bytes(&initial_metadata) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return (initial_metadata, None),
        Err(warning) => return (initial_metadata, Some(warning)),
    };
    if declared_bytes > MAX_RETAINED_OFFSET_INDEX_BYTES {
        return (
            initial_metadata,
            Some(format!(
                "Offset Index contents were not retained because the footer declares {declared_bytes} bytes, above the {MAX_RETAINED_OFFSET_INDEX_BYTES}-byte per-Session limit."
            )),
        );
    }

    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) => {
            return (
                initial_metadata,
                Some(format!(
                    "Offset Index contents could not be retained because the file could not be reopened: {error}"
                )),
            );
        }
    };
    let options = ArrowReaderOptions::new()
        .with_column_index_policy(PageIndexPolicy::Skip)
        .with_offset_index_policy(PageIndexPolicy::Optional);
    match ParquetRecordBatchReaderBuilder::try_new_with_options(file, options) {
        Ok(builder) => (Arc::clone(builder.metadata()), None),
        Err(error) => (
            initial_metadata,
            Some(format!(
                "Offset Index contents could not be retained; Page row ranges will use header evidence where possible: {error}"
            )),
        ),
    }
}

fn declared_offset_index_bytes(metadata: &ParquetMetaData) -> Result<Option<u64>, String> {
    let mut found = false;
    let mut total = 0_u64;
    for (row_group, group) in metadata.row_groups().iter().enumerate() {
        for (column, chunk) in group.columns().iter().enumerate() {
            if chunk.offset_index_offset().is_none() {
                continue;
            }
            found = true;
            let length = chunk.offset_index_length().ok_or_else(|| {
                format!(
                    "Offset Index contents were not retained because row group {row_group}, column {column} declares an offset without a length."
                )
            })?;
            let length = u64::try_from(length).map_err(|_| {
                format!(
                    "Offset Index contents were not retained because row group {row_group}, column {column} declares a negative length."
                )
            })?;
            total = total.checked_add(length).ok_or_else(|| {
                "Offset Index contents were not retained because their declared size overflowed."
                    .to_string()
            })?;
        }
    }
    Ok(found.then_some(total))
}

fn build_overview(
    path: &Path,
    stamp: FileStamp,
    footer_bytes: u64,
    metadata: &ParquetMetaData,
    session_number: u64,
) -> ParquetOverview {
    let file_metadata = metadata.file_metadata();
    let mut codecs = BTreeSet::new();
    let mut compressed_bytes = 0_u64;
    let mut uncompressed_bytes = 0_u64;
    let mut has_column_index = false;
    let mut has_offset_index = false;
    let mut has_bloom_filter = false;
    let mut external_columns = 0_usize;

    for row_group in metadata.row_groups() {
        compressed_bytes =
            compressed_bytes.saturating_add(nonnegative(row_group.compressed_size()));
        uncompressed_bytes =
            uncompressed_bytes.saturating_add(nonnegative(row_group.total_byte_size()));
        for column in row_group.columns() {
            codecs.insert(format!("{:?}", column.compression()));
            has_column_index |= column.column_index_offset().is_some();
            has_offset_index |= column.offset_index_offset().is_some();
            has_bloom_filter |= column.bloom_filter_offset().is_some();
            external_columns += usize::from(column.file_path().is_some());
        }
    }

    let mut warnings = vec![
        "Prototype mode reads the selected path directly; changing the file invalidates this session."
            .to_string(),
    ];
    if !has_bloom_filter {
        warnings.push("No Bloom filter locations are declared in the footer.".to_string());
    }
    if external_columns > 0 {
        warnings.push(format!(
            "{external_columns} column chunks reference external files; this prototype does not follow them."
        ));
    }

    let source_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let modified = path
        .metadata()
        .ok()
        .and_then(|value| value.modified().ok())
        .unwrap_or(UNIX_EPOCH);
    let root = file_metadata.schema();
    let schema = root
        .get_fields()
        .iter()
        .enumerate()
        .map(|(ordinal, field)| {
            parquet_schema_field(field.as_ref(), &format!("{ordinal}"), field.name())
        })
        .collect();

    ParquetOverview {
        session_id: make_scoped_id("session", session_number),
        source_name,
        source_path: path.display().to_string(),
        source_revision: source_revision(path, stamp),
        file_size: stamp.bytes,
        parquet_version: file_metadata.version().to_string(),
        created_by: file_metadata.created_by().unwrap_or("Unknown").to_string(),
        row_count: nonnegative(file_metadata.num_rows()),
        row_group_count: metadata.num_row_groups(),
        leaf_column_count: file_metadata.schema_descr().num_columns(),
        compressed_bytes,
        uncompressed_bytes,
        footer_bytes,
        modified_at: DateTime::<Utc>::from(modified).to_rfc3339_opts(SecondsFormat::Millis, true),
        codec_summary: codecs.into_iter().collect(),
        has_column_index,
        has_offset_index,
        has_bloom_filter,
        schema,
        warnings,
    }
}

fn parquet_schema_field(field: &ParquetType, id: &str, path: &str) -> SchemaField {
    let info = field.get_basic_info();
    let children = if field.is_group() {
        field
            .get_fields()
            .iter()
            .enumerate()
            .map(|(ordinal, child)| {
                let child_id = format!("{id}.{ordinal}");
                let child_path = format!("{path}.{}", child.name());
                parquet_schema_field(child.as_ref(), &child_id, &child_path)
            })
            .collect()
    } else {
        Vec::new()
    };
    let field_id = info.has_id().then(|| info.id());

    SchemaField {
        id: path.to_string(),
        name: field.name().to_string(),
        logical_type: parquet_logical_type(field),
        physical_type: parquet_physical_type(field),
        repetition: repetition_name(if info.has_repetition() {
            info.repetition()
        } else {
            Repetition::REQUIRED
        }),
        field_id,
        children,
    }
}

fn parquet_logical_type(field: &ParquetType) -> String {
    let info = field.get_basic_info();
    if let Some(logical) = info.logical_type_ref() {
        return format!("{logical:?}");
    }
    if info.converted_type() != ConvertedType::NONE {
        return format!("{:?}", info.converted_type());
    }
    if field.is_group() {
        "Struct".to_string()
    } else {
        format!("{:?}", field.get_physical_type())
    }
}

fn parquet_physical_type(field: &ParquetType) -> String {
    match field {
        ParquetType::PrimitiveType {
            physical_type: PhysicalType::FIXED_LEN_BYTE_ARRAY,
            type_length,
            ..
        } => format!("FIXED_LEN_BYTE_ARRAY({type_length})"),
        ParquetType::PrimitiveType { physical_type, .. } => format!("{physical_type:?}"),
        ParquetType::GroupType { .. } => "GROUP".to_string(),
    }
}

fn repetition_name(repetition: Repetition) -> String {
    format!("{repetition:?}")
}

fn row_group_summary(
    ordinal: usize,
    row_group: &datafusion::parquet::file::metadata::RowGroupMetaData,
) -> RowGroup {
    let columns = row_group.columns();
    let column_count = columns.len();
    let indexed = columns
        .iter()
        .filter(|column| {
            column.column_index_offset().is_some() && column.offset_index_offset().is_some()
        })
        .count();
    let bloom = columns
        .iter()
        .filter(|column| column.bloom_filter_offset().is_some())
        .count();
    let inferred_offset = columns
        .iter()
        .filter_map(|column| {
            column
                .dictionary_page_offset()
                .unwrap_or_else(|| column.data_page_offset())
                .try_into()
                .ok()
        })
        .min()
        .unwrap_or(0);
    let sort_key = row_group.sorting_columns().map(|sorting| {
        sorting
            .iter()
            .map(|column| {
                let field = usize::try_from(column.column_idx)
                    .ok()
                    .and_then(|index| columns.get(index))
                    .map(|metadata| metadata.column_path().string())
                    .unwrap_or_else(|| format!("column#{}", column.column_idx));
                format!(
                    "{} {} NULLS {}",
                    field,
                    if column.descending { "DESC" } else { "ASC" },
                    if column.nulls_first { "FIRST" } else { "LAST" }
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    });

    RowGroup {
        ordinal,
        rows: nonnegative(row_group.num_rows()),
        columns: column_count,
        compressed_bytes: nonnegative(row_group.compressed_size()),
        uncompressed_bytes: nonnegative(row_group.total_byte_size()),
        offset: row_group
            .file_offset()
            .and_then(|value| u64::try_from(value).ok())
            .unwrap_or(inferred_offset),
        total_byte_size: nonnegative(row_group.total_byte_size()),
        index_coverage: coverage(indexed, column_count),
        bloom_coverage: coverage(bloom, column_count),
        sort_key,
    }
}

fn column_chunk_summary(
    row_group: usize,
    ordinal: usize,
    column: &datafusion::parquet::file::metadata::ColumnChunkMetaData,
    offset_index_loaded: bool,
) -> ColumnChunk {
    let statistics = column.statistics();
    let (min, max) = statistics.map(stat_min_max).unwrap_or_default();
    let descriptor = column.column_descr();
    let logical_type = if let Some(logical) = descriptor.logical_type_ref() {
        format!("{logical:?}")
    } else if descriptor.converted_type() != ConvertedType::NONE {
        format!("{:?}", descriptor.converted_type())
    } else {
        format!("{:?}", descriptor.physical_type())
    };
    ColumnChunk {
        row_group,
        ordinal,
        path: column.column_path().string(),
        physical_type: format!("{:?}", column.column_type()),
        logical_type,
        codec: format!("{:?}", column.compression()),
        encodings: column
            .encodings()
            .map(|value| format!("{value:?}"))
            .collect(),
        values: nonnegative(column.num_values()),
        null_count: statistics.and_then(Statistics::null_count_opt),
        compressed_bytes: nonnegative(column.compressed_size()),
        uncompressed_bytes: nonnegative(column.uncompressed_size()),
        data_offset: column.data_page_offset(),
        min,
        max,
        column_index: declared_availability(column.column_index_offset().is_some()),
        offset_index: index_availability(
            column.offset_index_offset().is_some(),
            offset_index_loaded,
        ),
        bloom_filter: declared_availability(column.bloom_filter_offset().is_some()),
    }
}

fn index_availability(present: bool, loaded: bool) -> &'static str {
    if loaded {
        "Loaded"
    } else {
        declared_availability(present)
    }
}

fn declared_availability(present: bool) -> &'static str {
    if present { "NotLoaded" } else { "NotPresent" }
}

fn stat_min_max(statistics: &Statistics) -> (String, String) {
    match statistics {
        Statistics::Boolean(values) => formatted_min_max(values),
        Statistics::Int32(values) => formatted_min_max(values),
        Statistics::Int64(values) => formatted_min_max(values),
        Statistics::Int96(values) => formatted_min_max(values),
        Statistics::Float(values) => formatted_min_max(values),
        Statistics::Double(values) => formatted_min_max(values),
        Statistics::ByteArray(values) => formatted_min_max(values),
        Statistics::FixedLenByteArray(values) => formatted_min_max(values),
    }
}

fn formatted_min_max<T: Debug>(values: &ValueStatistics<T>) -> (String, String) {
    let min = values
        .min_opt()
        .map(|value| truncate_chars(format!("{value:?}"), 256))
        .unwrap_or_default();
    let max = values
        .max_opt()
        .map(|value| truncate_chars(format!("{value:?}"), 256))
        .unwrap_or_default();
    (min, max)
}

fn ensure_unchanged(current: &ParquetSubject) -> CommandResult<()> {
    let metadata = current
        .path
        .metadata()
        .map_err(|error| format!("The selected file is no longer accessible: {error}"))?;
    let observed = file_stamp(&metadata)?;
    if observed != current.stamp {
        return Err(
            "The selected file changed after it was opened. Use Open Latest Revision before inspecting or running SQL."
                .to_string(),
        );
    }
    Ok(())
}

fn file_stamp(metadata: &std::fs::Metadata) -> CommandResult<FileStamp> {
    let modified = metadata
        .modified()
        .map_err(|error| format!("Could not read file modification time: {error}"))?;
    let modified_nanos = modified
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "File modification time is before the Unix epoch".to_string())?
        .as_nanos();
    Ok(FileStamp {
        bytes: metadata.len(),
        modified_nanos,
    })
}

fn read_footer_size(file: &mut File, file_bytes: u64) -> CommandResult<u64> {
    if file_bytes < 8 {
        return Err("The selected file is too short to contain a Parquet footer".to_string());
    }
    file.seek(SeekFrom::End(-8))
        .map_err(|error| format!("Could not seek to Parquet footer: {error}"))?;
    let mut tail = [0_u8; 8];
    file.read_exact(&mut tail)
        .map_err(|error| format!("Could not read Parquet footer: {error}"))?;
    let metadata_bytes = u32::from_le_bytes(tail[..4].try_into().expect("four-byte slice"));
    Ok(u64::from(metadata_bytes) + 8)
}

fn page_bounds(total: usize, offset: usize, requested_limit: usize) -> (usize, usize, usize) {
    let start = offset.min(total);
    let effective_limit = if requested_limit == 0 {
        DEFAULT_PAGE_SIZE
    } else {
        requested_limit.min(MAX_PAGE_SIZE)
    };
    let end = start.saturating_add(effective_limit).min(total);
    (start, end, effective_limit)
}

fn coverage(present: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        present as f64 / total as f64
    }
}

fn nonnegative(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn elapsed_millis(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn make_scoped_id(prefix: &str, sequence: u64) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{prefix}-{nanos:x}-{sequence:x}")
}

fn source_revision(path: &Path, stamp: FileStamp) -> String {
    let material = format!(
        "{}:{}:{}",
        path.display(),
        stamp.bytes,
        stamp.modified_nanos
    );
    format!("rev·{:016x}", fnv1a(material.as_bytes()))
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn truncate_chars(value: String, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value;
    }
    let mut output: String = value.chars().take(max_chars).collect();
    output.push('…');
    output
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            pick_local_workspace_root,
            list_workspace_entries,
            activate_workspace_entry,
            remove_workspace_root,
            pick_parquet,
            pick_paimon_table,
            open_latest_revision,
            close_inspection_session,
            get_row_groups,
            get_column_chunks,
            get_parquet_pages,
            preview_parquet_data,
            get_paimon_manifests,
            get_paimon_manifest_entries,
            preview_paimon_file_rows,
            open_paimon_data_file_as_target,
            run_query
        ])
        .run(tauri::generate_context!())
        .expect("error while running the Prisena prototype");
}

#[cfg(test)]
mod tests {
    use super::*;
    use datafusion::arrow::util::display::array_value_to_string;
    use datafusion::physical_plan::execute_stream;
    use futures::StreamExt;
    use serde_json::json;
    use tauri::ipc::{CallbackFn, InvokeBody};
    use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder, mock_context, noop_assets};
    use tauri::webview::InvokeRequest;
    use tauri::{WebviewUrl, WebviewWindowBuilder};

    fn parquet_fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test-data/prisena-demo.parquet")
    }

    async fn insert_fixture_session(state: &AppState) -> FileOverview {
        let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
        let current = load_parquet(parquet_fixture(), session_number)
            .expect("fixture should load into command state");
        insert_session(state, InspectionSession::Parquet(current)).await
    }

    #[test]
    fn inspects_real_parquet_metadata() {
        let current = load_parquet(parquet_fixture(), 1).expect("fixture should open");
        assert_eq!(current.overview.expect_parquet().row_count, 6_000);
        assert_eq!(current.overview.expect_parquet().row_group_count, 12);
        assert_eq!(current.overview.expect_parquet().leaf_column_count, 15);
        assert!(current.overview.expect_parquet().has_column_index);
        assert!(current.overview.expect_parquet().has_offset_index);
        assert!(current.overview.expect_parquet().has_bloom_filter);
        assert!(!current.overview.expect_parquet().schema.is_empty());

        let group = current.subject.metadata.row_group(0);
        let summary = row_group_summary(0, group);
        assert_eq!(summary.ordinal, 0);
        assert!(summary.rows > 0);
        assert!(summary.columns > 0);
        assert_eq!(
            summary.sort_key.as_deref(),
            Some("pickup_at ASC NULLS LAST")
        );

        let chunk = column_chunk_summary(0, 0, group.column(0), true);
        assert_eq!(chunk.row_group, 0);
        assert_eq!(chunk.ordinal, 0);
        assert!(!chunk.path.is_empty());

        let json = serde_json::to_value(current.overview.expect_parquet())
            .expect("overview should serialize");
        assert!(json.get("sourcePath").is_some());
        assert!(json.get("rowGroupCount").is_some());
        assert!(json.get("leafColumnCount").is_some());
    }

    #[test]
    fn paginates_wide_column_windows_without_truncation() {
        assert_eq!(page_bounds(257, 0, 100), (0, 100, 100));
        assert_eq!(page_bounds(257, 100, 100), (100, 200, 100));
        assert_eq!(page_bounds(257, 200, 100), (200, 257, 100));
        assert_eq!(page_bounds(257, 257, 100), (257, 257, 100));
    }

    #[test]
    fn exposes_dictionary_and_data_pages_as_the_deepest_parquet_level() {
        let current = load_parquet(parquet_fixture(), 3).expect("fixture should open");
        let page = parquet_inspection::get_parquet_pages(&current.subject, 0, 0, 0, 100)
            .expect("fixture pages should scan");
        let json = serde_json::to_value(page).expect("Page payload should serialize");
        let items = json["items"]
            .as_array()
            .expect("Page items should be an array");

        assert!(json["total"].as_u64().unwrap() >= 2);
        assert!(items.iter().any(|item| item["kind"] == "dictionary"));
        assert!(
            items
                .iter()
                .any(|item| { item["kind"] == "dataPageV1" || item["kind"] == "dataPageV2" })
        );
        assert!(items.iter().any(|item| item["previewAvailable"] == true));
        assert!(items[0].get("headerBytes").is_some());
        assert!(items[0].get("compressedBytes").is_some());
        assert!(items[0].get("uncompressedBytes").is_some());

        let dictionary = items
            .iter()
            .find(|item| item["kind"] == "dictionary")
            .and_then(|item| item["ordinal"].as_u64())
            .unwrap() as usize;
        let unavailable = parquet_inspection::preview_parquet_data(
            &current.subject,
            ParquetPreviewScope::Page {
                row_group: 0,
                column: 0,
                page: dictionary,
            },
            0,
            10,
        )
        .expect("Dictionary Page preview should return an explicit unavailable result");
        let unavailable = serde_json::to_value(unavailable).unwrap();
        assert_eq!(unavailable["kind"], "unavailable");
        assert_eq!(unavailable["code"], "pageNotData");
    }

    #[test]
    fn previews_a_data_page_with_independent_row_pagination() {
        let current = load_parquet(parquet_fixture(), 4).expect("fixture should open");
        let pages = parquet_inspection::get_parquet_pages(&current.subject, 0, 0, 0, 100)
            .expect("fixture pages should scan");
        let json = serde_json::to_value(pages).expect("Page payload should serialize");
        let page = json["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|page| page["previewAvailable"] == true)
            .and_then(|page| page["ordinal"].as_u64())
            .expect("fixture should expose a previewable data page") as usize;

        let first = parquet_inspection::preview_parquet_data(
            &current.subject,
            ParquetPreviewScope::Page {
                row_group: 0,
                column: 0,
                page,
            },
            0,
            7,
        )
        .expect("first Page window should load");
        let second = parquet_inspection::preview_parquet_data(
            &current.subject,
            ParquetPreviewScope::Page {
                row_group: 0,
                column: 0,
                page,
            },
            7,
            7,
        )
        .expect("second Page window should load");
        let first = serde_json::to_value(first).unwrap();
        let second = serde_json::to_value(second).unwrap();

        assert_eq!(first["kind"], "rows");
        assert_eq!(first["semantics"], "pageRows");
        assert_eq!(first["offset"], 0);
        assert_eq!(first["limit"], 7);
        assert_eq!(first["rows"].as_array().unwrap().len(), 7);
        assert_eq!(second["offset"], 7);
        assert_eq!(second["rows"].as_array().unwrap().len(), 7);
        assert_ne!(first["rows"], second["rows"]);
        assert_eq!(first["rowRangeSource"], "offsetIndex");
    }

    #[test]
    fn preview_scopes_validate_boundaries_and_clamp_collection_limits() {
        let current = load_parquet(parquet_fixture(), 5).expect("fixture should open");
        let preview = |scope, offset, limit| {
            serde_json::to_value(
                parquet_inspection::preview_parquet_data(&current.subject, scope, offset, limit)
                    .expect("preview should load"),
            )
            .unwrap()
        };

        let file = preview(ParquetPreviewScope::File, 5_995, 200);
        assert_eq!(file["total"], 6_000);
        assert_eq!(file["offset"], 5_995);
        assert_eq!(file["limit"], 100);
        assert_eq!(file["rows"].as_array().unwrap().len(), 5);
        assert_eq!(
            file["rowGroupOrdinals"],
            serde_json::json!([11, 11, 11, 11, 11])
        );

        let row_group_boundary = preview(ParquetPreviewScope::File, 495, 10);
        assert_eq!(
            row_group_boundary["rowGroupOrdinals"],
            serde_json::json!([0, 0, 0, 0, 0, 1, 1, 1, 1, 1])
        );

        let default_window = preview(ParquetPreviewScope::File, 0, 0);
        assert_eq!(default_window["limit"], 50);
        assert_eq!(default_window["rows"].as_array().unwrap().len(), 50);

        let field = preview(
            ParquetPreviewScope::SchemaField {
                field_path: "trip_id".to_string(),
            },
            0,
            3,
        );
        assert_eq!(field["capturedLeafColumns"], 1);
        assert_eq!(field["totalLeafColumns"], 1);
        assert_eq!(field["rows"].as_array().unwrap().len(), 3);

        let row_group = preview(ParquetPreviewScope::RowGroup { row_group: 11 }, 495, 20);
        assert_eq!(row_group["total"], 500);
        assert_eq!(row_group["rows"].as_array().unwrap().len(), 5);
        assert_eq!(
            row_group["rowGroupOrdinals"],
            serde_json::json!([11, 11, 11, 11, 11])
        );

        let column = preview(
            ParquetPreviewScope::ColumnChunk {
                row_group: 0,
                column: 0,
            },
            498,
            10,
        );
        assert_eq!(column["semantics"], "columnValues");
        assert_eq!(column["total"], 500);
        assert_eq!(column["rows"].as_array().unwrap().len(), 2);
        assert_eq!(column["rowGroupOrdinals"], serde_json::json!([0, 0]));

        let metadata_page =
            parquet_inspection::get_parquet_pages(&current.subject, 0, 0, 0, usize::MAX)
                .expect("Page metadata should load");
        assert_eq!(serde_json::to_value(metadata_page).unwrap()["limit"], 500);
        let default_metadata_page =
            parquet_inspection::get_parquet_pages(&current.subject, 0, 0, 0, 0)
                .expect("default Page metadata window should load");
        assert_eq!(
            serde_json::to_value(default_metadata_page).unwrap()["limit"],
            100
        );

        assert!(parquet_inspection::get_parquet_pages(&current.subject, 99, 0, 0, 10).is_err());
        assert!(parquet_inspection::get_parquet_pages(&current.subject, 0, 99, 0, 10).is_err());
        assert!(
            parquet_inspection::preview_parquet_data(
                &current.subject,
                ParquetPreviewScope::SchemaField {
                    field_path: "missing.field".to_string(),
                },
                0,
                10,
            )
            .is_err()
        );
        let oversized_field_path = "x".repeat(4_097);
        let oversized_field_error = parquet_inspection::preview_parquet_data(
            &current.subject,
            ParquetPreviewScope::SchemaField {
                field_path: oversized_field_path,
            },
            0,
            10,
        )
        .expect_err("oversized schema field paths should be rejected");
        assert!(oversized_field_error.contains("4096-character"));
        assert!(
            parquet_inspection::preview_parquet_data(
                &current.subject,
                ParquetPreviewScope::RowGroup { row_group: 99 },
                0,
                10,
            )
            .is_err()
        );
        assert!(
            parquet_inspection::preview_parquet_data(
                &current.subject,
                ParquetPreviewScope::ColumnChunk {
                    row_group: 0,
                    column: 99,
                },
                0,
                10,
            )
            .is_err()
        );
        assert!(
            parquet_inspection::preview_parquet_data(
                &current.subject,
                ParquetPreviewScope::Page {
                    row_group: 0,
                    column: 0,
                    page: 99_999,
                },
                0,
                10,
            )
            .is_err()
        );
    }

    #[tokio::test]
    async fn executes_real_datafusion_query_to_terminal_metrics() {
        let path = parquet_fixture();
        let expected_rows = load_parquet(path.clone(), 2)
            .expect("fixture metadata should open")
            .overview
            .expect_parquet()
            .row_count
            .to_string();
        let context = SessionContext::new();
        context
            .register_parquet(
                TABLE_NAME,
                path.to_str().expect("fixture path should be UTF-8"),
                ParquetReadOptions::default(),
            )
            .await
            .expect("fixture should register");

        let dataframe = context
            .sql("SELECT trip_id FROM data")
            .await
            .expect("query should plan");
        let physical = dataframe
            .create_physical_plan()
            .await
            .expect("physical plan should build");
        let mut stream =
            execute_stream(Arc::clone(&physical), context.task_ctx()).expect("query should start");
        let mut values = Vec::new();

        while let Some(batch) = stream.next().await {
            let batch = batch.expect("query batch should succeed");
            for row in 0..batch.num_rows() {
                values.push(
                    array_value_to_string(batch.column(0).as_ref(), row)
                        .expect("count should format"),
                );
            }
        }

        assert_eq!(values.len().to_string(), expected_rows);
        let metrics =
            datafusion::physical_plan::display::DisplayableExecutionPlan::with_full_metrics(
                physical.as_ref(),
            )
            .indent(true)
            .to_string();
        assert!(metrics.contains("DataSourceExec"));
        assert!(metrics.contains("output_rows"));
    }

    #[tokio::test]
    async fn read_only_sql_options_reject_mutating_statements() {
        let context = SessionContext::new();
        let options = SQLOptions::new()
            .with_allow_ddl(false)
            .with_allow_dml(false)
            .with_allow_statements(false);

        assert!(
            context
                .sql_with_options("CREATE TABLE forbidden (value INT)", options)
                .await
                .is_err()
        );
        assert!(
            context
                .sql_with_options("INSERT INTO forbidden VALUES (1)", options)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn run_query_facade_executes_loaded_fixture_with_bounded_results() {
        let state = AppState::default();
        let overview = insert_fixture_session(&state).await;

        let result = run_query_inner(
            &state,
            overview.session_id(),
            "  SELECT trip_id FROM data  ".to_string(),
            7,
        )
        .await
        .expect("command execution should complete");

        assert!(matches!(result.status, RunStatus::Completed));
        assert_eq!(result.sql, "SELECT trip_id FROM data");
        assert_eq!(result.total_rows, 6_000);
        assert!(result.total_batches > 0);
        assert_eq!(result.rows.len(), 7);
        assert!(result.batches.len() <= 64);

        let evidence =
            serde_json::to_value(&result.plan_evidence).expect("command evidence should serialize");
        assert_eq!(evidence["schemaVersion"], 1);
        assert_eq!(evidence["artifacts"].as_array().unwrap().len(), 4);
        assert_eq!(
            evidence["artifacts"][3]["executionBinding"],
            "sameExecutionInstance"
        );
    }

    #[tokio::test]
    async fn inspection_sessions_coexist_and_close_independently() {
        let state = AppState::default();
        let first = insert_fixture_session(&state).await;
        let second = insert_fixture_session(&state).await;

        assert_ne!(first.session_id(), second.session_id());
        assert_eq!(first.source_path(), second.source_path());
        assert_eq!(first.source_revision(), second.source_revision());
        assert_eq!(state.sessions.read().await.len(), 2);

        let latest = open_latest_revision_inner(&state, first.session_id())
            .await
            .expect("latest revision should open as another session");
        assert_ne!(latest.session_id(), first.session_id());
        assert_eq!(latest.source_path(), first.source_path());
        assert_eq!(latest.source_revision(), first.source_revision());
        assert_eq!(state.sessions.read().await.len(), 3);

        assert!(close_inspection_session_inner(&state, first.session_id()).await);
        assert!(!close_inspection_session_inner(&state, first.session_id()).await);
        assert!(
            inspection_session(&state, first.session_id())
                .await
                .is_err()
        );
        assert!(
            inspection_session(&state, second.session_id())
                .await
                .is_ok()
        );
        assert!(
            inspection_session(&state, latest.session_id())
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn tauri_ipc_commands_route_camel_case_payloads_to_independent_sessions() {
        let state = AppState::default();
        let first = insert_fixture_session(&state).await;
        let second = insert_fixture_session(&state).await;
        let first_session_id = first.session_id().to_string();
        let second_session_id = second.session_id().to_string();

        let app = mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![
                open_latest_revision,
                close_inspection_session,
                get_row_groups,
                get_column_chunks,
                get_parquet_pages,
                preview_parquet_data,
                run_query
            ])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("mock Tauri WebView should build");

        let request = |cmd: &str, body: serde_json::Value| InvokeRequest {
            cmd: cmd.to_string(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };

        let row_groups = get_ipc_response(
            &webview,
            request(
                "get_row_groups",
                json!({ "sessionId": first_session_id, "offset": 0, "limit": 2 }),
            ),
        )
        .expect("row-group command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("row-group response should deserialize");
        assert_eq!(row_groups["total"], 12);
        assert_eq!(row_groups["items"].as_array().unwrap().len(), 2);
        assert!(row_groups["items"][0].get("compressedBytes").is_some());
        assert!(row_groups["items"][0].get("compressed_bytes").is_none());

        let column_chunks = get_ipc_response(
            &webview,
            request(
                "get_column_chunks",
                json!({
                    "sessionId": second_session_id,
                    "rowGroup": 0,
                    "offset": 0,
                    "limit": 3
                }),
            ),
        )
        .expect("column-chunk command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("column-chunk response should deserialize");
        assert_eq!(column_chunks["total"], 15);
        assert_eq!(column_chunks["items"].as_array().unwrap().len(), 3);
        assert_eq!(column_chunks["rowGroup"], 0);
        assert!(column_chunks.get("row_group").is_none());
        assert!(column_chunks["items"][0].get("logicalType").is_some());
        assert!(column_chunks["items"][0].get("logical_type").is_none());
        assert_eq!(column_chunks["items"][0]["offsetIndex"], "Loaded");

        let pages = get_ipc_response(
            &webview,
            request(
                "get_parquet_pages",
                json!({
                    "sessionId": second_session_id,
                    "rowGroup": 0,
                    "column": 0,
                    "offset": 0,
                    "limit": 100
                }),
            ),
        )
        .expect("Page command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("Page response should deserialize");
        assert!(pages["total"].as_u64().unwrap() >= 2);
        let previewable_page = pages["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|page| page["previewAvailable"] == true)
            .and_then(|page| page["ordinal"].as_u64())
            .expect("fixture should expose a previewable data Page");

        let preview = get_ipc_response(
            &webview,
            request(
                "preview_parquet_data",
                json!({
                    "sessionId": second_session_id,
                    "scope": {
                        "kind": "page",
                        "rowGroup": 0,
                        "column": 0,
                        "page": previewable_page
                    },
                    "offset": 0,
                    "limit": 7
                }),
            ),
        )
        .expect("inline preview command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("inline preview response should deserialize");
        assert_eq!(preview["kind"], "rows");
        assert_eq!(preview["evidenceOrigin"], "native");
        assert_eq!(preview["semantics"], "pageRows");
        assert_eq!(preview["rows"].as_array().unwrap().len(), 7);
        assert!(preview.get("captured_leaf_columns").is_none());

        let result = get_ipc_response(
            &webview,
            request(
                "run_query",
                json!({
                    "sessionId": second_session_id,
                    "sql": "  SELECT trip_id FROM data  ",
                    "previewRows": 7
                }),
            ),
        )
        .expect("query command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("query response should deserialize");
        assert_eq!(result["status"], "completed");
        assert_eq!(result["sql"], "SELECT trip_id FROM data");
        assert_eq!(result["totalRows"], 6_000);
        assert_eq!(result["rows"].as_array().unwrap().len(), 7);
        assert!(result.get("total_rows").is_none());
        assert_eq!(result["planEvidence"]["schemaVersion"], 1);
        assert_eq!(
            result["planEvidence"]["artifacts"]
                .as_array()
                .unwrap()
                .len(),
            4
        );

        let latest = get_ipc_response(
            &webview,
            request(
                "open_latest_revision",
                json!({ "sessionId": second_session_id }),
            ),
        )
        .expect("latest-revision command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("latest-revision response should deserialize");
        let latest_session_id = latest["sessionId"]
            .as_str()
            .expect("latest revision should expose camelCase sessionId")
            .to_string();
        assert_ne!(latest_session_id, second_session_id);
        assert_eq!(latest["sourcePath"], second.source_path());
        assert_eq!(latest["sourceRevision"], second.source_revision());
        assert!(latest.get("session_id").is_none());
        assert!(latest.get("source_revision").is_none());

        let closed = get_ipc_response(
            &webview,
            request(
                "close_inspection_session",
                json!({ "sessionId": first_session_id }),
            ),
        )
        .expect("close command should succeed")
        .deserialize::<bool>()
        .expect("close response should deserialize");
        assert!(closed);
        let closed_again = get_ipc_response(
            &webview,
            request(
                "close_inspection_session",
                json!({ "sessionId": first_session_id }),
            ),
        )
        .expect("repeated close command should remain successful")
        .deserialize::<bool>()
        .expect("repeated close response should deserialize");
        assert!(!closed_again);

        let closed_session_error = get_ipc_response(
            &webview,
            request(
                "get_row_groups",
                json!({ "sessionId": first_session_id, "offset": 0, "limit": 1 }),
            ),
        )
        .expect_err("closed session should no longer be addressable");
        assert!(closed_session_error.to_string().contains("is not open"));

        for session_id in [&second_session_id, &latest_session_id] {
            let retained = get_ipc_response(
                &webview,
                request(
                    "get_row_groups",
                    json!({ "sessionId": session_id, "offset": 0, "limit": 1 }),
                ),
            )
            .expect("closing one session must not affect another")
            .deserialize::<serde_json::Value>()
            .expect("retained session response should deserialize");
            assert_eq!(retained["total"], 12);
        }
    }

    // ---------------------------------------------------------------------
    // Paimon table target
    // ---------------------------------------------------------------------

    fn paimon_fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../test-data/paimon")
            .join(name)
    }

    async fn open_fixture_table(name: &str) -> PaimonSession {
        open_paimon_table(paimon_fixture(name), 1)
            .await
            .unwrap_or_else(|error| panic!("fixture `{name}` should open: {error}"))
    }

    async fn insert_paimon_session(state: &AppState, name: &str) -> FileOverview {
        let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
        let session = open_paimon_table(paimon_fixture(name), session_number)
            .await
            .unwrap_or_else(|error| panic!("fixture `{name}` should open: {error}"));
        insert_session(state, InspectionSession::Paimon(Arc::new(session))).await
    }

    /// Rows as `id/name` pairs, so an expectation reads like the fixture's
    /// documented content rather than like a JSON dump.
    fn id_name_rows(result: &QueryResult) -> Vec<String> {
        result
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|value| match value {
                        Value::Null => "null".to_string(),
                        Value::String(text) => text.clone(),
                        other => other.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .collect()
    }

    fn copy_tree(source: &Path, destination: &Path) {
        std::fs::create_dir_all(destination).expect("fixture copy target should be creatable");
        for entry in std::fs::read_dir(source).expect("fixture should be readable") {
            let entry = entry.expect("fixture entry should be readable");
            let target = destination.join(entry.file_name());
            if entry.file_type().expect("file type should read").is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), target).expect("fixture file should copy");
            }
        }
    }

    /// A disposable copy of a tracked fixture, removed when the test ends.
    struct ScratchTable {
        path: PathBuf,
    }

    impl ScratchTable {
        fn of(fixture: &str, label: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "prisena-paimon-{label}-{}",
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            ));
            copy_tree(&paimon_fixture(fixture), &path);
            Self { path }
        }
    }

    impl Drop for ScratchTable {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    /// The serialized payload is the contract the frontend consumes, so the
    /// evidence assertions run through it rather than through private fields.
    fn overview_json(session: &PaimonSession) -> Value {
        serde_json::to_value(FileOverview::PaimonTable(Box::new(
            session.overview().clone(),
        )))
        .expect("Paimon overview should serialize")
    }

    /// `expect_err` needs `Debug` on the success type; these success types are
    /// deliberately opaque, so unwrap the error directly.
    fn expect_error<T>(result: CommandResult<T>, what: &str) -> String {
        match result {
            Ok(_) => panic!("{what}"),
            Err(error) => error,
        }
    }

    #[tokio::test]
    async fn opens_a_paimon_table_bound_to_its_latest_snapshot() {
        let session = open_fixture_table("append_only").await;
        assert!(session.queryable().is_ok());

        let json = overview_json(&session);
        assert_eq!(json["targetKind"], "paimonTable");
        assert_eq!(json["sourceRevision"], "main@snapshot-2·schema-0");
        assert_eq!(json["snapshotId"], 2);
        assert_eq!(json["schemaId"], 0);
        assert_eq!(json["commitKind"], "APPEND");
        assert_eq!(json["totalRecordCount"], 5);
        assert!(json["manifestCount"].as_u64().unwrap() > 0);
        assert!(json["dataFileCount"].as_u64().unwrap() > 0);
        assert!(
            json["snapshotJson"]
                .as_str()
                .unwrap()
                .contains("\"id\" : 2"),
            "the snapshot file's own text is the authoritative raw evidence"
        );
        assert!(json["schemaJson"].is_string());
        assert_eq!(json["containment"]["status"], "clean");
        assert_eq!(json["query"]["status"], "enabled");
        assert!(json.get("source_revision").is_none());
    }

    #[tokio::test]
    async fn a_directory_without_a_schema_file_is_not_a_paimon_table() {
        let not_a_table = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test-data");
        let error = expect_error(
            open_paimon_table(not_a_table, 1).await,
            "a plain directory should not open as a Paimon table",
        );
        assert!(error.contains("not a Paimon table"), "{error}");
    }

    #[tokio::test]
    async fn primary_key_tables_return_merged_rows_not_physical_rows() {
        let state = AppState::default();
        let overview = insert_paimon_session(&state, "pk_mor").await;

        let result = run_query_inner(
            &state,
            overview.session_id(),
            "SELECT id, name FROM data ORDER BY id".to_string(),
            50,
        )
        .await
        .expect("a primary-key table should query");

        assert_eq!(id_name_rows(&result), vec!["1/a1", "2/b2", "4/d1"]);
        assert_eq!(result.total_rows, 3);
    }

    #[tokio::test]
    async fn deletion_vector_tables_return_the_same_merged_rows() {
        let state = AppState::default();
        let overview = insert_paimon_session(&state, "pk_dv").await;

        let result = run_query_inner(
            &state,
            overview.session_id(),
            "SELECT id, name FROM data ORDER BY id".to_string(),
            50,
        )
        .await
        .expect("a deletion-vector table should query");

        assert_eq!(id_name_rows(&result), vec!["1/a1", "2/b2", "4/d1"]);
    }

    #[tokio::test]
    async fn schema_evolution_leaves_pre_alter_rows_null_in_the_added_column() {
        let state = AppState::default();
        let overview = insert_paimon_session(&state, "schema_evo").await;

        let result = run_query_inner(
            &state,
            overview.session_id(),
            "SELECT id, age FROM data ORDER BY id".to_string(),
            50,
        )
        .await
        .expect("a schema-evolved table should query");

        assert_eq!(result.total_rows, 3);
        assert!(
            result.rows.iter().any(|row| row[1] == Value::Null),
            "rows written before ADD COLUMNS should read back null"
        );
    }

    #[tokio::test]
    async fn an_orc_backed_table_queries_while_its_data_file_stays_undrillable() {
        let state = AppState::default();
        let overview = insert_paimon_session(&state, "orc_append").await;

        let result = run_query_inner(
            &state,
            overview.session_id(),
            "SELECT id FROM data".to_string(),
            50,
        )
        .await
        .expect("an ORC-backed table is queryable at the table level");
        assert_eq!(result.total_rows, 3);

        // The two capabilities sit on different axes and must not be collapsed.
        let session = paimon_session(&state, overview.session_id())
            .await
            .expect("session should be a Paimon table");
        let manifests = session.manifests_page(0, 100);
        let entries = manifest_entries_of(&session, &manifests);
        let json = serde_json::to_value(&entries).expect("entries should serialize");
        let drill_in = &json[0]["drillIn"];
        assert_eq!(drill_in["status"], "notImplemented");
        assert!(
            drill_in["reason"]
                .as_str()
                .unwrap()
                .contains("not implemented in this slice"),
            "ORC drill-in is a product cut, never an unsupported format: {drill_in}"
        );
    }

    fn manifest_entries_of(
        session: &PaimonSession,
        manifests: &PaimonManifestPage,
    ) -> Vec<serde_json::Value> {
        let page = serde_json::to_value(manifests).expect("manifests should serialize");
        for manifest in page["items"].as_array().expect("items should be an array") {
            if manifest["entryCount"].as_u64().unwrap_or(0) == 0 {
                continue;
            }
            let reference = manifest["reference"]
                .as_str()
                .expect("reference is a string");
            let entries = session
                .manifest_entries_page(reference, 0, 100)
                .expect("entries should page");
            let entries = serde_json::to_value(entries).expect("entries should serialize");
            let items = entries["items"].as_array().cloned().unwrap_or_default();
            if !items.is_empty() {
                return items;
            }
        }
        Vec::new()
    }

    #[tokio::test]
    async fn drilling_into_a_data_file_reuses_the_parquet_routes_unchanged() {
        let state = AppState::default();
        let overview = insert_paimon_session(&state, "append_only").await;
        let session = paimon_session(&state, overview.session_id())
            .await
            .expect("session should be a Paimon table");
        let manifests = session.manifests_page(0, 100);
        let entries = manifest_entries_of(&session, &manifests);

        let reference = entries
            .iter()
            .find_map(|entry| {
                entry["drillIn"]["fileReference"]
                    .as_str()
                    .map(str::to_string)
            })
            .expect("a Parquet data file should offer drill-in");

        let subject = parquet_subject(&state, overview.session_id(), Some(&reference))
            .await
            .expect("a walk-minted reference should resolve");
        assert!(subject.metadata.num_row_groups() >= 1);

        let preview =
            parquet_inspection::preview_physical_file_rows(&subject, 0, 5).expect("rows preview");
        let preview = serde_json::to_value(preview).expect("preview should serialize");
        assert_eq!(preview["kind"], "rows");
        // The label is what stops a reader from mistaking file rows for the
        // table's rows; it is not decoration.
        assert_eq!(preview["semantics"], "physicalFileRows");
    }

    #[tokio::test]
    async fn a_file_reference_the_walk_did_not_mint_is_rejected() {
        let state = AppState::default();
        let overview = insert_paimon_session(&state, "append_only").await;

        for forged in ["df-0000", "../../etc/passwd", "", "mf-0"] {
            let error = expect_error(
                parquet_subject(&state, overview.session_id(), Some(forged)).await,
                "only the validated walk may mint a file reference",
            );
            assert!(error.contains("validated walk"), "{forged}: {error}");
        }
    }

    #[tokio::test]
    async fn a_parquet_session_has_no_addressable_file_references() {
        let state = AppState::default();
        let overview = insert_fixture_session(&state).await;
        let error = expect_error(
            parquet_subject(&state, overview.session_id(), Some("df-0")).await,
            "a single-file session addresses no sub-files",
        );
        assert!(error.contains("no addressable file references"), "{error}");
    }

    #[tokio::test]
    async fn manifest_paging_clamps_to_the_shared_metadata_bounds() {
        let session = open_fixture_table("pk_dv").await;
        let page = |offset, limit| {
            serde_json::to_value(session.manifests_page(offset, limit)).expect("page serializes")
        };
        let total = page(0, 100)["total"].as_u64().expect("total is a number");
        assert!(
            total > 1,
            "the deletion-vector fixture has several manifests"
        );

        assert_eq!(page(0, 0)["limit"], DEFAULT_PAGE_SIZE);
        assert_eq!(page(0, usize::MAX)["limit"], MAX_PAGE_SIZE);

        let past_end = page(total as usize + 10, 5);
        assert_eq!(past_end["offset"], total);
        assert!(past_end["items"].as_array().unwrap().is_empty());

        assert!(
            session
                .manifest_entries_page("mf-does-not-exist", 0, 10)
                .is_err()
        );
    }

    #[tokio::test]
    async fn a_committed_snapshot_survives_a_writer_committing_a_newer_one() {
        let scratch = ScratchTable::of("append_only", "newer-snapshot");
        let session = open_paimon_table(scratch.path.clone(), 1)
            .await
            .expect("scratch table should open");
        assert_eq!(overview_json(&session)["snapshotId"], 2);

        // Another writer commits. Our snapshot file is untouched, so this
        // Session stays valid: that is the point of binding a commit identity
        // rather than a directory stamp.
        std::fs::write(scratch.path.join("snapshot").join("snapshot-3"), "{}")
            .expect("a newer snapshot should be writable");
        std::fs::write(scratch.path.join("snapshot").join("LATEST"), "3")
            .expect("the latest hint should be writable");

        assert!(session.ensure_snapshot_present().is_ok());
        assert!(session.queryable().is_ok());
    }

    #[tokio::test]
    async fn expiring_the_bound_snapshot_invalidates_the_session_and_names_why() {
        let scratch = ScratchTable::of("append_only", "expired-snapshot");
        let session = open_paimon_table(scratch.path.clone(), 1)
            .await
            .expect("scratch table should open");

        std::fs::remove_file(scratch.path.join("snapshot").join("snapshot-2"))
            .expect("the bound snapshot should be removable");

        let error = session
            .ensure_snapshot_present()
            .expect_err("an expired bound snapshot invalidates the session");
        assert!(error.contains("expired"), "{error}");
        assert!(error.contains("Open Latest Revision"), "{error}");
    }

    #[tokio::test]
    async fn a_run_records_the_revision_it_read_rather_than_borrowing_one() {
        let state = AppState::default();
        let overview = insert_paimon_session(&state, "append_only").await;

        let result = run_query_inner(
            &state,
            overview.session_id(),
            "SELECT id FROM data ORDER BY id".to_string(),
            10,
        )
        .await
        .expect("a clean table should query");

        // A Run Tab outlives its Session, so the snapshot and schema have to be
        // on the Run as numbers, not only inside the Revision label.
        let json = serde_json::to_value(&result).expect("the run serializes");
        let binding = &json["targetBinding"];
        assert_eq!(binding["targetKind"], "paimonTable");
        assert_eq!(binding["sourceRevision"], "main@snapshot-2·schema-0");
        assert_eq!(binding["branch"], "main");
        assert_eq!(binding["snapshotId"], 2);
        assert_eq!(binding["schemaId"], 0);
    }

    #[tokio::test]
    async fn dml_through_the_registered_paimon_provider_is_rejected() {
        let state = AppState::default();
        let overview = insert_paimon_session(&state, "append_only").await;

        // The provider implements `insert_into`. The statement policy is the
        // only thing between a query and that write path.
        for statement in [
            "INSERT INTO data VALUES (99, 'x')",
            "CREATE TABLE other (value INT)",
            "DROP TABLE data",
        ] {
            let error = expect_error(
                run_query_inner(&state, overview.session_id(), statement.to_string(), 5).await,
                "read-only policy should reject this statement",
            );
            assert!(
                error.contains("SQL planning failed"),
                "{statement}: {error}"
            );
        }
    }

    #[tokio::test]
    async fn open_latest_revision_rebinds_a_paimon_table_as_a_new_session() {
        let state = AppState::default();
        let first = insert_paimon_session(&state, "append_only").await;
        let latest = open_latest_revision_inner(&state, first.session_id())
            .await
            .expect("a Paimon session should re-resolve its latest snapshot");

        assert_ne!(latest.session_id(), first.session_id());
        assert_eq!(latest.source_path(), first.source_path());
        assert_eq!(latest.source_revision(), first.source_revision());
        assert_eq!(state.sessions.read().await.len(), 2);
    }

    #[tokio::test]
    async fn paimon_commands_are_refused_on_a_parquet_session() {
        let state = AppState::default();
        let overview = insert_fixture_session(&state).await;
        let error = expect_error(
            paimon_session(&state, overview.session_id()).await,
            "a Parquet session is not a Paimon table",
        );
        assert!(error.contains("not a Paimon table"), "{error}");
    }

    /// The containment gate is a release blocker, so its rejection paths are
    /// exercised against real tables rather than only asserted in prose.
    #[tokio::test]
    async fn a_table_naming_a_path_outside_itself_opens_but_cannot_be_queried() {
        for (fixture, scope, needle) in [
            (
                "adversarial_manifest_list",
                "manifestList",
                "../../../../../../../../etc/passwd",
            ),
            ("adversarial_manifest_name", "manifest", "../"),
            ("adversarial_data_file", "dataFile", "/etc/passwd"),
        ] {
            let session = open_fixture_table(fixture).await;
            let json = overview_json(&session);

            // Inspecting a damaged or hostile table is a purpose of the tool,
            // so the open succeeds and the structure degrades.
            assert_eq!(
                json["containment"]["status"], "rejected",
                "{fixture} should be rejected"
            );
            assert_eq!(json["query"]["status"], "disabled", "{fixture}");
            assert!(
                json["query"]["reason"]
                    .as_str()
                    .unwrap()
                    .contains("outside its own directory"),
                "{fixture}: {}",
                json["query"]["reason"]
            );

            let rejections = json["containment"]["rejections"]
                .as_array()
                .expect("rejections should be an array");
            assert!(
                !rejections.is_empty(),
                "{fixture} should list what it refused"
            );
            let matching = rejections
                .iter()
                .find(|rejection| rejection["scope"] == scope)
                .unwrap_or_else(|| panic!("{fixture} should reject at scope {scope}"));
            // The rejected path is shown verbatim: the reader needs to see what
            // the table actually asked for.
            assert!(
                matching["rejectedPath"].as_str().unwrap().contains(needle),
                "{fixture}: {}",
                matching["rejectedPath"]
            );

            // Excluding the offending files and querying the rest is never
            // offered, because that returns quietly wrong rows.
            let blocked = session
                .queryable()
                .expect_err("a containment violation withholds the whole table");
            assert!(
                blocked.contains("cannot be read as a whole"),
                "{fixture}: {blocked}"
            );
        }
    }

    #[tokio::test]
    async fn a_contained_violation_disables_the_run_rather_than_failing_one_query() {
        let state = AppState::default();
        let overview = insert_paimon_session(&state, "adversarial_data_file").await;

        let error = expect_error(
            run_query_inner(&state, overview.session_id(), "SELECT 1".to_string(), 5).await,
            "a containment-violating table must not execute SQL",
        );
        assert!(error.contains("cannot be read as a whole"), "{error}");
        // The reason names the table, not the statement: this is a property of
        // what was opened, known before any SQL was written.
        assert!(!error.contains("SQL planning failed"), "{error}");
    }

    #[tokio::test]
    async fn a_rejected_entry_offers_no_drill_in_reference() {
        let session = open_fixture_table("adversarial_data_file").await;
        let manifests = session.manifests_page(0, 100);
        let entries = manifest_entries_of(&session, &manifests);

        let rejected = entries
            .iter()
            .find(|entry| entry["drillIn"]["status"] == "rejected")
            .expect("the patched entry should report a rejected drill-in");
        assert!(rejected["drillIn"].get("fileReference").is_none());
        assert!(
            entries
                .iter()
                .all(|entry| entry["drillIn"]["status"] != "available"
                    || entry["fileName"].as_str().unwrap().starts_with("data-")),
            "only plain data-file names may reach an available drill-in"
        );
    }

    #[tokio::test]
    async fn paimon_commands_round_trip_camel_case_payloads_over_ipc() {
        let state = AppState::default();
        let overview = insert_paimon_session(&state, "pk_dv").await;
        let session_id = overview.session_id().to_string();

        let app = mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![
                get_paimon_manifests,
                get_paimon_manifest_entries,
                preview_paimon_file_rows,
                open_paimon_data_file_as_target,
                get_row_groups,
                run_query
            ])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("mock Tauri WebView should build");

        let request = |cmd: &str, body: serde_json::Value| InvokeRequest {
            cmd: cmd.to_string(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        let call = |cmd: &str, body: serde_json::Value| {
            get_ipc_response(&webview, request(cmd, body))
                .unwrap_or_else(|error| panic!("{cmd} should succeed: {error}"))
                .deserialize::<serde_json::Value>()
                .unwrap_or_else(|error| panic!("{cmd} should deserialize: {error}"))
        };

        let manifests = call(
            "get_paimon_manifests",
            json!({ "sessionId": session_id, "offset": 0, "limit": 100 }),
        );
        assert!(manifests["total"].as_u64().unwrap() > 0);
        assert!(manifests["items"][0].get("fileName").is_some());
        assert!(manifests["items"][0].get("file_name").is_none());

        // Find a manifest that actually records entries, then a Parquet data
        // file inside it that the validated walk authorized.
        let mut file_reference = None;
        for manifest in manifests["items"].as_array().unwrap() {
            let entries = call(
                "get_paimon_manifest_entries",
                json!({
                    "sessionId": session_id,
                    "manifest": manifest["reference"],
                    "offset": 0,
                    "limit": 100
                }),
            );
            assert_eq!(entries["manifest"], manifest["reference"]);
            if let Some(reference) = entries["items"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|entry| entry["drillIn"]["fileReference"].as_str())
            {
                file_reference = Some(reference.to_string());
                break;
            }
        }
        let file_reference = file_reference.expect("a Parquet data file should offer drill-in");

        let rows = call(
            "preview_paimon_file_rows",
            json!({
                "sessionId": session_id,
                "fileReference": file_reference,
                "offset": 0,
                "limit": 5
            }),
        );
        assert_eq!(rows["kind"], "rows");
        assert_eq!(rows["semantics"], "physicalFileRows");
        let columns: Vec<String> = rows["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|column| column["name"].as_str().unwrap().to_string())
            .collect();
        // Physical File Rows show the file's own columns, system columns
        // included. Hiding them would be hiding evidence; the label is what
        // stops them being read as the table's rows.
        assert!(
            columns.iter().any(|name| name.starts_with('_')),
            "a primary-key data file carries Paimon system columns: {columns:?}"
        );

        // The same Parquet structure command serves the nested data file.
        let nested = call(
            "get_row_groups",
            json!({
                "sessionId": session_id,
                "fileReference": file_reference,
                "offset": 0,
                "limit": 10
            }),
        );
        assert!(nested["total"].as_u64().unwrap() >= 1);

        let standalone = call(
            "open_paimon_data_file_as_target",
            json!({ "sessionId": session_id, "fileReference": file_reference }),
        );
        assert_eq!(standalone["targetKind"], "parquetFile");
        assert_ne!(standalone["sessionId"], serde_json::json!(session_id));

        // Query returns the table's merged rows, which the physical file rows
        // above deliberately do not.
        let result = call(
            "run_query",
            json!({
                "sessionId": session_id,
                "sql": "SELECT id, name FROM data ORDER BY id",
                "previewRows": 50
            }),
        );
        assert_eq!(result["status"], "completed");
        assert_eq!(result["totalRows"], 3);
    }

    #[tokio::test]
    async fn the_deletion_vector_fixture_reports_its_manifests() {
        let state = AppState::default();
        let overview = insert_paimon_session(&state, "pk_dv").await;
        let session = paimon_session(&state, overview.session_id())
            .await
            .expect("session should be a Paimon table");

        let page = serde_json::to_value(session.manifests_page(0, 100))
            .expect("manifests should serialize");
        let items = page["items"].as_array().expect("items is an array");
        assert!(
            !items.is_empty(),
            "pk_dv references manifests; an empty page would read as a table that has none"
        );
        // The deletion-vector fixture is the one that also carries an index
        // manifest, so its roles are the widest of the fixture set.
        let roles: Vec<&str> = items
            .iter()
            .map(|item| item["role"].as_str().unwrap())
            .collect();
        assert!(
            roles.contains(&"base") || roles.contains(&"delta"),
            "{roles:?}"
        );
        assert!(
            roles.contains(&"index"),
            "pk_dv has an index manifest: {roles:?}"
        );

        let overview_json = overview_json(&session);
        assert_eq!(
            overview_json["manifestCount"].as_u64().unwrap() as usize,
            items.len()
        );
        assert!(overview_json["indexFileCount"].as_u64().unwrap() > 0);
    }
}
