//! PROTOTYPE ONLY.
//!
//! This backend answers one question: can a small Tauri shell expose real
//! Parquet structure and fully executed DataFusion plans without moving large
//! Arrow state into the webview? It deliberately keeps all inspection sessions
//! in memory.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use datafusion::prelude::{ParquetReadOptions, SQLOptions, SessionContext};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::{Mutex, RwLock};

const TABLE_NAME: &str = "data";

pub mod workspace_root;

/// Compatibility namespaces expose only shell-facing evidence types. The
/// kernel no longer re-exports each leaf module's whole interface; a narrower
/// Rust consumer can depend on the corresponding crate directly.
pub mod model {
    pub use prisena_model::{CommandResult, FileStamp};
}

pub mod paimon_table {
    pub use prisena_paimon::{PaimonManifestEntryPage, PaimonManifestPage, PaimonOverview};
}

pub mod parquet_inspection {
    pub use prisena_parquet::{
        ColumnChunkPage, ParquetDataPreview, ParquetOverview, ParquetPageDetail, ParquetPagePage,
        ParquetPreviewScope, RowGroupPage,
    };
}

pub mod execution_run {
    pub use prisena_query::{ArrowBatchSummary, PlanEvidence, ResultColumn};
}

pub use prisena_model::CommandResult;
use prisena_model::{FileStamp, elapsed_millis, file_stamp, make_scoped_id, source_revision};
use prisena_paimon::{
    PaimonManifestEntryPage, PaimonManifestPage, PaimonOverview, PaimonSession, open_paimon_table,
};
use prisena_parquet::{
    ColumnChunkPage, ParquetDataPreview, ParquetOverview, ParquetPageDetail, ParquetPagePage,
    ParquetPreviewScope, ParquetSubject, RowGroupPage, ensure_unchanged, inspect_parquet_file,
};
use prisena_query::{ArrowBatchSummary, PlanEvidence, ResultColumn};

use workspace_root::{
    PickLocalWorkspaceRootResponse, WorkspaceActivationMode, WorkspaceEntryActivation,
    WorkspaceEntryPage,
};

#[derive(Default)]
pub struct Workbench {
    sessions: RwLock<BTreeMap<String, InspectionSession>>,
    workspace_roots: RwLock<workspace_root::WorkspaceRootRegistry>,
    run_gate: Mutex<()>,
    session_sequence: AtomicU64,
    run_sequence: AtomicU64,
}

/// Adopt one already-authorized local directory as the open Workspace Root.
///
/// Choosing the directory is the shell's job — a native picker in the Tauri
/// app — because only the shell can obtain the user's authorization. The
/// kernel validates and registers whatever path that produced, so no frontend
/// can widen discovery by handing over an arbitrary string without going
/// through the same validation.
pub async fn open_local_workspace_root(
    state: &Workbench,
    path: PathBuf,
) -> CommandResult<PickLocalWorkspaceRootResponse> {
    let prepared =
        tokio::task::spawn_blocking(move || workspace_root::prepare_local_workspace_root(path))
            .await
            .map_err(|error| format!("Workspace Root picker worker failed: {error}"))??;

    let (path, display_name) = prepared;
    let root =
        workspace_root::register_local_workspace_root(&state.workspace_roots, path, display_name)
            .await?;
    Ok(PickLocalWorkspaceRootResponse::selected(root))
}

pub async fn list_workspace_entries(
    state: &Workbench,
    root_id: String,
    parent_entry_id: Option<String>,
    cursor: Option<String>,
    limit: Option<usize>,
) -> CommandResult<WorkspaceEntryPage> {
    workspace_root::list_workspace_entries_inner(
        state,
        &root_id,
        parent_entry_id.as_deref(),
        cursor.as_deref(),
        limit,
    )
    .await
}

pub async fn activate_workspace_entry(
    state: &Workbench,
    root_id: String,
    entry_id: String,
    mode: WorkspaceActivationMode,
) -> CommandResult<WorkspaceEntryActivation> {
    workspace_root::activate_workspace_entry_inner(state, &root_id, &entry_id, mode).await
}

pub async fn remove_workspace_root(state: &Workbench, root_id: String) -> CommandResult<bool> {
    Ok(workspace_root::remove_workspace_root_inner(&state.workspace_roots, &root_id).await)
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

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenFileResponse {
    canceled: bool,
    overview: Option<FileOverview>,
}

impl OpenFileResponse {
    /// The user dismissed the shell's picker, so no Session was created.
    pub fn canceled() -> Self {
        Self {
            canceled: true,
            overview: None,
        }
    }

    pub fn opened(overview: FileOverview) -> Self {
        Self {
            canceled: false,
            overview: Some(overview),
        }
    }
}

/// Discriminated by target kind rather than widened with optional fields, so no
/// consumer has to decide which fields are meaningful for the target in front of
/// it (ADR-0026).
#[derive(Clone, Serialize)]
#[serde(tag = "targetKind", rename_all = "camelCase")]
pub enum FileOverview {
    ParquetFile(Box<ParquetOverview>),
    PaimonTable(Box<PaimonOverview>),
}

impl FileOverview {
    pub fn session_id(&self) -> &str {
        match self {
            Self::ParquetFile(overview) => &overview.session_id,
            Self::PaimonTable(overview) => &overview.session_id,
        }
    }

    /// The canonical path this Session opened.
    pub fn source_path(&self) -> &str {
        match self {
            Self::ParquetFile(overview) => &overview.source_path,
            Self::PaimonTable(overview) => &overview.source_path,
        }
    }

    pub fn source_revision(&self) -> &str {
        match self {
            Self::ParquetFile(overview) => &overview.source_revision,
            Self::PaimonTable(overview) => &overview.source_revision,
        }
    }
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
pub enum RunTargetBinding {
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
pub struct QueryResult {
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
pub enum RunStatus {
    Completed,
}

/// Open one already-authorized local Parquet file as a new Inspection Session.
pub async fn open_parquet_file(state: &Workbench, path: PathBuf) -> CommandResult<FileOverview> {
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let current = tokio::task::spawn_blocking(move || load_parquet(path, session_number))
        .await
        .map_err(|error| format!("Parquet inspection worker failed: {error}"))??;

    Ok(insert_session(state, InspectionSession::Parquet(current)).await)
}

/// The picker entry point. `activate_workspace_entry` in `workspace_root.rs`
/// is the other: it opens a table candidate the Explorer's own discovery
/// already classified (ADR-0021's amendment).
/// Open one already-authorized local Paimon table directory, binding its
/// latest `main`-branch snapshot as a new Inspection Session.
pub async fn open_paimon_table_directory(
    state: &Workbench,
    path: PathBuf,
) -> CommandResult<FileOverview> {
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let session = open_paimon_table(path, session_number).await?;
    Ok(insert_session(state, InspectionSession::Paimon(Arc::new(session))).await)
}

pub async fn open_latest_revision(
    state: &Workbench,
    session_id: &str,
) -> CommandResult<FileOverview> {
    // Refresh reads the source again on purpose. The originating session can
    // represent an older revision and remains available until it is closed.
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let opened = match inspection_session(state, session_id).await? {
        InspectionSession::Parquet(session) => {
            let path = session.subject.path().to_path_buf();
            let reloaded = tokio::task::spawn_blocking(move || load_parquet(path, session_number))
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

pub async fn close_inspection_session(state: &Workbench, session_id: &str) -> bool {
    state.sessions.write().await.remove(session_id).is_some()
}

pub async fn get_row_groups(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<RowGroupPage> {
    let current = parquet_subject(state, &session_id, file_reference.as_deref()).await?;
    prisena_parquet::get_row_groups(&current, offset, limit)
}

pub async fn get_column_chunks(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    row_group: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<ColumnChunkPage> {
    let current = parquet_subject(state, &session_id, file_reference.as_deref()).await?;
    prisena_parquet::get_column_chunks(&current, row_group, offset, limit)
}

pub async fn get_parquet_pages(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    row_group: usize,
    column: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<ParquetPagePage> {
    let current = parquet_subject(state, &session_id, file_reference.as_deref()).await?;
    tokio::task::spawn_blocking(move || {
        prisena_parquet::get_parquet_pages(&current, row_group, column, offset, limit)
    })
    .await
    .map_err(|error| format!("Parquet Page inspection worker failed: {error}"))?
}

/// Inspect one already-addressed physical Page without accepting a path or
/// byte range from the WebView. The Parquet module resolves the structural
/// ordinals against the revision-bound subject and bounds every returned
/// payload sample.
pub async fn get_parquet_page_detail(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    row_group: usize,
    column: usize,
    page: usize,
) -> CommandResult<ParquetPageDetail> {
    let current = parquet_subject(state, &session_id, file_reference.as_deref()).await?;
    tokio::task::spawn_blocking(move || {
        prisena_parquet::inspect_parquet_page_detail(&current, row_group, column, page)
    })
    .await
    .map_err(|error| format!("Parquet Page detail worker failed: {error}"))?
}

pub async fn preview_parquet_data(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    scope: ParquetPreviewScope,
    offset: usize,
    limit: usize,
) -> CommandResult<ParquetDataPreview> {
    let current = parquet_subject(state, &session_id, file_reference.as_deref()).await?;
    let through_reference = file_reference.is_some();
    tokio::task::spawn_blocking(move || {
        if through_reference {
            prisena_parquet::preview_referenced_parquet_data(&current, scope, offset, limit)
        } else {
            prisena_parquet::preview_parquet_data(&current, scope, offset, limit)
        }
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
pub async fn open_paimon_data_file_as_target(
    state: &Workbench,
    session_id: String,
    file_reference: String,
) -> CommandResult<FileOverview> {
    let subject = parquet_subject(state, &session_id, Some(&file_reference)).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let path = subject.path().to_path_buf();
    let opened = tokio::task::spawn_blocking(move || load_parquet(path, session_number))
        .await
        .map_err(|error| format!("Parquet inspection worker failed: {error}"))??;
    Ok(insert_session(state, InspectionSession::Parquet(opened)).await)
}

pub async fn get_paimon_manifests(
    state: &Workbench,
    session_id: String,
    offset: usize,
    limit: usize,
) -> CommandResult<PaimonManifestPage> {
    let session = paimon_session(state, &session_id).await?;
    session.ensure_snapshot_present()?;
    Ok(session.manifests_page(offset, limit))
}

pub async fn get_paimon_manifest_entries(
    state: &Workbench,
    session_id: String,
    manifest: String,
    offset: usize,
    limit: usize,
) -> CommandResult<PaimonManifestEntryPage> {
    let session = paimon_session(state, &session_id).await?;
    session.ensure_snapshot_present()?;
    session.manifest_entries_page(&manifest, offset, limit)
}

/// Physical File Rows for one data file, addressed by File Reference.
pub async fn preview_paimon_file_rows(
    state: &Workbench,
    session_id: String,
    file_reference: String,
    offset: usize,
    limit: usize,
) -> CommandResult<ParquetDataPreview> {
    let current = parquet_subject(state, &session_id, Some(&file_reference)).await?;
    tokio::task::spawn_blocking(move || {
        prisena_parquet::preview_referenced_parquet_data(
            &current,
            ParquetPreviewScope::File,
            offset,
            limit,
        )
    })
    .await
    .map_err(|error| format!("Paimon file row preview worker failed: {error}"))?
}

pub async fn run_query(
    state: &Workbench,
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
                .path()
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
        prisena_query::execute_datafusion_run(&context, dataframe, &run_id, preview_rows).await?;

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

async fn insert_session(state: &Workbench, session: InspectionSession) -> FileOverview {
    let overview = session.overview();
    state
        .sessions
        .write()
        .await
        .insert(session.session_id().to_string(), session);
    overview
}

async fn inspection_session(
    state: &Workbench,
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

async fn paimon_session(state: &Workbench, session_id: &str) -> CommandResult<Arc<PaimonSession>> {
    match inspection_session(state, session_id).await? {
        InspectionSession::Paimon(session) => Ok(session),
        InspectionSession::Parquet(_) => Err(format!(
            "Inspection session `{session_id}` is not a Paimon table"
        )),
    }
}

async fn parquet_subject(
    state: &Workbench,
    session_id: &str,
    file_reference: Option<&str>,
) -> CommandResult<ParquetSubject> {
    inspection_session(state, session_id)
        .await?
        .parquet_subject(file_reference)
}

fn load_parquet(path: PathBuf, session_number: u64) -> CommandResult<ParquetSession> {
    let (subject, overview) = inspect_parquet_file(&path, session_number)?;
    Ok(ParquetSession {
        subject,
        overview: FileOverview::ParquetFile(Box::new(overview)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_model::{DEFAULT_PAGE_SIZE, MAX_PAGE_SIZE};
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn parquet_fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet")
    }

    async fn insert_fixture_session(state: &Workbench) -> FileOverview {
        let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
        let current = load_parquet(parquet_fixture(), session_number)
            .expect("fixture should load into command state");
        insert_session(state, InspectionSession::Parquet(current)).await
    }

    #[tokio::test]
    async fn run_query_rejects_ddl_dml_and_non_query_statements() {
        let state = Workbench::default();
        let overview = insert_fixture_session(&state).await;

        for statement in [
            "CREATE TABLE forbidden (value INT)",
            "INSERT INTO data VALUES (1)",
            "SET datafusion.execution.batch_size = 1",
        ] {
            let error = run_query(&state, overview.session_id(), statement.to_string(), 5)
                .await
                .err()
                .unwrap_or_else(|| panic!("run_query should reject `{statement}`"));
            assert!(
                error.contains("SQL planning failed"),
                "{statement}: {error}"
            );
        }
    }

    #[tokio::test]
    async fn run_query_facade_executes_loaded_fixture_with_bounded_results() {
        let state = Workbench::default();
        let overview = insert_fixture_session(&state).await;

        let result = run_query(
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
        let state = Workbench::default();
        let first = insert_fixture_session(&state).await;
        let second = insert_fixture_session(&state).await;

        assert_ne!(first.session_id(), second.session_id());
        assert_eq!(first.source_path(), second.source_path());
        assert_eq!(first.source_revision(), second.source_revision());
        assert_eq!(state.sessions.read().await.len(), 2);

        let latest = open_latest_revision(&state, first.session_id())
            .await
            .expect("latest revision should open as another session");
        assert_ne!(latest.session_id(), first.session_id());
        assert_eq!(latest.source_path(), first.source_path());
        assert_eq!(latest.source_revision(), first.source_revision());
        assert_eq!(state.sessions.read().await.len(), 3);

        assert!(close_inspection_session(&state, first.session_id()).await);
        assert!(!close_inspection_session(&state, first.session_id()).await);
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

    // ---------------------------------------------------------------------
    // Paimon table target
    // ---------------------------------------------------------------------

    fn paimon_fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/paimon")
            .join(name)
    }

    async fn open_fixture_table(name: &str) -> PaimonSession {
        open_paimon_table(paimon_fixture(name), 1)
            .await
            .unwrap_or_else(|error| panic!("fixture `{name}` should open: {error}"))
    }

    async fn insert_paimon_session(state: &Workbench, name: &str) -> FileOverview {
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
        let not_a_table = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data");
        let error = expect_error(
            open_paimon_table(not_a_table, 1).await,
            "a plain directory should not open as a Paimon table",
        );
        assert!(error.contains("not a Paimon table"), "{error}");
    }

    #[tokio::test]
    async fn primary_key_tables_return_merged_rows_not_physical_rows() {
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "pk_mor").await;

        let result = run_query(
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
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "pk_dv").await;

        let result = run_query(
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
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "schema_evo").await;

        let result = run_query(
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
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "orc_append").await;

        let result = run_query(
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
        let state = Workbench::default();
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
        let groups = prisena_parquet::get_row_groups(&subject, 0, 1)
            .expect("the referenced Parquet file should expose Row Groups");
        assert!(groups.total >= 1);

        let preview = prisena_parquet::preview_referenced_parquet_data(
            &subject,
            ParquetPreviewScope::File,
            0,
            5,
        )
        .expect("rows preview");
        let preview = serde_json::to_value(preview).expect("preview should serialize");
        assert_eq!(preview["kind"], "rows");
        // The label is what stops a reader from mistaking file rows for the
        // table's rows; it is not decoration.
        assert_eq!(preview["semantics"], "physicalFileRows");
    }

    #[tokio::test]
    async fn a_file_reference_the_walk_did_not_mint_is_rejected() {
        let state = Workbench::default();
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
        let state = Workbench::default();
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
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "append_only").await;

        let result = run_query(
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
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "append_only").await;

        // The provider implements `insert_into`. The statement policy is the
        // only thing between a query and that write path.
        for statement in [
            "INSERT INTO data VALUES (99, 'x')",
            "CREATE TABLE other (value INT)",
            "DROP TABLE data",
        ] {
            let error = expect_error(
                run_query(&state, overview.session_id(), statement.to_string(), 5).await,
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
        let state = Workbench::default();
        let first = insert_paimon_session(&state, "append_only").await;
        let latest = open_latest_revision(&state, first.session_id())
            .await
            .expect("a Paimon session should re-resolve its latest snapshot");

        assert_ne!(latest.session_id(), first.session_id());
        assert_eq!(latest.source_path(), first.source_path());
        assert_eq!(latest.source_revision(), first.source_revision());
        assert_eq!(state.sessions.read().await.len(), 2);
    }

    #[tokio::test]
    async fn paimon_commands_are_refused_on_a_parquet_session() {
        let state = Workbench::default();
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
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "adversarial_data_file").await;

        let error = expect_error(
            run_query(&state, overview.session_id(), "SELECT 1".to_string(), 5).await,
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
    async fn the_deletion_vector_fixture_reports_its_manifests() {
        let state = Workbench::default();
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
