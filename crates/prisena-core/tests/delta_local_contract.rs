use std::fs;
use std::path::{Path, PathBuf};

use prisena_core::Workbench;
use prisena_core::delta_table::{DeltaAccountPageRequest, DeltaRetainedRawRequest};
use prisena_core::parquet_inspection::ParquetPreviewScope;
use prisena_core::workspace_root::WorkspaceActivationMode;
use prisena_delta::{DeltaPageItem, DeltaPageKind};
use tempfile::TempDir;

const DV_FIXTURE: &str = "table-with-dv-small";
const MAPPING_FIXTURE: &str = "table_with_column_mapping";
const CDF_FIXTURE: &str = "simple_table_with_cdc";

fn fixture_source(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/delta")
        .join(name)
}

fn copy_fixture(name: &str) -> TempDir {
    let temp = tempfile::tempdir().expect("temporary Delta fixture");
    copy_directory(&fixture_source(name), temp.path());
    temp
}

fn copy_directory(source: &Path, destination: &Path) {
    for entry in fs::read_dir(source).expect("fixture directory") {
        let entry = entry.expect("fixture entry");
        let target = destination.join(entry.file_name());
        if entry.file_type().expect("fixture type").is_dir() {
            fs::create_dir(&target).expect("create fixture directory");
            copy_directory(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copy fixture object");
        }
    }
}

#[tokio::test]
async fn exact_delta_session_pages_leaf_preview_run_latest_and_drift_are_bound() {
    let fixture = copy_fixture(DV_FIXTURE);
    let state = Workbench::default();
    let overview = prisena_core::open_delta_table_directory(&state, fixture.path().to_path_buf())
        .await
        .expect("Delta current Open");
    let session_id = overview.session_id().to_owned();
    let wire = serde_json::to_value(&overview).expect("Delta overview wire");
    assert_eq!(wire["targetKind"], "deltaTable");
    assert_eq!(wire["boundVersion"]["version"], "1");
    assert_eq!(wire["capabilities"]["query"], "available");
    assert!(wire.get("tableRoot").is_none());

    let root = prisena_core::get_delta_revision_account(&state, session_id.clone())
        .await
        .expect("Delta revision root");
    let active = prisena_core::get_delta_account_page(
        &state,
        session_id.clone(),
        DeltaAccountPageRequest {
            parent_ref: root.sections.active_files.clone(),
            cursor: None,
            offset: None,
            limit: 100,
        },
    )
    .await
    .expect("Delta active files");
    assert_eq!(active.kind, DeltaPageKind::ActiveFiles);
    let file_reference = active
        .items
        .iter()
        .find_map(|item| match item {
            DeltaPageItem::ActiveFile(file) => Some(file.file_reference.clone()),
            _ => None,
        })
        .expect("active Parquet File Reference");
    assert!(
        prisena_core::get_delta_account_page(
            &state,
            session_id.clone(),
            DeltaAccountPageRequest {
                parent_ref: "forged-parent".to_owned(),
                cursor: None,
                offset: None,
                limit: 1,
            },
        )
        .await
        .is_err()
    );
    let artifacts = prisena_core::get_delta_account_page(
        &state,
        session_id.clone(),
        DeltaAccountPageRequest {
            parent_ref: root.sections.log_artifacts.clone(),
            cursor: None,
            offset: None,
            limit: 100,
        },
    )
    .await
    .expect("Delta log artifacts");
    let artifact_ref = artifacts
        .items
        .iter()
        .find_map(|item| match item {
            DeltaPageItem::LogArtifact(artifact) => Some(artifact.reference.clone()),
            _ => None,
        })
        .expect("retained raw artifact");
    let raw = prisena_core::get_delta_retained_raw(
        &state,
        session_id.clone(),
        DeltaRetainedRawRequest {
            artifact_ref,
            offset: 0,
            length: 128,
        },
    )
    .await
    .expect("bounded retained raw window");
    assert_eq!(raw.offset.as_str(), "0");
    assert!(!raw.data_base64.is_empty());
    let row_groups = prisena_core::get_row_groups(
        &state,
        session_id.clone(),
        Some(file_reference.clone()),
        0,
        10,
    )
    .await
    .expect("Delta Parquet leaf structure");
    assert!(row_groups.total > 0);
    prisena_core::preview_parquet_data(
        &state,
        session_id.clone(),
        Some(file_reference.clone()),
        ParquetPreviewScope::File,
        0,
        4,
    )
    .await
    .expect("Delta Parquet leaf Preview");

    let run = prisena_core::run_query(
        &state,
        &session_id,
        "SELECT SUM(value) AS total FROM data".to_owned(),
        10,
    )
    .await
    .expect("Delta DV query");
    let run = serde_json::to_value(run).expect("Delta Run wire");
    assert_eq!(run["rows"][0][0], "36");
    assert_eq!(run["targetBinding"]["targetKind"], "deltaTable");
    assert_eq!(run["targetBinding"]["version"], "1");
    assert_eq!(
        run["targetBinding"]["logFingerprint"],
        wire["boundVersion"]["logFingerprint"]
    );
    let dml_error = match prisena_core::run_query(
        &state,
        &session_id,
        "DELETE FROM data WHERE value = 1".to_owned(),
        10,
    )
    .await
    {
        Ok(_) => panic!("Delta DML must publish no Run"),
        Err(error) => error,
    };
    assert!(
        dml_error.contains("DML") || dml_error.contains("not supported"),
        "unexpected DML error: {dml_error}"
    );

    let independent = prepared_member_open(&state, session_id.clone(), file_reference)
        .await
        .expect("Delta member independent Target");
    assert_eq!(
        serde_json::to_value(independent).unwrap()["targetKind"],
        "parquetFile"
    );

    fs::write(
        fixture.path().join("_delta_log/00000000000000000001.json"),
        format!(
            "{}\n",
            fs::read_to_string(fixture.path().join("_delta_log/00000000000000000001.json"))
                .unwrap()
        ),
    )
    .unwrap();
    let stale_log_error = match prisena_core::run_query(
        &state,
        &session_id,
        "SELECT SUM(value) FROM data".to_owned(),
        10,
    )
    .await
    {
        Ok(_) => panic!("stale Delta log must publish no Run"),
        Err(error) => error,
    };
    assert!(stale_log_error.contains("changed after the Delta provider inventory was frozen"));
    let latest = prisena_core::open_latest_revision(&state, &session_id)
        .await
        .expect("Open Latest after valid log revision drift");
    let latest_session_id = latest.session_id().to_owned();
    assert_ne!(latest_session_id, session_id);
    let data_path = fixture
        .path()
        .join("part-00000-fae5310a-a37d-4e51-827b-c3d5516560ca-c000.snappy.parquet");
    let mut changed = fs::read(&data_path).unwrap();
    changed.push(0);
    fs::write(data_path, changed).unwrap();
    let stale_data_error = match prisena_core::run_query(
        &state,
        &latest_session_id,
        "SELECT SUM(value) FROM data".to_owned(),
        10,
    )
    .await
    {
        Ok(_) => panic!("stale Delta data must publish no Run"),
        Err(error) => error,
    };
    assert!(stale_data_error.contains("changed after the Delta provider inventory was frozen"));
    assert!(prisena_core::close_inspection_session(&state, &session_id).await);
    assert!(prisena_core::close_inspection_session(&state, &latest_session_id).await);
}

#[tokio::test]
async fn name_mapping_query_and_workspace_delta_recognition_use_native_authority() {
    let workspace = tempfile::tempdir().expect("temporary Workspace");
    let table = workspace.path().join("mapped_delta");
    fs::create_dir(&table).unwrap();
    copy_directory(&fixture_source(MAPPING_FIXTURE), &table);
    let state = Workbench::default();
    let root = prisena_core::open_local_workspace_root(&state, workspace.path().to_path_buf())
        .await
        .expect("native Workspace Root");
    let root_wire = serde_json::to_value(root).unwrap();
    let root_id = root_wire["root"]["rootId"].as_str().unwrap().to_owned();
    let page = prisena_core::list_workspace_entries(&state, root_id.clone(), None, None, Some(100))
        .await
        .unwrap();
    let page_wire = serde_json::to_value(page).unwrap();
    let generation = page_wire["generation"].as_u64().unwrap();
    let entry_id = page_wire["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == "mapped_delta")
        .unwrap()["entryId"]
        .as_str()
        .unwrap()
        .to_owned();
    let recognition =
        prisena_core::recognize_workspace_entries(&state, root_id.clone(), generation, Some(100))
            .await
            .unwrap();
    let recognition = serde_json::to_value(recognition).unwrap();
    assert!(recognition["items"].as_array().unwrap().iter().any(|item| {
        item["entryId"] == entry_id && item["recognition"]["targetKind"] == "delta"
    }));
    let activated = prisena_core::activate_workspace_entry(
        &state,
        root_id,
        entry_id,
        WorkspaceActivationMode::Fresh,
    )
    .await
    .expect("opaque Delta activation");
    let activated = serde_json::to_value(activated).unwrap();
    assert_eq!(activated["kind"], "opened");
    assert_eq!(activated["overview"]["targetKind"], "deltaTable");
    let session_id = activated["overview"]["sessionId"].as_str().unwrap();
    let run = prisena_core::run_query(
        &state,
        session_id,
        r#"SELECT COUNT(*) FROM data WHERE "Company Very Short" = 'BME'"#.to_owned(),
        10,
    )
    .await
    .expect("Delta name mapping query");
    assert_eq!(serde_json::to_value(run).unwrap()["rows"][0][0], "1");
}

#[tokio::test]
async fn cdf_delta_session_publishes_and_resolves_its_cdf_parquet_child() {
    let fixture = copy_fixture(CDF_FIXTURE);
    let state = Workbench::default();
    let overview = prisena_core::open_delta_table_directory(&state, fixture.path().to_path_buf())
        .await
        .expect("official CDF Delta Session must publish");
    let session_id = overview.session_id().to_owned();
    let root = prisena_core::get_delta_revision_account(&state, session_id.clone())
        .await
        .expect("published CDF Delta revision account");
    let actions = prisena_core::get_delta_account_page(
        &state,
        session_id.clone(),
        DeltaAccountPageRequest {
            parent_ref: root.sections.action_occurrences,
            cursor: None,
            offset: None,
            limit: 100,
        },
    )
    .await
    .expect("retained CDF action occurrences");
    let cdf_reference = actions
        .items
        .iter()
        .find_map(|item| match item {
            DeltaPageItem::ActionOccurrence(action)
                if action.kind == prisena_delta::DeltaActionKind::AddCdcFile =>
            {
                action.logical_file_reference.clone()
            }
            _ => None,
        })
        .expect("CDF action must carry a revision-scoped File Reference");

    let row_groups = prisena_core::get_row_groups(
        &state,
        session_id.clone(),
        Some(cdf_reference.clone()),
        0,
        10,
    )
    .await
    .expect("CDF File Reference must resolve to its captured Parquet child");
    assert!(row_groups.total > 0);
    let independent = prepared_member_open(&state, session_id.clone(), cdf_reference)
        .await
        .expect("CDF member must resolve through the public independent-Target seam");
    let independent_session_id = independent.session_id().to_owned();
    assert_eq!(
        serde_json::to_value(independent).unwrap()["targetKind"],
        "parquetFile"
    );
    assert!(prisena_core::close_inspection_session(&state, &session_id).await);
    assert!(prisena_core::close_inspection_session(&state, &independent_session_id).await);
}

async fn prepared_member_open(
    state: &prisena_core::Workbench,
    session_id: String,
    reference: String,
) -> prisena_core::CommandResult<prisena_core::FileOverview> {
    let prepared = prisena_core::prepare_member_open(state, &session_id, &reference).await?;
    let request = prisena_core::new_open_request(state, None)?;
    prisena_core::open_prepared_member(state, prepared, request, None).await
}
