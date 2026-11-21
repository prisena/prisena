//! Synthetic source-free retained facts; these tests grant no native source.
use super::super::input::{IndexCapture, ListCapture, ManifestCapture, Member, SchemaCapture};
use super::*;
use prisena_format_worker_runtime::LocalSourceWitness;
use prisena_model::document::DocumentPageResultV1;
use prisena_paimon::{
    json as paimon_json,
    manifest::{DataFileMeta, ManifestListEntry, SnapshotFiles},
    normalize::DeletionVectorRange,
};
use std::sync::Arc;

const WIDE: i64 = 9_007_199_254_740_993;

fn member(relative: &str, kind: MemberKind, bytes: Vec<u8>) -> Member {
    Member {
        relative: relative.into(),
        witness: LocalSourceWitness {
            device: u64::MAX,
            inode: u64::MAX - 1,
            length: bytes.len() as u64,
            modified_seconds: 0,
            modified_nanoseconds: 0,
            changed_seconds: 0,
            changed_nanoseconds: 0,
        },
        kind,
        bytes: Arc::from(bytes),
    }
}
fn inspection() -> Inspection {
    let schema_bytes=serde_json::to_vec(&json!({"version":3,"id":WIDE,"fields":(0..205).map(|ordinal|json!({"id":ordinal,"name":format!("field_{ordinal}"),"type":"STRING","description":if ordinal==0{"full description"}else{""}})).collect::<Vec<_>>(),"highestFieldId":204,"partitionKeys":[],"primaryKeys":[],"options":(0..105).map(|ordinal|(format!("option_{ordinal:03}"),format!("value_{ordinal}"))).collect::<std::collections::BTreeMap<_,_>>(),"comment":"retained comment","timeMillis":0})).unwrap();
    let schema = paimon_json::parse_schema(&schema_bytes, WIDE, || Ok::<_, ()>(())).unwrap();
    let snapshot_bytes=serde_json::to_vec(&json!({"version":3,"id":WIDE,"schemaId":WIDE,"baseManifestList":"manifest-list-base","baseManifestListSize":12,"deltaManifestList":"manifest-list-delta","deltaManifestListSize":13,"commitUser":"writer","commitKind":"COMPACT","commitIdentifier":i64::MAX,"timeMillis":0,"totalRecordCount":i64::MAX,"deltaRecordCount":-2,"nextRowId":0,"uuid":"exact-uuid","writerVersion":"java-test","properties":{},"logOffsets":{}})).unwrap();
    let snapshot = paimon_json::parse_snapshot(&snapshot_bytes, WIDE, || Ok::<_, ()>(())).unwrap();
    let entries = (0..205)
        .map(|ordinal| ManifestEntry {
            version: 2,
            kind: FileKind::Add,
            partition: vec![0; 12],
            bucket: 0,
            total_buckets: 1,
            file: DataFileMeta {
                file_name: format!("data-{ordinal}.parquet"),
                file_size: i64::MAX,
                row_count: -1,
                min_key: vec![0xab; RAW_BYTES + 7],
                max_key: vec![0xcd; 9],
                key_stats: Some(BinaryTableStats {
                    min_values: vec![0; 12],
                    max_values: vec![1; 12],
                    null_counts: None,
                }),
                value_stats: None,
                min_sequence_number: i64::MIN,
                max_sequence_number: i64::MAX,
                schema_id: WIDE,
                level: 0,
                extra_files: vec![],
                creation_time_millis: None,
                delete_row_count: None,
                embedded_index: Some(vec![]),
                file_source: Some(0),
                value_stats_cols: None,
                external_path: None,
                first_row_id: None,
                write_cols: None,
                write_cols_sequences: None,
            },
        })
        .collect();
    let list_entry = ManifestListEntry {
        version: 2,
        file_name: "manifest-one".into(),
        file_size: i64::MAX,
        num_added_files: 205,
        num_deleted_files: 0,
        partition_stats: Some(BinaryTableStats {
            min_values: vec![0; 12],
            max_values: vec![0; 12],
            null_counts: Some(vec![]),
        }),
        schema_id: WIDE,
        min_bucket: Some(0),
        max_bucket: Some(0),
        min_level: Some(0),
        max_level: Some(4),
        min_row_id: Some(WIDE),
        max_row_id: Some(WIDE + 10),
        total_buckets: Some(1),
        extra_files: Some(vec![]),
    };
    let index_entry = IndexManifestEntry {
        version: 1,
        kind: FileKind::Add,
        partition: vec![0; 12],
        bucket: 0,
        index_type: "DELETION_VECTORS".into(),
        file_name: "index-one".into(),
        file_size: 33,
        row_count: 205,
        deletion_vector_ranges: Some(
            (0..205)
                .map(|ordinal| {
                    Some(DeletionVectorRange {
                        data_file_name: format!("data-{ordinal}.parquet"),
                        offset: 1,
                        length: 24,
                        cardinality: Some(WIDE),
                    })
                })
                .collect(),
        ),
        external_path: None,
        global_index: None,
    };
    Inspection {
        source_revision: "paimon-metadata-test".into(),
        snapshot: Some(snapshot),
        snapshot_member: Some(1),
        schemas: vec![SchemaCapture { member: 0, schema }],
        members: vec![
            member("schema/schema-test", MemberKind::Schema, schema_bytes),
            member(
                "snapshot/snapshot-test",
                MemberKind::Snapshot,
                snapshot_bytes,
            ),
            member(
                "manifest/manifest-list-base",
                MemberKind::ManifestList,
                b"Obj\x01list".to_vec(),
            ),
            member(
                "manifest/manifest-one",
                MemberKind::Manifest,
                b"Obj\x01manifest".to_vec(),
            ),
            member(
                "manifest/index-manifest-one",
                MemberKind::IndexManifest,
                b"Obj\x01index".to_vec(),
            ),
        ],
        lists: vec![ListCapture {
            role: ListRole::Base,
            member: 2,
            entries: vec![list_entry],
        }],
        manifests: vec![ManifestCapture {
            role: ListRole::Base,
            list: 0,
            list_entry: 0,
            member: 3,
            entries: 0..205,
        }],
        entries,
        changelog_entries: vec![],
        indexes: vec![IndexCapture {
            member: 4,
            entries: vec![index_entry],
        }],
        files: SnapshotFiles {
            active_indices: (0..205).collect(),
            observed_adds: 205,
            observed_deletes: 0,
            ..Default::default()
        },
        latest_hint: Some(1),
        decoded_bytes: 1234,
    }
}
fn overview_value() -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        session_id: "source-free-test".into(),
        source_name: "Synthetic table".into(),
        source_path: "/synthetic/table".into(),
        source_revision: "paimon-metadata-test".into(),
        file_size: None,
        modified_at: None,
        warnings: vec![
            "Open captures metadata without reading data or deletion-vector payloads.".into(),
        ],
        query_columns: vec![],
        query_tables: vec![],
        query_catalog: None,
    }
}
fn checked(i: &Inspection, request: PageRequest) -> Page {
    let result = project(
        i,
        &overview_value(),
        &request,
        Err(Withheld::Rows("pure metadata fixture")),
        &|_| None,
        false,
    )
    .unwrap();
    result.validate().unwrap();
    let envelope = DocumentPageResultV1::new(result.clone());
    envelope.validate().unwrap();
    assert!(serde_json::to_vec(&envelope).unwrap().len() < 2 * 1024 * 1024);
    result
}
fn rows(page: &Page) -> &Vec<Vec<Value>> {
    page.blocks
        .iter()
        .find_map(|block| {
            if let Block::Table { rows, .. } = block {
                Some(rows)
            } else {
                None
            }
        })
        .unwrap()
}
fn only_code(page: &Page) -> &str {
    page.blocks
        .iter()
        .find_map(|block| {
            if let Block::Code { text, .. } = block {
                Some(text.as_str())
            } else {
                None
            }
        })
        .unwrap()
}
fn assert_safe_numbers(value: &serde_json::Value) {
    match value {
        serde_json::Value::Number(number) => {
            assert!(number.as_f64().unwrap().abs() <= MAX_EXACT_INTEGER as f64);
        }
        serde_json::Value::Array(values) => values.iter().for_each(assert_safe_numbers),
        serde_json::Value::Object(values) => values.values().for_each(assert_safe_numbers),
        _ => (),
    }
}

#[test]
fn oversized_decoded_field_keeps_primary_failure_and_fixed_projection_detail() {
    let source = "a".repeat(MAX_DECODED_PROJECTION_BYTES);
    let failure = json_bytes(&source).unwrap_err();
    let expected = AdapterFailure::new(
        "fieldProjectionTooLarge",
        "paimon-use-captured-original-metadata",
    )
    .with_static_developer_detail("The decoded Paimon field exceeds the projection byte limit");
    assert_eq!(failure, expected);
    assert_eq!(
        failure.developer_detail().map(|value| value.message()),
        expected.developer_detail().map(|value| value.message()),
    );
    assert!(!failure.owns_developer_detail());
}

#[test]
fn open_and_all_retained_sections_validate_without_query_or_invented_table_facts() {
    let i = inspection();
    let overview = overview_value();
    let document = open(&i, &overview, Err(Withheld::Rows("pure metadata fixture"))).unwrap();
    document.validate().unwrap();
    assert_eq!(document.pages[0].id, "overview");
    assert!(
        document.pages[1..]
            .iter()
            .all(|page| page.load.as_ref().unwrap().function_id == "paimon.page")
    );
    for section in [
        Section::Overview,
        Section::Schema,
        Section::Snapshot,
        Section::Manifests,
        Section::Files,
        Section::Index,
        Section::Raw,
    ] {
        let page = checked(&i, request(section));
        let value = serde_json::to_value(&page).unwrap();
        assert_safe_numbers(&value);
        assert!(!value.to_string().contains("paimon.preview"));
        assert!(!value.to_string().contains("paimon.query"));
    }
    assert_eq!(overview.file_size, None);
    assert_eq!(overview.modified_at, None);
    assert!(overview.query_columns.is_empty());
}

#[test]
fn schema_fields_options_files_manifest_records_and_dv_ranges_page_at_100() {
    let i = inspection();
    for mut r in [
        PageRequest {
            section: Section::Schema,
            member: Some(0),
            ..Default::default()
        },
        PageRequest {
            section: Section::Schema,
            member: Some(0),
            field: Some("options".into()),
            ..Default::default()
        },
        PageRequest {
            section: Section::Files,
            ..Default::default()
        },
        PageRequest {
            section: Section::Manifests,
            member: Some(3),
            ..Default::default()
        },
        PageRequest {
            section: Section::Index,
            member: Some(4),
            item: Some(0),
            ..Default::default()
        },
    ] {
        let first = checked(&i, r.clone());
        assert_eq!(rows(&first).len(), 100);
        let more = first
            .blocks
            .iter()
            .find_map(|block| {
                if let Block::Table { more, .. } = block {
                    more.as_ref()
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(more.function_id, "paimon.page");
        r = serde_json::from_value(more.request.clone()).unwrap();
        assert_eq!(r.offset, 100);
        let second = checked(&i, r);
        assert!(rows(&second).len() <= 100);
    }
}

#[test]
fn every_manifest_list_declaration_is_exposed_and_opaque_values_have_windows() {
    let i = inspection();
    let r = PageRequest {
        section: Section::Manifests,
        member: Some(2),
        item: Some(0),
        ..Default::default()
    };
    let page = checked(&i, r.clone());
    let text = serde_json::to_string(&page).unwrap();
    for label in [
        "Record version",
        "Declared manifest bytes",
        "Declared added files",
        "Declared deleted files",
        "Manifest Schema ID",
        "Minimum bucket",
        "Maximum bucket",
        "Minimum level",
        "Maximum level",
        "Minimum row ID",
        "Maximum row ID",
        "Declared total buckets",
        "Partition statistics",
        "Extra files",
    ] {
        assert!(text.contains(label), "{label}");
    }
    for field in [
        "listFileName",
        "listExtraFiles",
        "listStatsMin",
        "listStatsMax",
        "listStatsNullCounts",
    ] {
        let page = checked(&i, field_request(&r, field));
        assert!(!page.blocks.is_empty());
    }
}

#[test]
fn every_seven_part_file_identity_and_full_field_representation_remain_accessible() {
    let i = inspection();
    let r = PageRequest {
        section: Section::Files,
        item: Some(0),
        ..Default::default()
    };
    let detail = checked(&i, r.clone());
    let body = serde_json::to_string(&detail).unwrap();
    assert!(body.contains(&WIDE.to_string()));
    assert!(body.contains(&i64::MAX.to_string()));
    assert!(body.contains(&i64::MIN.to_string()));
    assert_safe_numbers(&serde_json::to_value(detail).unwrap());
    for field in [
        "partition",
        "fileName",
        "minKey",
        "maxKey",
        "extraFiles",
        "keyStatsMin",
        "keyStatsMax",
        "keyStatsNullCounts",
        "embeddedIndex",
    ] {
        checked(&i, field_request(&r, field));
    }
    let first = checked(&i, field_request(&r, "minKey"));
    assert_eq!(only_code(&first).len(), RAW_BYTES * 2);
    let mut next = field_request(&r, "minKey");
    next.raw_offset = RAW_BYTES as u32;
    assert_eq!(
        only_code(&checked(&i, next)),
        hex_of(&i.entries[0].file.min_key[RAW_BYTES..])
    );
}

#[test]
fn raw_windows_keep_exact_utf8_boundaries_and_label_control_bytes_as_hex() {
    let mut r = raw_request(0);
    let text = format!("{}中tail", "a".repeat(RAW_BYTES - 1));
    let first = code_window(
        &inspection(),
        &r,
        text.as_bytes(),
        "Captured source",
        BlockProvenance::SourceArtifact,
    )
    .unwrap();
    assert_eq!(
        only_code(&first).as_bytes(),
        &text.as_bytes()[..RAW_BYTES - 1]
    );
    r.raw_offset = (RAW_BYTES - 1) as u32;
    let second = code_window(
        &inspection(),
        &r,
        text.as_bytes(),
        "Captured source",
        BlockProvenance::SourceArtifact,
    )
    .unwrap();
    assert_eq!(only_code(&second), "中tail");
    r.raw_offset = RAW_BYTES as u32;
    assert!(
        code_window(
            &inspection(),
            &r,
            text.as_bytes(),
            "Captured source",
            BlockProvenance::SourceArtifact
        )
        .is_err()
    );
    let control = b"{\"validJsonString\":\"\x7f\"}";
    let page = code_window(
        &inspection(),
        &raw_request(0),
        control,
        "Captured source",
        BlockProvenance::SourceArtifact,
    )
    .unwrap();
    assert_eq!(only_code(&page), hex_of(control));
    assert!(
        serde_json::to_string(&page)
            .unwrap()
            .contains("captured source bytes")
    );
    let decoded = code_window(
        &inspection(),
        &PageRequest {
            section: Section::Schema,
            member: Some(0),
            field: Some("comment".into()),
            ..Default::default()
        },
        b"decoded comment",
        "Decoded value",
        BlockProvenance::DecoderNative,
    )
    .unwrap();
    assert!(
        serde_json::to_string(&decoded)
            .unwrap()
            .contains("Decoded field UTF-8")
    );
    assert!(
        !serde_json::to_string(&decoded)
            .unwrap()
            .contains("Original UTF-8")
    );
}

#[test]
fn lazy_outline_has_bounded_nodes_and_preserves_generated_routing() {
    let i = inspection();
    let r = PageRequest {
        section: Section::Files,
        outline: true,
        ..Default::default()
    };
    let (nodes, more) = outline(&i, &r).unwrap();
    assert_eq!(nodes.len(), 100);
    assert!(more.is_some());
    for node in nodes {
        let descriptor = node.deferred_page.unwrap();
        assert_eq!(descriptor.load.function_id, "paimon.page");
        let request = serde_json::from_value(descriptor.load.request).unwrap();
        checked(&i, request);
    }
    let next: PageRequest = serde_json::from_value(more.unwrap().request).unwrap();
    assert_eq!(next.offset, 100);
    assert_eq!(outline(&i, &next).unwrap().0.len(), 100);
}

#[test]
fn decoded_projection_writer_refuses_before_exceeding_its_cap_and_dv_borrows() {
    assert_eq!(
        json_bytes(&"x".repeat(MAX_DECODED_PROJECTION_BYTES - 2))
            .unwrap()
            .len(),
        MAX_DECODED_PROJECTION_BYTES
    );
    let error = json_bytes(&"x".repeat(MAX_DECODED_PROJECTION_BYTES)).unwrap_err();
    assert_eq!(error.code, "fieldProjectionTooLarge");
    let mut i = inspection();
    i.indexes[0].entries[0].deletion_vector_ranges = Some(
        (0..4096)
            .map(|_| {
                Some(DeletionVectorRange {
                    data_file_name: "x".repeat(80),
                    offset: 1,
                    length: 24,
                    cardinality: Some(1),
                })
            })
            .collect(),
    );
    assert_eq!(
        index_fields(&i.indexes[0].entries[0], "dvRanges")
            .unwrap_err()
            .code,
        "fieldProjectionTooLarge"
    );
}

#[test]
fn invalid_echoed_requests_and_no_snapshot_are_explicit() {
    let mut i = inspection();
    for r in [
        PageRequest {
            section: Section::Files,
            offset: 205,
            ..Default::default()
        },
        PageRequest {
            section: Section::Files,
            item: Some(u32::MAX),
            ..Default::default()
        },
        PageRequest {
            section: Section::Raw,
            member: Some(u32::MAX),
            ..Default::default()
        },
        PageRequest {
            section: Section::Manifests,
            member: Some(3),
            item: Some(u32::MAX),
            ..Default::default()
        },
        PageRequest {
            section: Section::Schema,
            member: Some(0),
            field: Some("unknown".into()),
            ..Default::default()
        },
        PageRequest {
            section: Section::Snapshot,
            raw_offset: 1,
            ..Default::default()
        },
    ] {
        assert!(
            project(
                &i,
                &overview_value(),
                &r,
                Err(Withheld::Rows("pure metadata fixture")),
                &|_| None,
                false,
            )
            .is_err()
        );
    }
    i.snapshot = None;
    i.snapshot_member = None;
    i.entries.clear();
    i.files = SnapshotFiles::default();
    let page = checked(&i, request(Section::Snapshot));
    assert!(
        serde_json::to_string(&page)
            .unwrap()
            .contains("No Snapshot")
    );
}

fn fact_account<'a>(page: &'a Page, label: &str) -> (&'a Value, Option<BlockProvenance>) {
    page.blocks
        .iter()
        .find_map(|block| match block {
            Block::KeyValues {
                rows, provenance, ..
            } => rows
                .iter()
                .find(|row| row.label == label)
                .map(|row| (&row.value, *provenance)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing fact {label}"))
}

fn next_window(page: &Page) -> PageRequest {
    let (value, provenance) = fact_account(page, "Next window");
    assert_eq!(provenance, Some(BlockProvenance::DecoderNative));
    let Value::Link {
        target: LinkTarget::DeferredPage { page },
        ..
    } = value
    else {
        panic!("next window must retain its generated page route")
    };
    assert_eq!(page.load.function_id, "paimon.page");
    serde_json::from_value(page.load.request.clone()).unwrap()
}

#[test]
fn typed_declarations_keep_exact_semantics_and_are_decoder_accounts() {
    let i = inspection();
    let cases = [
        (
            PageRequest {
                section: Section::Schema,
                member: Some(0),
                item: Some(0),
                ..Default::default()
            },
            "Field ID",
            Value::number(0),
        ),
        (
            request(Section::Snapshot),
            "Declared physical delta records (signed)",
            Value::number(-2),
        ),
        (
            PageRequest {
                section: Section::Manifests,
                member: Some(2),
                item: Some(0),
                ..Default::default()
            },
            "Declared added files",
            Value::number(205),
        ),
        (
            PageRequest {
                section: Section::Files,
                item: Some(0),
                ..Default::default()
            },
            "Declared bytes",
            Value::absent(format!(
                "{} bytes is outside the exact numeric range",
                i64::MAX
            )),
        ),
        (
            PageRequest {
                section: Section::Index,
                member: Some(4),
                item: Some(0),
                ..Default::default()
            },
            "Declared file bytes",
            Value::bytes(33),
        ),
    ];
    for (request, label, expected) in cases {
        let page = checked(&i, request);
        let (value, origin) = fact_account(&page, label);
        assert_eq!(value, &expected, "{label}");
        assert_eq!(
            origin,
            Some(BlockProvenance::DecoderNative),
            "{label} is decoded evidence, not stored source bytes"
        );
    }
    // The inventory lists a native capture account. Its rows are not raw file bytes.
    let inventory = checked(&i, request(Section::Raw));
    assert_eq!(rows(&inventory)[0][1], Value::text("schema/schema-test"));
    for section in [
        Section::Schema,
        Section::Manifests,
        Section::Files,
        Section::Index,
        Section::Raw,
    ] {
        let listing = checked(&i, request(section));
        for block in &listing.blocks {
            if let Block::Table { provenance, .. } = block {
                assert_eq!(*provenance, Some(BlockProvenance::DecoderNative));
            }
        }
    }
}

#[test]
fn raw_code_preserves_source_bytes_while_window_routing_and_source_observations_keep_their_origins()
{
    let mut i = inspection();
    let original = vec![0xa5; RAW_BYTES * 2 + 7];
    i.members[3] = member(
        "manifest/manifest-one",
        MemberKind::Manifest,
        original.clone(),
    );
    let first = checked(&i, raw_request(3));
    assert_eq!(first.id, "paimon-raw-member-3-byte-0");
    assert_eq!(only_code(&first), hex_of(&original[..RAW_BYTES]));
    for block in &first.blocks {
        match block {
            Block::Code { provenance, .. } => {
                assert_eq!(*provenance, Some(BlockProvenance::SourceArtifact))
            }
            Block::KeyValues {
                tool: Some(BlockTool::Properties),
                provenance,
                ..
            } => assert_eq!(*provenance, Some(BlockProvenance::ObservedRead)),
            Block::KeyValues { provenance, .. } => {
                assert_eq!(*provenance, Some(BlockProvenance::DecoderNative))
            }
            _ => panic!("unexpected raw-window account"),
        }
    }
    let next = next_window(&first);
    assert_eq!(next.section, Section::Raw);
    assert_eq!(next.member, Some(3));
    assert_eq!(next.raw_offset, RAW_BYTES as u32);
    assert_eq!(
        only_code(&checked(&i, next)),
        hex_of(&original[RAW_BYTES..RAW_BYTES * 2])
    );
    let json = checked(&i, raw_request(0));
    assert_eq!(
        only_code(&json).as_bytes(),
        &i.members[0].bytes[..RAW_BYTES]
    );
    assert!(json.blocks.iter().any(|block| matches!(
        block,
        Block::Code {
            provenance: Some(BlockProvenance::SourceArtifact),
            ..
        }
    )));
    let source = checked(&i, request(Section::Overview));
    assert_eq!(
        fact_account(&source, "Table root"),
        (
            &Value::path("/synthetic/table"),
            Some(BlockProvenance::ObservedRead)
        )
    );
}

#[test]
fn decoded_binary_and_text_windows_are_native_without_changing_value_or_route() {
    let mut i = inspection();
    let r = PageRequest {
        section: Section::Files,
        item: Some(0),
        field: Some("minKey".into()),
        ..Default::default()
    };
    let first = checked(&i, r);
    assert_eq!(first.id, "paimon-files-item-0-field-minKey-byte-0");
    assert_eq!(
        only_code(&first),
        hex_of(&i.entries[0].file.min_key[..RAW_BYTES])
    );
    for block in &first.blocks {
        match block {
            Block::KeyValues { provenance, .. } | Block::Code { provenance, .. } => {
                assert_eq!(*provenance, Some(BlockProvenance::DecoderNative))
            }
            _ => panic!("unexpected decoded-field account"),
        }
    }
    let next = next_window(&first);
    assert_eq!(next.section, Section::Files);
    assert_eq!(next.item, Some(0));
    assert_eq!(next.field.as_deref(), Some("minKey"));
    assert_eq!(next.raw_offset, RAW_BYTES as u32);
    assert_eq!(
        only_code(&checked(&i, next)),
        hex_of(&i.entries[0].file.min_key[RAW_BYTES..])
    );
    let comment = checked(
        &i,
        PageRequest {
            section: Section::Schema,
            member: Some(0),
            field: Some("comment".into()),
            ..Default::default()
        },
    );
    assert_eq!(only_code(&comment), "retained comment");
    let declared = json!({"type":"ROW","fields":[{"id":300,"name":"nested","type":"STRING"}]});
    i.schemas[0].schema.fields[0].logical_type = LogicalType::Constructed(declared.clone());
    let encoded = checked(
        &i,
        PageRequest {
            section: Section::Schema,
            member: Some(0),
            item: Some(0),
            field: Some("fieldType".into()),
            ..Default::default()
        },
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(only_code(&encoded)).unwrap(),
        declared
    );
    assert!(encoded.blocks.iter().all(|block| matches!(
        block,
        Block::KeyValues {
            provenance: Some(BlockProvenance::DecoderNative),
            ..
        } | Block::Code {
            provenance: Some(BlockProvenance::DecoderNative),
            ..
        }
    )));
}

#[test]
fn rows_action_follows_explicit_admission_projection_and_preserves_unmeasured_open() {
    let i = inspection();
    let overview = overview_value();
    let columns = prisena_plugin_sdk::document_support::columns_hint([
        ("id", ValueKind::Number),
        ("value", ValueKind::Text),
    ])
    .unwrap();
    let available = super::overview(&i, &overview, Ok(&columns));
    // The Rows block names the columns Preview reads (D23).
    assert!(available.blocks.iter().any(|block| matches!(block,
        Block::Rows { operation, columns_hint: Some(hint), .. }
            if operation.function_id == "paimon.preview" && *hint == columns)));
    // A Preview whose columns could not be named hints none.
    assert!(
        super::overview(&i, &overview, Ok(&[]))
            .blocks
            .iter()
            .any(|block| matches!(
                block,
                Block::Rows {
                    columns_hint: None,
                    ..
                }
            ))
    );
    let withheld = Withheld::Rows("table options");
    let unavailable = super::overview(&i, &overview, Err(withheld));
    assert!(
        !unavailable
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Rows { .. }))
    );
    // The Rows card names the withheld reads and says why (D19).
    assert!(unavailable.blocks.iter().any(|block| matches!(block,
        Block::KeyValues { title: Some(title), rows, tool: Some(BlockTool::Properties), .. }
            if title == "Rows" && rows.iter().any(|row| row.label == "Preview and Query"
                && row.value == Value::absent("Not supported for this table (table options)")))));
    // Either way the Open's caveats are stated as the Open Attempt's.
    for page in [&available, &unavailable] {
        assert!(page.blocks.iter().any(|block| matches!(block,
            Block::Warnings { items, scope, tool: Some(BlockTool::Properties), .. }
                if *items == overview.warnings && scope.as_deref() == Some("Open Attempt"))));
    }
    // The landing page names its read on its subject bar only while rows are
    // admitted; otherwise the Properties Tool states why.
    assert!(available.actions.iter().any(|action| matches!(action,
        Value::Link { label, target: LinkTarget::Rows { operation }, .. }
            if label == "Preview data" && operation.function_id == "paimon.preview")));
    assert!(unavailable.actions.is_empty());
    available.validate().unwrap();
    unavailable.validate().unwrap();
    // The Snapshot page counts no logical rows (D2) and says where they are
    // read, or why they are not.
    for (preview, expected) in [
        (Ok(&columns[..]), "Not counted; Preview reads them"),
        (
            Err(withheld),
            "Not supported for this table (table options)",
        ),
    ] {
        let page = project(
            &i,
            &overview,
            &request(Section::Snapshot),
            preview,
            &|_| None,
            false,
        )
        .unwrap();
        let rows = page
            .blocks
            .iter()
            .flat_map(|block| match block {
                Block::KeyValues { rows, .. } => rows.as_slice(),
                _ => &[],
            })
            .collect::<Vec<_>>();
        assert!(
            rows.iter().any(
                |row| row.label == "Logical table rows" && row.value == Value::absent(expected)
            ),
            "{expected}"
        );
    }
}

#[test]
fn withheld_reads_state_their_reason_and_lead_the_caveats() {
    // No row source: Preview and Query are both unavailable.
    let rows = Withheld::Rows("table options");
    assert_eq!(rows.reads(), "Preview and Query");
    assert_eq!(
        rows.caveat(),
        "Preview and Query are unavailable: not supported for this table (table options)."
    );
    // An admitted source Preview's columns refuse: Query still reads it.
    let preview = Withheld::Preview("Only tables of 1 to 16 columns are read");
    assert_eq!(preview.reads(), "Preview");
    assert_eq!(
        preview.caveat(),
        "Preview is unavailable: only tables of 1 to 16 columns are read."
    );
}

/// A page's one picture: its layout and bars (ADR-0177).
fn picture_of(page: &Page) -> Option<(KeyValuesLayout, &[KeyValueRow])> {
    let mut pictures = page.blocks.iter().filter_map(|block| match block {
        Block::KeyValues {
            layout: Some(layout),
            rows,
            ..
        } if layout.draws_bars() => Some((*layout, rows.as_slice())),
        _ => None,
    });
    let picture = pictures.next();
    assert!(pictures.next().is_none(), "{} draws one picture", page.id);
    picture
}

#[test]
fn landing_and_manifests_each_draw_one_picture_of_every_part() {
    let mut i = inspection();
    // The landing page draws its active files per LSM level after its figures.
    let landing = checked(&i, request(Section::Overview));
    let (layout, rows) = picture_of(&landing).expect("the landing page draws its picture");
    assert_eq!(layout, KeyValuesLayout::Bars);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].label, "Level 0");
    assert_eq!(rows[0].value, Value::count(205));
    assert!(rows[0].link.is_some());
    let picture_at = landing
        .blocks
        .iter()
        .position(|block| matches!(block, Block::KeyValues { layout: Some(layout), .. } if layout.draws_bars()))
        .unwrap();
    assert!(matches!(
        &landing.blocks[picture_at - 1],
        Block::KeyValues {
            layout: Some(KeyValuesLayout::Metrics),
            ..
        }
    ));
    // The Manifests page draws each declared manifest's records, opening the
    // captured records.
    let manifests = checked(&i, request(Section::Manifests));
    let (layout, rows) = picture_of(&manifests).expect("Manifests draws its picture");
    assert_eq!(layout, KeyValuesLayout::Bars);
    assert_eq!(rows[0].label, "Manifest #0");
    assert_eq!(rows[0].value, Value::count(205));
    let captured = PageRequest {
        section: Section::Manifests,
        member: Some(3),
        ..Default::default()
    };
    assert!(matches!(
        &rows[0].link,
        Some(LinkTarget::DeferredPage { page }) if page.id == identity(&captured)
    ));
    // A negative declaration is no bar, and its caption states nothing.
    i.lists[0].entries[0].num_deleted_files = -1;
    let manifests = checked(&i, request(Section::Manifests));
    let (_, rows) = picture_of(&manifests).unwrap();
    assert!(matches!(rows[0].value, Value::Absent { .. }));
    i.lists[0].entries[0].num_deleted_files = WIDE;
    let manifests = checked(&i, request(Section::Manifests));
    let (_, rows) = picture_of(&manifests).unwrap();
    assert!(rows[0].detail_parts.is_empty());
}

#[test]
fn a_long_run_of_parts_folds_into_bounded_means() {
    let parts = (0..600u64).collect::<Vec<_>>();
    let rows = bars(
        &parts,
        |n, part| KeyValueRow::new(format!("Part #{n}"), Value::count(*part)),
        |part| *part,
        |first, last, mean| {
            KeyValueRow::new(format!("Parts #{first}–#{last}"), Value::count(mean))
                .with_detail_parts(mean_of(last - first + 1, "parts"))
        },
    );
    assert_eq!(rows.len(), 200);
    assert!(rows.len() <= MAX_KEY_VALUE_ROWS);
    assert_eq!(rows[0].label, "Parts #0–#2");
    assert_eq!(rows[0].value, Value::count(1));
    assert_eq!(rows[199].label, "Parts #597–#599");
    assert_eq!(rows[199].value, Value::count(598));
    let few = bars(
        &parts[..3],
        |n, _| KeyValueRow::new(format!("Part #{n}"), Value::count(0)),
        |_| 0,
        |_, _, _| unreachable!(),
    );
    assert_eq!(few.len(), 3);
}

#[test]
fn pages_are_titled_by_their_subject_and_their_outline_rows_read_alike() {
    let mut i = inspection();
    let at = |section, member: Option<u32>, item: Option<u32>| PageRequest {
        section,
        member,
        item,
        ..Default::default()
    };
    let named = |i: &Inspection, request: &PageRequest| {
        (
            title(i, request),
            page_kind(i, request),
            level_icon(i, request),
        )
    };
    // A data file by its name, the very page a row annotation names.
    let file = file_request(7);
    assert_eq!(title(&i, &file), "data-7.parquet");
    assert_eq!(
        descriptor(&i, &file),
        file_page("bucket-0/data-7.parquet", 7)
    );
    // A schema by its id and a field by its name.
    let schema = &i.schemas[0].schema;
    assert_eq!(
        title(&i, &at(Section::Schema, Some(0), None)),
        format!("Schema {}", schema.id)
    );
    assert_eq!(
        title(&i, &at(Section::Schema, Some(0), Some(0))),
        schema.fields[0].name
    );
    // A manifest list's record references a manifest; a manifest's record
    // names a data file.
    assert_eq!(
        named(&i, &at(Section::Manifests, Some(2), None)),
        ("manifest-list-base".to_owned(), "Manifest list", MANIFEST)
    );
    assert_eq!(
        named(&i, &at(Section::Manifests, Some(2), Some(0))),
        ("manifest-one".to_owned(), "Manifest list record", MANIFEST)
    );
    assert_eq!(
        named(&i, &at(Section::Manifests, Some(3), None)),
        ("manifest-one".to_owned(), "Manifest", MANIFEST)
    );
    assert_eq!(
        named(&i, &at(Section::Manifests, Some(3), Some(4))),
        ("data-4.parquet".to_owned(), "Manifest record", DATA_FILE)
    );
    // An index manifest and its record, a captured member, and a field.
    assert_eq!(
        title(&i, &at(Section::Index, Some(4), None)),
        "index-manifest-one"
    );
    assert_eq!(
        title(&i, &at(Section::Index, Some(4), Some(0))),
        "index-one"
    );
    assert_eq!(title(&i, &at(Section::Raw, Some(1), None)), "snapshot-test");
    let mut field = file_request(7);
    field.field = Some("fileName".into());
    assert_eq!(title(&i, &field), "data-7.parquet · fileName");
    // Outline rows read as the pages they open are titled.
    for section in [
        Section::Files,
        Section::Manifests,
        Section::Index,
        Section::Raw,
    ] {
        let (nodes, _) = outline(
            &i,
            &PageRequest {
                section,
                outline: true,
                ..Default::default()
            },
        )
        .unwrap();
        for node in nodes {
            assert_eq!(
                Some(node.label.as_str()),
                node.deferred_page.as_ref().map(|page| page.title.as_str())
            );
        }
    }
    // A name no label holds keeps the subject's ordinal, as a row
    // annotation's target does.
    i.entries[7].file.file_name = "data\n7.parquet".into();
    assert_eq!(title(&i, &file), "Data file #7");
    assert_eq!(
        file_page("bucket-0/data\n7.parquet", 7).title,
        "Data file #7"
    );
    // A name that leaves a field no room keeps the ordinal with the field.
    i.entries[7].file.file_name = "x".repeat(250);
    assert_eq!(title(&i, &file).len(), 250);
    assert_eq!(title(&i, &field), "Data file #7 · fileName");
}

#[test]
fn projected_cards_draw_their_level_and_deletion_vector_ranges_are_bytes() {
    let i = inspection();
    let index = PageRequest {
        section: Section::Index,
        member: Some(4),
        item: Some(0),
        ..Default::default()
    };
    for request in [file_request(0), index.clone()] {
        let page = checked(&i, request);
        for block in &page.blocks {
            if let Block::KeyValues { icon, .. } | Block::Table { icon, .. } = block {
                assert_ne!(icon.as_deref(), Some(CARD), "{}", page.id);
            }
        }
    }
    let page = checked(&i, index);
    let Some(Block::Table { columns, rows, .. }) = page.blocks.iter().find(|block| {
        matches!(block, Block::Table { title: Some(title), .. }
            if title == "Declared deletion-vector ranges")
    }) else {
        panic!("the deletion-vector ranges")
    };
    assert_eq!(
        columns[2..4]
            .iter()
            .map(|column| column.kind)
            .collect::<Vec<_>>(),
        [ValueKind::Bytes, ValueKind::Bytes]
    );
    assert_eq!(rows[0][2..4], [Value::bytes(1), Value::bytes(24)]);
}

#[test]
fn the_landing_states_the_declared_table_in_the_properties_tool() {
    fn declared(page: &Page) -> Vec<(String, Value)> {
        page.blocks
            .iter()
            .find_map(|block| match block {
                Block::KeyValues {
                    title: Some(title),
                    rows,
                    tool: Some(BlockTool::Properties),
                    ..
                } if title == "Declared table" => Some(
                    rows.iter()
                        .map(|row| (row.label.clone(), row.value.clone()))
                        .collect(),
                ),
                _ => None,
            })
            .expect("the landing's declared table card")
    }
    // An append table: its kind, partitioning and storage options; no keys
    // or merge engine, which only a primary-key table has (D24).
    let mut i = inspection();
    let page = super::overview(&i, &overview_value(), Err(Withheld::Rows("fixture")));
    page.validate().unwrap();
    assert_eq!(
        declared(&page),
        [
            ("Table kind".to_owned(), Value::text("Append")),
            (
                "Partition keys".to_owned(),
                Value::absent("not partitioned")
            ),
            ("Bucket".to_owned(), Value::absent("not declared")),
            ("File format".to_owned(), Value::absent("not declared")),
            ("Deletion vectors".to_owned(), Value::absent("not declared")),
        ]
    );
    // A primary-key table states its keys in declared order and each declared
    // option as written.
    let schema = &mut i.schemas[0].schema;
    schema.primary_keys = vec!["id".into(), "dt".into()];
    schema.partition_keys = vec!["dt".into()];
    for (name, value) in [
        ("bucket", "4"),
        ("file.format", "parquet"),
        ("merge-engine", "partial-update"),
        ("deletion-vectors.enabled", "true"),
    ] {
        schema.options.insert(name.into(), value.into());
    }
    let page = super::overview(&i, &overview_value(), Err(Withheld::Rows("fixture")));
    page.validate().unwrap();
    assert_eq!(
        declared(&page),
        [
            ("Table kind".to_owned(), Value::text("Primary key")),
            ("Primary keys".to_owned(), Value::text("id, dt")),
            ("Partition keys".to_owned(), Value::text("dt")),
            ("Bucket".to_owned(), Value::text("4")),
            ("File format".to_owned(), Value::text("parquet")),
            ("Merge engine".to_owned(), Value::text("partial-update")),
            ("Deletion vectors".to_owned(), Value::text("true")),
        ]
    );
    // The card draws the table's mark, as the landing's cards do.
    assert!(page.blocks.iter().any(|block| matches!(block,
        Block::KeyValues { title: Some(title), icon: Some(icon), .. }
            if title == "Declared table" && icon == TARGET)));
}

#[test]
fn deeper_pages_open_with_figures_then_at_most_one_picture_then_details() {
    // Every deeper page reads as Parquet's layer pages do: a few figures, a
    // picture where it lists sized parts, then its details. Its declarations
    // without a way on are the Properties Tool's (D26).
    let i = inspection();
    let mut requests = vec![
        request(Section::Snapshot),
        request(Section::Schema),
        request(Section::Manifests),
        request(Section::Files),
        request(Section::Index),
        request(Section::Raw),
    ];
    let mut schema = request(Section::Schema);
    schema.member = Some(i.schemas[0].member as u32);
    requests.push(schema.clone());
    let mut field = schema.clone();
    field.item = Some(0);
    requests.push(field);
    let mut options = schema;
    options.field = Some("options".into());
    requests.push(options);
    let mut file = request(Section::Files);
    file.item = Some(i.files.active_indices[0] as u32);
    requests.push(file);
    let mut record = request(Section::Manifests);
    record.member = Some(i.lists[0].member as u32);
    record.item = Some(0);
    requests.push(record);
    let mut body = request(Section::Manifests);
    body.member = Some(i.manifests[0].member as u32);
    body.item = Some(0);
    requests.push(body);
    for request in requests {
        let page = checked(&i, request);
        assert!(
            matches!(
                page.blocks.first(),
                Some(Block::KeyValues {
                    layout: Some(KeyValuesLayout::Metrics),
                    rows,
                    ..
                }) if !rows.is_empty() && rows.iter().all(|row| row.detail.is_some())
            ),
            "{} opens with its figures",
            page.id
        );
        let pictures = page
            .blocks
            .iter()
            .filter(|block| {
                matches!(
                    block,
                    Block::KeyValues {
                        layout: Some(KeyValuesLayout::Bars | KeyValuesLayout::Series),
                        ..
                    }
                )
            })
            .count();
        assert!(pictures <= 1, "{}", page.id);
        for block in &page.blocks {
            if let Block::KeyValues {
                layout: None,
                tool: None,
                rows,
                title,
                ..
            } = block
            {
                assert!(
                    rows.iter()
                        .any(|row| matches!(row.value, Value::Link { .. })),
                    "{} draws {title:?} on the page without a way on",
                    page.id
                );
            }
        }
    }
    // The Data files listing draws the bytes each file declares.
    assert!(
        checked(&i, request(Section::Files))
            .blocks
            .iter()
            .any(|block| matches!(block,
                Block::KeyValues { title: Some(title), layout: Some(KeyValuesLayout::Series), rows, .. }
                    if title == "Declared bytes per data file" && !rows.is_empty()))
    );
    // A data file's figures are its entry's declarations.
    let mut file = request(Section::Files);
    file.item = Some(3);
    let page = checked(&i, file);
    let figures = match page.blocks.first() {
        Some(Block::KeyValues { rows, .. }) => rows,
        _ => unreachable!(),
    };
    assert_eq!(
        figures
            .iter()
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>(),
        ["Declared file bytes", "Declared rows", "Level", "Bucket"]
    );
    assert_eq!(figures[1].value, Value::absent("not declared"));
}
