use std::fs::OpenOptions;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use prisena_core::hudi_table::{
    HudiPageKind, HudiPageRequest, HudiQueryAvailability, HudiRetainedRawRequest,
};
use prisena_core::parquet_inspection::{ParquetPreviewScope, RowGroupPage};
use prisena_core::workspace_root::WorkspaceActivationMode;
use prisena_core::{FileOverview, Workbench};
use prisena_hudi::HudiPageItem;
use tempfile::TempDir;
use zip::ZipArchive;

fn fixture_archive(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/hudi")
        .join(format!("{name}.zip.fixture"))
}

fn materialize_fixture(name: &str) -> (TempDir, PathBuf) {
    let temp = tempfile::tempdir().expect("temporary Hudi fixture root");
    let table = temp.path().join("table");
    std::fs::create_dir(&table).expect("table directory");
    let bytes = std::fs::read(fixture_archive(name)).expect("official Hudi fixture archive");
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("fixture zip");
    let prefix = format!("{name}/");
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).expect("fixture entry");
        if entry.is_dir() || !entry.name().starts_with(&prefix) {
            continue;
        }
        let relative = &entry.name()[prefix.len()..];
        if relative.is_empty() {
            continue;
        }
        let destination = table.join(relative);
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent).expect("fixture parent");
        }
        let mut payload = Vec::new();
        entry.read_to_end(&mut payload).expect("fixture payload");
        std::fs::write(destination, payload).expect("fixture write");
    }
    (temp, table)
}

fn hudi_overview(overview: FileOverview) -> prisena_core::HudiFileOverview {
    match overview {
        FileOverview::HudiTable { overview, .. } => *overview,
        _ => panic!("expected Hudi overview"),
    }
}

#[tokio::test]
async fn cow_open_pages_leaf_preview_run_binding_member_and_dml_are_exact() {
    let (_temp, table) = materialize_fixture("v6_nonpartitioned");
    let state = Workbench::default();
    let opened = hudi_overview(
        prisena_core::open_hudi_table_directory(&state, table.clone())
            .await
            .expect("COW Open"),
    );
    assert_eq!(opened.format.table_contract.table_type, "COPY_ON_WRITE");
    assert!(matches!(
        opened.format.query,
        HudiQueryAvailability::Available {
            exact_instant: true,
            mor_execution: false,
            ..
        }
    ));
    let root = prisena_core::get_hudi_revision_account(&state, opened.session_id.clone())
        .await
        .expect("Hudi root");
    assert_eq!(root.bound_instant, opened.format.bound_instant);
    assert!(root.resource_account.agrees);

    let page = prisena_core::get_hudi_account_page(
        &state,
        opened.session_id.clone(),
        HudiPageRequest {
            kind: HudiPageKind::ActiveBaseFiles,
            parent_ref: None,
            offset: 0,
            limit: 10,
        },
    )
    .await
    .expect("active base page");
    let file_reference = match &page.items[0] {
        HudiPageItem::ActiveBaseFile(member) => member.file_ref.clone(),
        _ => panic!("expected active base member"),
    };
    let row_groups: RowGroupPage = prisena_core::get_row_groups(
        &state,
        opened.session_id.clone(),
        Some(file_reference.clone()),
        0,
        10,
    )
    .await
    .expect("Hudi base Row Groups");
    assert!(!row_groups.items.is_empty());
    let preview = prisena_core::preview_parquet_data(
        &state,
        opened.session_id.clone(),
        Some(file_reference.clone()),
        ParquetPreviewScope::File,
        0,
        2,
    )
    .await
    .expect("Hudi physical base preview");
    assert!(
        serde_json::to_value(preview).unwrap()["rows"]
            .as_array()
            .unwrap()
            .len()
            <= 2
    );

    let raw_page = prisena_core::get_hudi_account_page(
        &state,
        opened.session_id.clone(),
        HudiPageRequest {
            kind: HudiPageKind::RawValues,
            parent_ref: None,
            offset: 0,
            limit: 1,
        },
    )
    .await
    .expect("raw page");
    let raw_ref = match &raw_page.items[0] {
        HudiPageItem::RawValue(value) => value.value_ref.clone(),
        _ => panic!("expected raw value"),
    };
    let raw = prisena_core::get_hudi_retained_raw(
        &state,
        opened.session_id.clone(),
        HudiRetainedRawRequest {
            value_ref: raw_ref,
            offset: 0,
            length: 64,
        },
    )
    .await
    .expect("retained raw window");
    assert!(!raw.utf8.is_empty());

    let run = prisena_core::run_query(
        &state,
        &opened.session_id,
        r#"SELECT id, name FROM data WHERE id IN (1, 4) ORDER BY id"#.to_owned(),
        10,
    )
    .await
    .expect("COW Query");
    let run = serde_json::to_value(run).expect("Run wire");
    assert_eq!(run["targetBinding"]["targetKind"], "hudiTable");
    assert_eq!(
        run["targetBinding"]["requestedTime"],
        root.bound_instant.requested_time
    );
    assert_eq!(run["rows"].as_array().unwrap().len(), 2);
    assert!(
        prisena_core::run_query(
            &state,
            &opened.session_id,
            "INSERT INTO data VALUES (1)".to_owned(),
            10,
        )
        .await
        .is_err()
    );

    let independent =
        prepared_member_open(&state, opened.session_id.clone(), file_reference.clone())
            .await
            .expect("independent Hudi base target");
    let independent_session_id = independent.session_id().to_owned();
    assert!(matches!(independent, FileOverview::ParquetFile { .. }));
    assert!(prisena_core::close_inspection_session(&state, &opened.session_id).await);
    assert!(
        prisena_core::get_row_groups(&state, opened.session_id, Some(file_reference), 0, 10,)
            .await
            .is_err()
    );
    assert!(
        prisena_core::preview_parquet_data(
            &state,
            independent_session_id,
            None,
            ParquetPreviewScope::File,
            0,
            1,
        )
        .await
        .is_ok()
    );
}

#[tokio::test]
async fn admitted_mor_queries_match_independent_fixture_truth() {
    let cases = [
        (
            "v6_trips_8i1u",
            "SELECT rider, fare FROM data WHERE city='san_francisco' AND rider='rider-D'",
            serde_json::json!([["rider-D", "25.0"]]),
        ),
        (
            "v6_trips_8i3d",
            "SELECT rider FROM data WHERE city='san_francisco' ORDER BY rider",
            serde_json::json!([["rider-E"]]),
        ),
        (
            "v6_nonpartitioned_rollback",
            r#"SELECT id, name, "isActive" FROM data ORDER BY id"#,
            serde_json::json!([
                ["1", "Alice", "true"],
                ["2", "Bob", "true"],
                ["3", "Carol", "true"]
            ]),
        ),
        (
            "table_log_only",
            "SELECT key, level FROM data WHERE severity >= 1 ORDER BY key",
            serde_json::json!([["k1", "UPD"], ["k2", "WARN"]]),
        ),
        (
            "table_log_compaction",
            "SELECT key, level, severity, round FROM data ORDER BY key",
            serde_json::json!([
                ["k1", "U1", "1", "2"],
                ["k2", "U2", "2", "3"],
                ["k3", "ERROR", "99", "4"]
            ]),
        ),
    ];
    for (fixture, sql, expected) in cases {
        let (_temp, table) = materialize_fixture(fixture);
        let state = Workbench::default();
        let opened = hudi_overview(
            prisena_core::open_hudi_table_directory(&state, table)
                .await
                .unwrap_or_else(|error| panic!("{fixture} Open failed: {error}")),
        );
        assert!(matches!(
            opened.format.query,
            HudiQueryAvailability::Available {
                mor_execution: true,
                ..
            }
        ));
        let run = prisena_core::run_query(&state, &opened.session_id, sql.to_owned(), 20)
            .await
            .unwrap_or_else(|error| panic!("{fixture} Query failed: {error}"));
        assert_eq!(
            serde_json::to_value(run).unwrap()["rows"],
            expected,
            "{fixture}"
        );
    }
}

#[tokio::test]
async fn v8_v9_open_and_source_drift_open_latest_close_are_typed() {
    for fixture in ["v8_nonpartitioned", "v9_txns_nonpart_nometa"] {
        let (_temp, table) = materialize_fixture(fixture);
        let state = Workbench::default();
        let opened = hudi_overview(
            prisena_core::open_hudi_table_directory(&state, table.clone())
                .await
                .expect("versioned Hudi Open"),
        );
        assert!(matches!(
            opened.format.table_contract.table_version.as_str(),
            "8" | "9"
        ));
        let latest = hudi_overview(
            prisena_core::open_latest_revision(&state, &opened.session_id)
                .await
                .expect("Hudi Open Latest"),
        );
        assert_eq!(latest.source_revision, opened.source_revision);
        assert!(prisena_core::close_inspection_session(&state, &opened.session_id).await);
        assert!(
            prisena_core::get_hudi_revision_account(&state, opened.session_id)
                .await
                .is_err()
        );
    }

    let (_temp, table) = materialize_fixture("v6_nonpartitioned");
    let state = Workbench::default();
    let opened = hudi_overview(
        prisena_core::open_hudi_table_directory(&state, table.clone())
            .await
            .expect("drift fixture Open"),
    );
    let active = opened
        .format
        .sections
        .iter()
        .find(|section| section.kind == HudiPageKind::ActiveBaseFiles);
    assert!(active.is_some());
    let page = prisena_core::get_hudi_account_page(
        &state,
        opened.session_id.clone(),
        HudiPageRequest {
            kind: HudiPageKind::ActiveBaseFiles,
            parent_ref: None,
            offset: 0,
            limit: 1,
        },
    )
    .await
    .unwrap();
    let relative = match &page.items[0] {
        HudiPageItem::ActiveBaseFile(member) => member.relative_path.clone(),
        _ => unreachable!(),
    };
    let mut file = OpenOptions::new()
        .append(true)
        .open(table.join(relative))
        .expect("active base mutation");
    file.write_all(b"drift").expect("drift bytes");
    assert!(
        prisena_core::run_query(
            &state,
            &opened.session_id,
            "SELECT * FROM data".to_owned(),
            10,
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn workspace_recognizes_and_activates_hudi_without_path_from_the_caller() {
    let (temp, _table) = materialize_fixture("v6_nonpartitioned");
    let state = Workbench::default();
    let selected = prisena_core::open_local_workspace_root(&state, temp.path().to_path_buf())
        .await
        .expect("Workspace root");
    let root_id = selected.root().unwrap().root_id.clone();
    let page = prisena_core::list_workspace_entries(&state, root_id.clone(), None, None, Some(20))
        .await
        .expect("Workspace page");
    let page = serde_json::to_value(page).unwrap();
    let generation = page["generation"].as_u64().unwrap();
    let entry_id = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == "table")
        .unwrap()["entryId"]
        .as_str()
        .unwrap()
        .to_owned();
    let recognized =
        prisena_core::recognize_workspace_entries(&state, root_id.clone(), generation, Some(20))
            .await
            .expect("Workspace recognition");
    let recognized = serde_json::to_value(recognized).unwrap();
    let hudi = recognized["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["entryId"] == entry_id)
        .unwrap();
    assert_eq!(hudi["recognition"]["status"], "candidate");
    assert_eq!(hudi["recognition"]["targetKind"], "hudi");
    let activation = prisena_core::activate_workspace_entry(
        &state,
        root_id,
        entry_id,
        WorkspaceActivationMode::Fresh,
    )
    .await
    .expect("Workspace Hudi activation");
    let activation = serde_json::to_value(activation).unwrap();
    assert_eq!(activation["kind"], "opened");
    assert_eq!(activation["overview"]["targetKind"], "hudiTable");
}

#[tokio::test]
async fn unsupported_v8_mor_query_is_typed_and_consumes_no_run_identity() {
    let (_temp, table) = materialize_fixture("v8_nonpartitioned");
    let properties = table.join(".hoodie/hoodie.properties");
    let text = std::fs::read_to_string(&properties).unwrap();
    std::fs::write(
        &properties,
        text.replace(
            "hoodie.table.type=COPY_ON_WRITE",
            "hoodie.table.type=MERGE_ON_READ",
        ),
    )
    .unwrap();
    let state = Workbench::default();
    let unsupported = hudi_overview(
        prisena_core::open_hudi_table_directory(&state, table)
            .await
            .expect("V8 MOR structure Open"),
    );
    assert!(matches!(
        unsupported.format.query,
        HudiQueryAvailability::Disabled { ref code, .. }
            if code == "hudiV8MorQueryUnsupported"
    ));
    assert!(
        prisena_core::run_query(
            &state,
            &unsupported.session_id,
            "SELECT * FROM data".to_owned(),
            10,
        )
        .await
        .is_err()
    );

    let (_temp, cow) = materialize_fixture("v6_nonpartitioned");
    let cow = hudi_overview(
        prisena_core::open_hudi_table_directory(&state, cow)
            .await
            .expect("queryable COW Open"),
    );
    let run = prisena_core::run_query(
        &state,
        &cow.session_id,
        "SELECT count(*) FROM data".to_owned(),
        10,
    )
    .await
    .expect("first successful Run");
    let run_id = serde_json::to_value(run).unwrap()["runId"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        run_id.ends_with("-1"),
        "disabled Query consumed a Run identity: {run_id}"
    );
}

#[tokio::test]
async fn inferred_custom_merge_with_active_logs_is_typed_and_consumes_no_run_identity() {
    let (_temp, table) = materialize_fixture("v6_trips_8i1u");
    let properties = table.join(".hoodie/hoodie.properties");
    let text = std::fs::read_to_string(&properties).unwrap();
    let retained = text
        .lines()
        .filter(|line| {
            ![
                "hoodie.record.merge.mode=",
                "hoodie.compaction.payload.class=",
                "hoodie.datasource.write.payload.class=",
                "hoodie.table.legacy.payload.class=",
                "hoodie.record.merge.strategy.id=",
                "hoodie.compaction.record.merger.strategy=",
            ]
            .iter()
            .any(|prefix| line.starts_with(prefix))
        })
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(
        &properties,
        format!("{retained}\nhoodie.datasource.write.payload.class=example.CustomRecordPayload\n"),
    )
    .unwrap();

    let state = Workbench::default();
    let unsupported = hudi_overview(
        prisena_core::open_hudi_table_directory(&state, table)
            .await
            .expect("inferred-CUSTOM Hudi structure Open"),
    );
    assert_eq!(unsupported.format.table_contract.record_merge_mode, None);
    assert!(matches!(
        unsupported.format.query,
        HudiQueryAvailability::Disabled { ref code, .. }
            if code == "hudiRecordMergeModeUnsupported"
    ));
    assert!(
        prisena_core::run_query(
            &state,
            &unsupported.session_id,
            "SELECT * FROM data".to_owned(),
            10,
        )
        .await
        .is_err()
    );

    let (_temp, cow) = materialize_fixture("v6_nonpartitioned");
    let cow = hudi_overview(
        prisena_core::open_hudi_table_directory(&state, cow)
            .await
            .expect("queryable COW Open"),
    );
    let run = prisena_core::run_query(
        &state,
        &cow.session_id,
        "SELECT count(*) FROM data".to_owned(),
        10,
    )
    .await
    .expect("first successful Run");
    let run_id = serde_json::to_value(run).unwrap()["runId"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        run_id.ends_with("-1"),
        "inferred-CUSTOM disabled Query consumed a Run identity: {run_id}"
    );
}

#[test]
fn fixture_paths_are_contained() {
    assert!(Path::new(&fixture_archive("v6_nonpartitioned")).is_file());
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
