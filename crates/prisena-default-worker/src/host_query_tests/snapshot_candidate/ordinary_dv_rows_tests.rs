//! Actual ordinary Host path, official DV decoder and checked physical rows.
//! Test setup is caller-paid in this fresh child, not cold constructor proof.
use super::*;
use crate::host_query_tests::delta_dv_fixtures as dv;
use dv::Kind;
fn kept(kind: Kind) -> Vec<i64> {
    let deleted = dv::deleted(kind);
    (0..16384)
        .filter(|row| deleted.binary_search(&(*row as u16)).is_err())
        .map(i64::from)
        .collect()
}
fn assert_rows(hosted: &HostedPlugin, session: &str, kind: Kind) {
    let expected = kept(kind);
    for _ in 0..2 {
        let claimed = claim_ordinary_query_with_settings(
            hosted,
            ordinary_query_probe::FUNCTION,
            session,
            "SELECT COUNT(*) AS n, SUM(value) AS total FROM data",
            OrdinarySettings::Defaults,
        );
        let (_, _, batches) = decode_frame(&claimed.frame);
        assert_eq!(rows(&batches), 1);
        let n = batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        assert_eq!(n.value(0), expected.len() as i64);
        let sum = batches[0]
            .column(1)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        if expected.is_empty() {
            assert!(sum.is_null(0));
        } else {
            assert_eq!(sum.value(0), expected.iter().sum::<i64>());
        }
        drop(batches);
        drop(claimed);
    }
    let claimed = claim_ordinary_query_with_settings(
        hosted,
        ordinary_query_probe::FUNCTION,
        session,
        "SELECT value FROM data ORDER BY value LIMIT 7 OFFSET 5",
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    let values = batches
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
    assert_eq!(
        values,
        expected.iter().skip(5).take(7).copied().collect::<Vec<_>>()
    );
    drop(batches);
    drop(claimed);
}
fn release(hosted: &HostedPlugin, session: &str, root: &Path, dv: Option<&Path>) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    wait_source_closed(&root.join("part.parquet"));
    if let Some(dv) = dv {
        wait_source_closed(dv);
    }
    assert!(hosted.connection.is_live());
    assert_eq!(
        hosted.workbench.ownership_snapshot().fetched_result_bytes,
        0
    );
}
#[test]
fn actual_delta_ordinary_inline_external_dv_all_container_families_and_live_tail() {
    if !exact_child(
        concat!(
            module_path!(),
            "::actual_delta_ordinary_inline_external_dv_all_container_families_and_live_tail"
        ),
        "PRISENA_DELTA_DV_FAMILIES_CHILD",
    ) {
        return;
    }
    for kind in [
        Kind::Array,
        Kind::Bitmap,
        Kind::Run,
        Kind::Empty,
        Kind::AllDeleted,
    ] {
        for inline in [false, true] {
            let source = Source::new();
            let root = range_fixture(&source);
            let payload = dv::payload(kind);
            let vector = dv::install(&root, &payload, dv::deleted(kind).len(), inline, None);
            let (hosted, jobs) = multi_host(&root);
            let (session, _) = open_table(&hosted, &root, "original-dv-open", b"{}").unwrap();
            assert_rows(&hosted, &session, kind);
            assert_jobs_released(&jobs);
            assert_eq!(source_descriptor_count::<8>(&root.join("part.parquet")), 1);
            if let Some(vector) = &vector {
                assert_eq!(source_descriptor_count::<8>(vector), 1);
            }
            release(&hosted, &session, &root, vector.as_deref());
        }
    }
}
fn failed(hosted: &HostedPlugin, session: &str) {
    let job = submit_ordinary_query_with_settings(
        hosted,
        ordinary_query_probe::FUNCTION,
        session,
        "SELECT COUNT(*) AS n FROM data",
        OrdinarySettings::Defaults,
    );
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some("queryExecutionFailed")
    );
    let reference = terminal.result.expect("real failure retains plan evidence");
    assert_eq!(reference.encoded_bytes, 0);
    let (envelope, segment) = run_evidence_segment(hosted, &job);
    assert!(envelope.result_coverage.is_none());
    assert!(
        segment_records(&segment)
            .iter()
            .any(|record| record["record"] == "planPhase")
    );
    hosted
        .workbench
        .accept_decoded_result(&job, reference)
        .unwrap();
    assert!(hosted.connection.is_live());
}
#[test]
fn actual_delta_original_dv_crc_high_index_and_cardinality_fail_without_results() {
    if !exact_child(
        concat!(
            module_path!(),
            "::actual_delta_original_dv_crc_high_index_and_cardinality_fail_without_results"
        ),
        "PRISENA_DELTA_DV_ERRORS_CHILD",
    ) {
        return;
    }
    for malformed in 0..3 {
        let source = Source::new();
        let root = range_fixture(&source);
        let mut raw = dv::payload(Kind::Array);
        if malformed == 1 {
            raw[12..16].copy_from_slice(&1u32.to_le_bytes());
        }
        let mut frame = dv::frame(&raw);
        if malformed == 0 {
            *frame.last_mut().unwrap() ^= 1;
        }
        let vector = dv::install(
            &root,
            &raw,
            if malformed == 2 { 4 } else { 3 },
            false,
            Some(&frame),
        )
        .unwrap();
        let (hosted, jobs) = multi_host(&root);
        let (session, before) = open_table(&hosted, &root, "invalid-original-dv", b"{}").unwrap();
        failed(&hosted, &session);
        assert_jobs_released(&jobs);
        let log = root.join("_delta_log/00000000000000000000.json");
        let log_mtime = std::fs::metadata(&log).unwrap().modified().unwrap();
        let dv_mtime = std::fs::metadata(&vector).unwrap().modified().unwrap();
        // Fix the genuine original bytes (and the cardinality declaration for
        // that case). A changed witness is never adopted by the old Session.
        let valid = dv::payload(Kind::Array);
        assert_eq!(
            dv::install(&root, &valid, 3, false, None),
            Some(vector.clone())
        );
        for (path, mtime) in [(&log, log_mtime), (&vector, dv_mtime)] {
            std::fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_times(std::fs::FileTimes::new().set_modified(mtime + Duration::from_secs(1)))
                .unwrap();
        }
        assert_eq!(std::fs::read(&vector).unwrap(), dv::frame(&valid));
        let old = submit_ordinary_query_with_settings(
            &hosted,
            ordinary_query_probe::FUNCTION,
            &session,
            "SELECT COUNT(*) AS n FROM data",
            OrdinarySettings::Defaults,
        );
        let terminal = hosted.wait_terminal(&old);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
        assert!(terminal.result.is_none());
        release(&hosted, &session, &root, Some(&vector));
        let (reopened, after) = open_table(&hosted, &root, "repaired-original-dv", b"{}").unwrap();
        let before: prisena_model::document::OpenDocumentResultV1 =
            serde_json::from_slice(&before).unwrap();
        let after: prisena_model::document::OpenDocumentResultV1 =
            serde_json::from_slice(&after).unwrap();
        assert_ne!(
            before.overview.source_revision,
            after.overview.source_revision
        );
        assert_rows(&hosted, &reopened, Kind::Array);
        assert_jobs_released(&jobs);
        release(&hosted, &reopened, &root, Some(&vector));
    }
}
#[test]
fn actual_delta_external_dv_source_change_old_session_refuses_new_open_recovers() {
    if !exact_child(
        concat!(
            module_path!(),
            "::actual_delta_external_dv_source_change_old_session_refuses_new_open_recovers"
        ),
        "PRISENA_DELTA_DV_CHANGED_CHILD",
    ) {
        return;
    }
    let source = Source::new();
    let root = range_fixture(&source);
    let raw = dv::payload(Kind::Array);
    let vector = dv::install(&root, &raw, 3, false, None).unwrap();
    let original = std::fs::read(&vector).unwrap();
    let mtime = std::fs::metadata(&vector).unwrap().modified().unwrap();
    let (hosted, jobs) = multi_host(&root);
    let (session, before) = open_table(&hosted, &root, "dv-before-change", b"{}").unwrap();
    assert_rows(&hosted, &session, Kind::Array);
    OpenOptions::new()
        .append(true)
        .open(&vector)
        .unwrap()
        .write_all(&[0])
        .unwrap();
    for attempt in 0..2 {
        let job = submit_ordinary_query_with_settings(
            &hosted,
            ordinary_query_probe::FUNCTION,
            &session,
            "SELECT COUNT(*) AS n FROM data",
            OrdinarySettings::Defaults,
        );
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
        assert!(terminal.result.is_none());
        if attempt == 0 {
            std::fs::write(&vector, &original).unwrap();
            std::fs::File::options()
                .write(true)
                .open(&vector)
                .unwrap()
                .set_times(std::fs::FileTimes::new().set_modified(mtime + Duration::from_secs(1)))
                .unwrap();
            assert_eq!(std::fs::read(&vector).unwrap(), original);
        }
    }
    assert_jobs_released(&jobs);
    release(&hosted, &session, &root, Some(&vector));
    let (reopened, after) = open_table(&hosted, &root, "dv-reopened", b"{}").unwrap();
    let before: prisena_model::document::OpenDocumentResultV1 =
        serde_json::from_slice(&before).unwrap();
    let after: prisena_model::document::OpenDocumentResultV1 =
        serde_json::from_slice(&after).unwrap();
    assert_ne!(
        before.overview.source_revision,
        after.overview.source_revision
    );
    assert_rows(&hosted, &reopened, Kind::Array);
    assert_jobs_released(&jobs);
    release(&hosted, &reopened, &root, Some(&vector));
}

#[path = "dv_multi_file_tests.rs"]
mod multi_file;
