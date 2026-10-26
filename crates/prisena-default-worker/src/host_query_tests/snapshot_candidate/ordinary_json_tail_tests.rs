//! Actual ordinary wrapper/current Job over genuine V0..V2 replay. Physical
//! values/Row Groups supply the independent oracle; Add Stats deliberately lie.
//! This is test-support invocation, not declared production Rows or total-C.
use super::*;
use prisena_model::document::{Block, OpenDocumentResultV1, Page, Value as DocumentValue};

fn write_log(root: &Path, version: u64, actions: &[serde_json::Value]) {
    std::fs::write(
        root.join(format!("_delta_log/{version:020}.json")),
        actions
            .iter()
            .map(|value| value.to_string() + "\n")
            .collect::<String>(),
    )
    .unwrap();
}
fn prepared(source: &Source) -> (std::path::PathBuf, Vec<serde_json::Value>) {
    let root = multi_fixture(source);
    let all = serde_json::Deserializer::from_slice(
        &std::fs::read(root.join("_delta_log/00000000000000000000.json")).unwrap(),
    )
    .into_iter::<serde_json::Value>()
    .map(Result::unwrap)
    .collect::<Vec<_>>();
    let mut initial = all[..2].to_vec();
    initial.push(all[2].clone());
    write_log(&root, 0, &initial);
    (root, all)
}
fn append_one(root: &Path, all: &[serde_json::Value], both: bool) {
    let mut metadata = all[1].clone();
    metadata["metaData"]["name"] = json!("current metadata from Version1");
    let mut actions = vec![all[3].clone(), metadata];
    if both {
        actions.push(all[4].clone());
    }
    write_log(root, 1, &actions);
}
fn append_remove(root: &Path) {
    write_log(
        root,
        2,
        &[json!({"remove":{"path":CASES[0].encoded,"dataChange":true}})],
    );
}
fn fact<'a>(page: &'a Page, label: &str) -> &'a DocumentValue {
    page.blocks
        .iter()
        .filter_map(|block| match block {
            Block::KeyValues { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .find(|row| row.label == label)
        .map(|row| &row.value)
        .unwrap()
}
fn checked_open(
    hosted: &HostedPlugin,
    root: &Path,
    request: &str,
    version: u64,
    active: usize,
) -> (String, OpenDocumentResultV1) {
    let (session, bytes) = open_table(hosted, root, request, b"{}").unwrap();
    let document: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    document.validate().unwrap();
    let landing = &document.document.pages[0];
    assert_eq!(
        fact(landing, "Selected version"),
        &DocumentValue::count(version)
    );
    assert_eq!(
        fact(landing, "JSON commits"),
        &DocumentValue::count(version + 1)
    );
    assert_eq!(
        fact(landing, "Active files"),
        &DocumentValue::count(active as u64)
    );
    if version != 0 {
        assert!(
            serde_json::to_string(&document)
                .unwrap()
                .contains("current metadata from Version1")
        );
    }
    (session, document)
}
fn aggregate(hosted: &HostedPlugin, session: &str, selected: &[usize]) {
    let claimed = claim_ordinary_query_with_settings(
        hosted,
        ordinary_query_probe::FUNCTION,
        session,
        "SELECT COUNT(*) AS n, SUM(value) AS total FROM data",
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(rows(&batches), 1);
    let batch = &batches[0];
    assert_eq!(
        batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        selected.iter().map(|&n| CASES[n].rows as i64).sum::<i64>()
    );
    assert_eq!(
        batch
            .column(1)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        selected
            .iter()
            .map(|&n| expected_sum(&CASES[n]))
            .sum::<i64>()
    );
    drop(batches);
    drop(claimed);
}
fn window(hosted: &HostedPlugin, session: &str, selected: &[usize]) {
    let claimed = claim_ordinary_query_with_settings(
        hosted,
        ordinary_query_probe::FUNCTION,
        session,
        "SELECT value FROM data ORDER BY value LIMIT 11 OFFSET 35",
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    let actual = batches
        .iter()
        .flat_map(|batch| {
            batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .values()
                .iter()
                .copied()
        })
        .collect::<Vec<_>>();
    let mut expected = selected
        .iter()
        .flat_map(|&n| CASES[n].first..CASES[n].first + CASES[n].rows as i64)
        .collect::<Vec<_>>();
    expected.sort_unstable();
    assert_eq!(
        actual,
        expected.into_iter().skip(35).take(11).collect::<Vec<_>>()
    );
    drop(batches);
    drop(claimed);
}
fn release(hosted: &HostedPlugin, session: &str) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
}
fn drained(root: &Path) {
    for case in &CASES {
        wait_source_closed(&root.join(case.name));
    }
    for version in 0..3 {
        wait_source_closed(&root.join(format!("_delta_log/{version:020}.json")));
    }
}
#[test]
fn actual_delta_versions_add_remove_keep_each_selected_snapshot_and_current_metadata() {
    if !exact_child(
        concat!(
            module_path!(),
            "::actual_delta_versions_add_remove_keep_each_selected_snapshot_and_current_metadata"
        ),
        "PRISENA_DELTA_JSON_VERSIONS_CHILD",
    ) {
        return;
    }
    let source = Source::new();
    let (root, all) = prepared(&source);
    let (hosted, jobs) = multi_host(&root);
    let (v0, _) = checked_open(&hosted, &root, "real-version-zero", 0, 1);
    aggregate(&hosted, &v0, &[0]);
    window(&hosted, &v0, &[0]);
    append_one(&root, &all, false);
    let (v1, _) = checked_open(&hosted, &root, "real-version-one", 1, 2);
    aggregate(&hosted, &v1, &[0, 1]);
    window(&hosted, &v1, &[0, 1]);
    aggregate(&hosted, &v0, &[0]); // new discovery is not a different fixed Version
    append_remove(&root);
    let (v2, _) = checked_open(&hosted, &root, "real-version-two", 2, 1);
    aggregate(&hosted, &v2, &[1]);
    window(&hosted, &v2, &[1]);
    aggregate(&hosted, &v1, &[0, 1]);
    aggregate(&hosted, &v2, &[1]);
    release(&hosted, &v0);
    release(&hosted, &v1);
    wait_source_closed(&root.join(CASES[0].name));
    assert_eq!(source_descriptor_count::<8>(&root.join(CASES[1].name)), 1);
    assert_eq!(source_descriptor_count::<8>(&root.join(CASES[2].name)), 0);
    std::fs::remove_file(root.join(CASES[0].name)).unwrap();
    aggregate(&hosted, &v2, &[1]); // removed data member supplies no source authority
    // These predicates remain genuine engine residuals, never core pruning.
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &v2,
        "SELECT COUNT(*) AS n FROM data WHERE region = 'west'",
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        0
    );
    drop(batches);
    drop(claimed);
    assert_jobs_released(&jobs);
    release(&hosted, &v2);
    drained(&root);
    assert!(hosted.connection.is_live());
}
#[test]
fn every_required_json_log_and_final_active_file_change_refuses_until_new_open() {
    if !exact_child(
        concat!(
            module_path!(),
            "::every_required_json_log_and_final_active_file_change_refuses_until_new_open"
        ),
        "PRISENA_DELTA_JSON_REQUIRED_CHANGED_CHILD",
    ) {
        return;
    }
    for changed in 0..5 {
        let source = Source::new();
        let (root, all) = prepared(&source);
        append_one(&root, &all, true);
        append_remove(&root);
        std::fs::remove_file(root.join(CASES[0].name)).unwrap();
        let (hosted, jobs) = multi_host(&root);
        let (session, before_document) = checked_open(&hosted, &root, "required-version-two", 2, 2);
        aggregate(&hosted, &session, &[1, 2]);
        window(&hosted, &session, &[1, 2]);
        let path = if changed < 3 {
            root.join(format!("_delta_log/{changed:020}.json"))
        } else {
            root.join(CASES[changed - 2].name)
        };
        let original = std::fs::read(&path).unwrap();
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(&[0])
            .unwrap();
        for round in 0..2 {
            let job = submit_ordinary_query_with_settings(
                &hosted,
                ordinary_query_probe::FUNCTION,
                &session,
                "SELECT COUNT(*) AS n FROM data",
                OrdinarySettings::Defaults,
            );
            let terminal = hosted.wait_terminal(&job);
            assert_eq!(
                state(&terminal),
                JobState::Failed,
                "case{changed}: {terminal:?}"
            );
            assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
            assert!(terminal.result.is_none());
            if round == 0 {
                std::fs::write(&path, &original).unwrap();
                std::fs::File::options()
                    .write(true)
                    .open(&path)
                    .unwrap()
                    .set_times(
                        std::fs::FileTimes::new().set_modified(before + Duration::from_secs(1)),
                    )
                    .unwrap();
            }
        }
        assert_jobs_released(&jobs);
        release(&hosted, &session);
        drained(&root);
        let (session, after) = checked_open(&hosted, &root, "required-version-two-reopened", 2, 2);
        assert_ne!(
            before_document.overview.source_revision,
            after.overview.source_revision
        );
        aggregate(&hosted, &session, &[1, 2]);
        aggregate(&hosted, &session, &[1, 2]);
        assert_jobs_released(&jobs);
        release(&hosted, &session);
        drained(&root);
        assert!(hosted.connection.is_live());
    }
}
#[test]
fn a_missing_middle_required_json_never_falls_back_to_an_older_readable_version() {
    if !exact_child(
        concat!(
            module_path!(),
            "::a_missing_middle_required_json_never_falls_back_to_an_older_readable_version"
        ),
        "PRISENA_DELTA_JSON_GAP_CHILD",
    ) {
        return;
    }
    let source = Source::new();
    let (root, all) = prepared(&source);
    append_one(&root, &all, true);
    append_remove(&root);
    std::fs::remove_file(root.join(CASES[0].name)).unwrap();
    let middle = root.join("_delta_log/00000000000000000001.json");
    let original = std::fs::read(&middle).unwrap();
    std::fs::remove_file(&middle).unwrap();
    let (hosted, jobs) = multi_host(&root);
    let failed = open_table(&hosted, &root, "refuse-gap-latest-two", b"{}").unwrap_err();
    assert_eq!(state(&failed), JobState::Failed);
    assert!(failed.result.is_none());
    drained(&root);
    std::fs::write(&middle, original).unwrap();
    let (session, _) = checked_open(&hosted, &root, "recovered-gap-latest-two", 2, 2);
    aggregate(&hosted, &session, &[1, 2]);
    window(&hosted, &session, &[1, 2]);
    assert_jobs_released(&jobs);
    release(&hosted, &session);
    drained(&root);
}
