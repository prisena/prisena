//! Source-only current-Job boundary cases over exclusive Source copies.
//! This closed test producer uses the actual checked eleven-field writer schema
//! and existing admitted null OCF framing. It is neither an official writer
//! replay nor a production encoder/source/bitmap issuer. No test has run here.
use super::*;
use prisena_plugin_paimon::test_support::{normalize, ocf};
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

// Exact 1209-byte avro.schema from the fixed official Snapshot4 index manifest:
// e6a4c38b62bfd68fe7afcbb0dfb14d19c4201f5df21283a3527d94aa27135013.
// Schema SHA256 ceb4793d7ca28cc1cdaadcd7ae0a2e5566b1d576fbb177231db669910351ed5a.
const INDEX_SCHEMA: &str = r#"{"type":"record","name":"record","namespace":"org.apache.paimon.avro.generated","fields":[{"name":"_VERSION","type":"int"},{"name":"_KIND","type":"int"},{"name":"_PARTITION","type":"bytes"},{"name":"_BUCKET","type":"int"},{"name":"_INDEX_TYPE","type":"string"},{"name":"_FILE_NAME","type":"string"},{"name":"_FILE_SIZE","type":"long"},{"name":"_ROW_COUNT","type":"long"},{"name":"_DELETIONS_VECTORS_RANGES","type":["null",{"type":"array","items":["null",{"type":"record","name":"record__DELETIONS_VECTORS_RANGES","fields":[{"name":"f0","type":"string"},{"name":"f1","type":"int"},{"name":"f2","type":"int"},{"name":"_CARDINALITY","type":["null","long"],"default":null}]}]}],"default":null},{"name":"_EXTERNAL_PATH","type":["null","string"],"default":null},{"name":"_GLOBAL_INDEX","type":["null",{"type":"record","name":"record__GLOBAL_INDEX","fields":[{"name":"_ROW_RANGE_START","type":"long"},{"name":"_ROW_RANGE_END","type":"long"},{"name":"_INDEX_FIELD_ID","type":"int"},{"name":"_EXTRA_FIELD_IDS","type":["null",{"type":"array","items":"int"}],"default":null},{"name":"_INDEX_META","type":["null","bytes"],"default":null},{"name":"_SOURCE_META","type":["null","bytes"],"default":null}]}],"default":null}]}"#;
const INDEX_MANIFEST: &str = "index-manifest-4eb5652f-7ecf-48f4-b032-ad0306a483bb-0";
const FIRST_PAYLOAD: &str = "index-cd75974c-6c1b-4895-a39e-72d4b0cfb356-0";
const SECOND_PAYLOAD: &str = "index-e0880299-52bc-49c2-ac7d-9b7f1ddc2398-0";
const TARGET_DATA: &str = "data-a664373c-7ddc-4316-9b3b-10b960ce47bf-0.parquet";
const SYNC: &[u8; 16] = b"dv-test-ocf-0001";
const TEST_BYTES: usize = 4096;
#[derive(Clone, Copy, Debug)]
enum Mutation {
    NullRanges,
    NullRangeItem,
    DuplicateLifecycle,
    OffsetPastPayload,
    ConditionalFrameLimit,
}
fn avro_long(out: &mut Vec<u8>, value: i64) {
    let mut zigzag = ((value as u64) << 1) ^ ((value >> 63) as u64);
    // Exactly one scalar, at most ten bytes. Inputs are the closed enum below.
    loop {
        let next = (zigzag & 0x7f) as u8;
        zigzag >>= 7;
        out.push(next | if zigzag == 0 { 0 } else { 0x80 });
        assert!(out.len() <= TEST_BYTES);
        if zigzag == 0 {
            break;
        }
    }
}
fn avro_bytes(out: &mut Vec<u8>, value: &[u8]) {
    assert!(value.len() <= 2048);
    avro_long(out, i64::try_from(value.len()).unwrap());
    assert!(out.len() + value.len() <= TEST_BYTES);
    out.extend_from_slice(value);
}
fn record(out: &mut Vec<u8>, mutation: Mutation, second: bool) {
    avro_long(out, 1); // _VERSION int
    avro_long(out, 0); // _KIND int: ADD
    avro_bytes(out, &[0; 12]); // actual unpartitioned BinaryRow bytes
    avro_long(out, 0); // _BUCKET int
    avro_bytes(out, b"DELETION_VECTORS"); // _INDEX_TYPE string
    avro_bytes(
        out,
        if second {
            SECOND_PAYLOAD
        } else {
            FIRST_PAYLOAD
        }
        .as_bytes(),
    );
    let size = if matches!(mutation, Mutation::ConditionalFrameLimit) {
        i64::MAX
    } else if second {
        33
    } else {
        31
    };
    avro_long(out, size); // _FILE_SIZE long (no allocation from this declaration)
    avro_long(out, 1); // _ROW_COUNT long: declared one range, not data rows
    if matches!(mutation, Mutation::NullRanges) {
        avro_long(out, 0); // [null,array] branch null; unknown, not known empty
    } else {
        avro_long(out, 1); // [null,array] branch array
        avro_long(out, 1); // one array item
        if matches!(mutation, Mutation::NullRangeItem) {
            avro_long(out, 0); // nullable item branch null
        } else {
            avro_long(out, 1); // nullable item branch record
            avro_bytes(out, TARGET_DATA.as_bytes()); // f0 string
            avro_long(
                out,
                if matches!(mutation, Mutation::OffsetPastPayload) {
                    i64::from(i32::MAX)
                } else {
                    1
                },
            ); // f1 int
            avro_long(
                out,
                if matches!(mutation, Mutation::ConditionalFrameLimit) {
                    i64::from(i32::MAX)
                } else if second {
                    24
                } else {
                    22
                },
            ); // f2 int
            avro_long(out, 1); // [null,long] branch long
            avro_long(out, if second { 2 } else { 1 }); // _CARDINALITY
        }
        avro_long(out, 0); // array terminator
    }
    avro_long(out, 0); // _EXTERNAL_PATH nullable string: null
    avro_long(out, 0); // _GLOBAL_INDEX nullable record: null
}
fn metadata(mutation: Mutation) -> Vec<u8> {
    let mut body = Vec::with_capacity(512);
    record(&mut body, mutation, false);
    let records = if matches!(mutation, Mutation::DuplicateLifecycle) {
        // Different payload basenames, same raw partition/bucket/indexType.
        // Refusal must be the lifecycle conflict, not a same-path alias.
        record(&mut body, mutation, true);
        2
    } else {
        1
    };
    let mut bytes = Vec::with_capacity(TEST_BYTES);
    bytes.extend_from_slice(b"Obj\x01");
    avro_long(&mut bytes, 2); // bounded metadata map
    avro_bytes(&mut bytes, b"avro.schema");
    avro_bytes(&mut bytes, INDEX_SCHEMA.as_bytes());
    avro_bytes(&mut bytes, b"avro.codec");
    avro_bytes(&mut bytes, b"null");
    avro_long(&mut bytes, 0); // metadata map terminator
    bytes.extend_from_slice(SYNC);
    avro_long(&mut bytes, records);
    avro_long(&mut bytes, i64::try_from(body.len()).unwrap());
    bytes.extend_from_slice(&body);
    bytes.extend_from_slice(SYNC);
    assert!(bytes.len() <= TEST_BYTES);
    // Trusted producer check only: the same checked OCF/schema decoder sees the
    // exact mutation before it is written into the copied Source. This creates
    // no captured member or authority, and is not the Job rejection assertion.
    let mut entries = Vec::new();
    let observation = ocf::visit_records(
        &bytes,
        || Ok(()),
        normalize::validate_index_schema,
        |schema, datum| {
            assert!(entries.len() < 2);
            entries.push(normalize::normalize_index(schema, datum)?);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(observation.framing.writer_schema, INDEX_SCHEMA);
    assert_eq!(observation.framing.compression, "null");
    assert_eq!(observation.decoded_records, records as usize);
    assert_eq!(entries.len(), records as usize);
    match mutation {
        Mutation::NullRanges => assert!(entries[0].deletion_vector_ranges.is_none()),
        Mutation::NullRangeItem => assert_eq!(entries[0].deletion_vector_ranges, Some(vec![None])),
        Mutation::DuplicateLifecycle => {
            assert_ne!(entries[0].file_name, entries[1].file_name);
            assert_eq!(entries[0].partition, entries[1].partition);
            assert_eq!(entries[0].bucket, entries[1].bucket);
            assert_eq!(entries[0].index_type, entries[1].index_type);
        }
        Mutation::OffsetPastPayload => assert_eq!(
            entries[0].deletion_vector_ranges.as_ref().unwrap()[0]
                .as_ref()
                .unwrap()
                .offset,
            i32::MAX
        ),
        Mutation::ConditionalFrameLimit => {
            assert_eq!(entries[0].file_size, i64::MAX);
            assert_eq!(
                entries[0].deletion_vector_ranges.as_ref().unwrap()[0]
                    .as_ref()
                    .unwrap()
                    .length,
                i32::MAX
            );
        }
    }
    bytes
}
fn replace_index(source: &Source, mutation: Mutation) -> (PathBuf, Vec<u8>) {
    let path = source.0.join("manifest").join(INDEX_MANIFEST);
    let original = std::fs::read(&path).unwrap();
    // Snapshot4 declares the index by name, without a declared OCF member size;
    // the ordinary capture must check this new real copied-file extent itself.
    let snapshot: JsonValue =
        serde_json::from_slice(&std::fs::read(source.0.join("snapshot/snapshot-4")).unwrap())
            .unwrap();
    assert_eq!(snapshot["indexManifest"], INDEX_MANIFEST);
    assert!(snapshot.get("indexManifestSize").is_none());
    std::fs::write(&path, metadata(mutation)).unwrap();
    (path, original)
}
fn no_data_holds(source: &Source) {
    #[cfg(target_os = "macos")]
    {
        for path in data_files(source) {
            assert_eq!(
                probe::source_fds(&path),
                0,
                "metadata refusal observed data member {path:?}"
            );
        }
        assert_eq!(
            probe::source_fds(&source.0.join("index")),
            0,
            "metadata refusal held DV payloads"
        );
    }
    #[cfg(not(target_os = "macos"))]
    let _ = source;
}
fn no_source_holds(source: &Source) {
    #[cfg(target_os = "macos")]
    {
        let deadline = Instant::now() + Duration::from_secs(10);
        while probe::source_fds(&source.0) != 0 {
            assert!(
                Instant::now() < deadline,
                "retired source still has kernel FDs"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = source;
}
fn release(hosted: &HostedPlugin, source: &Source, session: &str) {
    let presentation = hosted.workbench.session_presentation(session).unwrap();
    assert!(
        presentation.run_references <= 4,
        "closed test statement set"
    );
    for _ in 0..presentation.run_references {
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::Run)
            .unwrap();
    }
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    no_source_holds(source);
}
fn recovery(
    hosted: &HostedPlugin,
    ledger: &QueryMemoryLedger,
    observed: &probe::Probe,
    source: &Source,
) {
    let (session, opened) = open(hosted, source, "dv-boundary-restored").unwrap();
    assert_eq!(opened.overview.query_columns, ["id", "value"]);
    assert_eq!(
        result_rows(&claimed(
            hosted,
            ledger,
            &session,
            "SELECT COUNT(*) FROM data",
            "off"
        )),
        vec![vec![json!(4)]]
    );
    observed.retired();
    zero(ledger);
    release(hosted, source, &session);
    zero(ledger);
}

#[test]
fn private_dv_null_declarations_and_frame_limit_preserve_metadata_but_refuse_real_query_jobs() {
    for (mutation, axis) in [
        (Mutation::NullRanges, "unknown DV ranges"),
        (Mutation::NullRangeItem, "null DV range"),
        (Mutation::ConditionalFrameLimit, "conditional frame bytes"),
    ] {
        let (source, _, _, _) = dv_case(4);
        let (path, original) = replace_index(&source, mutation);
        let observed = Arc::new(probe::Probe::default());
        let (hosted, ledger) = private_hosted(&observed, None);
        let (session, opened) = open(&hosted, &source, "dv-boundary-metadata-only").unwrap();
        assert!(opened.overview.query_columns.is_empty());
        let warning =
            format!("Preview and Query are unavailable: not supported for this table ({axis}).");
        assert!(opened.overview.warnings.contains(&warning));
        assert_eq!(hosted.workbench.ownership_snapshot().sessions, 1);
        zero(&ledger);
        no_data_holds(&source);
        let files = projected(&hosted, &session, json!({"section":"files"}));
        let index = projected(&hosted, &session, json!({"section":"index"}));
        #[cfg(target_os = "macos")]
        let held = probe::source_fds(&source.0);
        let job =
            hosted.submit_function_query("paimon.query", &session, "SELECT * FROM data LIMIT 1");
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(
            state(&terminal),
            JobState::Failed,
            "{mutation:?}: {terminal:?}"
        );
        assert_eq!(
            failure_code(&terminal).as_deref(),
            Some("paimonRowsUnavailable"),
            "{mutation:?}: {terminal:?}"
        );
        no_results(&hosted, &job, &terminal);
        zero(&ledger);
        observed.retired();
        assert_eq!(observed.executions.load(Ordering::SeqCst), 0);
        assert_eq!(observed.source_batches.load(Ordering::SeqCst), 0);
        no_data_holds(&source);
        assert_eq!(
            projected(&hosted, &session, json!({"section":"files"})),
            files
        );
        assert_eq!(
            projected(&hosted, &session, json!({"section":"index"})),
            index
        );
        #[cfg(target_os = "macos")]
        assert_eq!(probe::source_fds(&source.0), held);
        release(&hosted, &source, &session);
        assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
        std::fs::write(path, original).unwrap();
        recovery(&hosted, &ledger, &observed, &source);
    }
}
#[test]
fn private_dv_ambiguous_lifecycle_and_out_of_payload_offset_fail_open_without_publishing_session() {
    for mutation in [Mutation::DuplicateLifecycle, Mutation::OffsetPastPayload] {
        let (source, _, _, _) = dv_case(4);
        let (path, original) = replace_index(&source, mutation);
        let observed = Arc::new(probe::Probe::default());
        let (hosted, ledger) = private_hosted(&observed, None);
        let terminal = open(&hosted, &source, "dv-boundary-invalid-open").unwrap_err();
        assert_eq!(
            state(&terminal),
            JobState::Failed,
            "{mutation:?}: {terminal:?}"
        );
        assert_eq!(
            failure_code(&terminal).as_deref(),
            Some("paimonInvalidMetadata"),
            "{mutation:?}: {terminal:?}"
        );
        assert!(
            terminal.result.is_none(),
            "failed Open published a partial Session result"
        );
        assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
        assert_eq!(observed.bindings.load(Ordering::SeqCst), 0);
        assert_eq!(observed.executions.load(Ordering::SeqCst), 0);
        assert_eq!(observed.source_batches.load(Ordering::SeqCst), 0);
        observed.retired();
        zero(&ledger);
        no_source_holds(&source);
        std::fs::write(path, original).unwrap();
        recovery(&hosted, &ledger, &observed, &source);
    }
}
