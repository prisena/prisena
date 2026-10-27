//! Independent physical-value/set oracle for three genuine original DV files.
//! All new source is UNRUN; no declaration, native policy or budget is changed.
use super::*;
use std::collections::BTreeSet;
const DELETES: [&[u16]; 3] = [&[0, 5, 36], &[1, 127, 128, 256, 512], &[0, 257, 1024]];
struct MultiDv {
    root: std::path::PathBuf,
    external: std::path::PathBuf,
    second_offset: u64,
}
fn prepare_multi(source: &Source) -> MultiDv {
    let root = multi_fixture(source);
    let payloads = DELETES.map(dv::array_payload);
    let mut shared = dv::frame(&payloads[0]);
    let second_offset = shared.len() as u64;
    shared.extend_from_slice(&dv::frame(&payloads[2])[1..]);
    assert!(second_offset > 1);
    assert!(shared.len() < 64 * 1024);
    let external = root.join("deletion_vector_00000000-0000-0000-0000-000000000000.bin");
    std::fs::write(&external, &shared).unwrap();
    let log = root.join("_delta_log/00000000000000000000.json");
    let mut actions = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    actions[0] = json!({"protocol":{"minReaderVersion":3,"minWriterVersion":7,"readerFeatures":["deletionVectors"],"writerFeatures":["deletionVectors"]}});
    actions[1]["metaData"]["configuration"]["delta.enableDeletionVectors"] = json!("true");
    for (index, case) in CASES.iter().enumerate() {
        assert!(
            DELETES[index]
                .iter()
                .all(|row| usize::from(*row) < case.rows)
        );
        let add = actions
            .iter_mut()
            .filter_map(|action| action.get_mut("add"))
            .find(|add| add["path"] == case.encoded)
            .unwrap();
        add["deletionVector"] = dv::descriptor(
            &payloads[index],
            DELETES[index].len(),
            index == 1,
            if index == 2 { second_offset } else { 1 },
        );
        add["stats"] = json!(json!({"numRecords":case.rows}).to_string());
    }
    std::fs::write(
        log,
        actions
            .iter()
            .map(|action| action.to_string() + "\n")
            .collect::<String>(),
    )
    .unwrap();
    // Independently generated framing offsets, not parsed decoder output.
    assert_eq!(
        u32::from_be_bytes(shared[1..5].try_into().unwrap()) as usize,
        payloads[0].len()
    );
    let at = usize::try_from(second_offset).unwrap();
    assert_eq!(
        u32::from_be_bytes(shared[at..at + 4].try_into().unwrap()) as usize,
        payloads[2].len()
    );
    MultiDv {
        root,
        external,
        second_offset,
    }
}
fn expected_values() -> BTreeSet<i64> {
    CASES
        .iter()
        .enumerate()
        .flat_map(|(index, case)| {
            let deleted = DELETES[index].iter().copied().collect::<BTreeSet<_>>();
            (0..case.rows)
                .filter(move |row| !deleted.contains(&(*row as u16)))
                .map(move |row| case.first + row as i64)
        })
        .collect()
}
fn aggregate(hosted: &HostedPlugin, session: &str, expected: &BTreeSet<i64>) {
    let claimed = claim_ordinary_query_with_settings(
        hosted,
        ordinary_query_probe::FUNCTION,
        session,
        "SELECT COUNT(*) AS n, SUM(value) AS total FROM data",
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(rows(&batches), 1);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        expected.len() as i64
    );
    assert_eq!(
        batches[0]
            .column(1)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        expected.iter().sum::<i64>()
    );
    drop(batches);
    drop(claimed);
}
fn window(hosted: &HostedPlugin, session: &str, offset: usize) -> (ClaimedQuery, Vec<RecordBatch>) {
    let sql = format!("SELECT value, region FROM data ORDER BY value LIMIT 500 OFFSET {offset}");
    let claimed = claim_ordinary_query_with_settings(
        hosted,
        ordinary_query_probe::FUNCTION,
        session,
        &sql,
        OrdinarySettings::Defaults,
    );
    let (_, schema, batches) = decode_frame(&claimed.frame);
    assert_eq!(schema.fields().len(), 2);
    assert_eq!(rows(&batches), 500);
    let expected = expected_values()
        .into_iter()
        .skip(offset)
        .take(500)
        .collect::<Vec<_>>();
    let actual = batches
        .iter()
        .flat_map(|batch| {
            let values = batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            let regions = batch
                .column(1)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            for row in 0..batch.num_rows() {
                let case = CASES
                    .iter()
                    .find(|case| {
                        values.value(row) >= case.first
                            && values.value(row) < case.first + case.rows as i64
                    })
                    .unwrap();
                assert_eq!(regions.value(row), case.region);
            }
            values.values().iter().copied()
        })
        .collect::<Vec<_>>();
    assert_eq!(actual, expected);
    (claimed, batches)
}
fn release_multi_dv(hosted: &HostedPlugin, session: &str, fixture: &MultiDv) {
    release_multi(hosted, session, &fixture.root);
    wait_source_closed(&fixture.external);
}
#[test]
fn actual_default_multi_file_dv_ids_ordinals_and_shared_object_offsets_do_not_mix() {
    if !exact_child(
        concat!(
            module_path!(),
            "::actual_default_multi_file_dv_ids_ordinals_and_shared_object_offsets_do_not_mix"
        ),
        "PRISENA_DELTA_MULTI_DV_CHILD",
    ) {
        return;
    }
    let source = Source::new();
    let fixture = prepare_multi(&source);
    let expected = expected_values();
    assert_eq!(expected.len(), 1564);
    assert!(fixture.second_offset > 1);
    let (hosted, jobs) = multi_host(&fixture.root);
    let (session, _) = open_table(&hosted, &fixture.root, "multi-original-dv", b"{}").unwrap();
    aggregate(&hosted, &session, &expected);
    // Keep the real500-row framed/Arrow result alive through another complete
    // ordinary Job. The windows cover external->inline and the second shared
    // external record; distinct value ranges identify the actual original file.
    let (retained, retained_batches) = window(&hosted, &session, 30);
    let retained_copy = retained.frame.clone();
    aggregate(&hosted, &session, &expected);
    let (other, other_batches) = window(&hosted, &session, 600);
    assert_eq!(retained.frame, retained_copy);
    assert_eq!(rows(&retained_batches), 500);
    drop(other_batches);
    drop(other);
    drop(retained_batches);
    drop(retained);
    aggregate(&hosted, &session, &expected);
    assert_jobs_released(&jobs);
    for case in &CASES {
        assert_eq!(
            source_descriptor_count::<8>(&fixture.root.join(case.name)),
            1
        );
    }
    assert_eq!(
        source_descriptor_count::<8>(&fixture.external),
        1,
        "two original descriptors share one held object, not a new source per mask"
    );
    release_multi_dv(&hosted, &session, &fixture);
}

#[path = "dv_multi_alias_test.rs"]
mod alias;
