use super::*;
use crate::budget::WorkingLedger;
use std::sync::Arc;

#[derive(Default)]
struct Input {
    stop: bool,
}
impl DeltaInput for Input {
    type Error = &'static str;
    fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
        Err("no I/O")
    }
    fn capture(&mut self, _: &str, _: usize) -> Result<Arc<[u8]>, Self::Error> {
        Err("no I/O")
    }
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        if self.stop {
            Err("original-stop")
        } else {
            Ok(())
        }
    }
}
fn fields() -> AddFields {
    AddFields {
        path: "part.parquet".into(),
        size: 4,
        modification_time: Some(3),
        data_change: true,
        partition_values: BTreeMap::new(),
        dv: None,
        stats_raw: Some("{\"numRecords\":3}".into()),
        tags: Some(BTreeMap::from([("tag".into(), None)])),
        base_row_id: Some(7),
        default_row_commit_version: Some(8),
        clustering_provider: Some("liquid".into()),
    }
}
#[test]
fn json_and_typed_adds_share_semantics_without_manufacturing_json_rows() {
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut input = Input::default();
    let origin = DeltaActionOrigin::Json {
        version: 2,
        line: 3,
    };
    let typed = add(fields(), origin.clone(), &mut input, &mut meter).unwrap();
    // Trusted semantic fixture, not a source-admission test.
    let raw = serde_json::json!({"path":"part.parquet","size":4,"modificationTime":3,"dataChange":true,"partitionValues":{},"stats":"{\"numRecords\":3}","tags":{"tag":null},"baseRowId":7,"defaultRowCommitVersion":8,"clusteringProvider":"liquid"});
    let DeltaAction::Add(json) = from_json("add", raw, origin, &mut input, &mut meter).unwrap()
    else {
        panic!("add")
    };
    assert_eq!(typed, json);
    assert_eq!(typed.added_version, Some(2));
    assert_eq!(typed.declared_records, Some(3));
    let cp = add(
        fields(),
        DeltaActionOrigin::Checkpoint {
            version: 10,
            member: 0,
            row: 4,
        },
        &mut input,
        &mut meter,
    )
    .unwrap();
    assert_eq!(cp.added_version, None);
    assert_eq!(cp.identity, typed.identity);
}
#[test]
fn direct_string_option_has_measurable_capacity_without_a_fresh_object_claim() {
    let value = DeltaJsonValue::string("parquet-cell".into());
    assert_eq!(value.as_str(), Some("parquet-cell"));
}
#[test]
fn deletion_vector_identity_excludes_observed_size_cardinality_and_max_row_index() {
    let make = |size, cardinality, max_row_index| {
        Some(DvFields {
            storage_type: "u".into(),
            path_or_inline: "vBn[lx{q8@P<9BNH/isA".into(),
            offset: Some(2),
            size_in_bytes: size,
            cardinality,
            max_row_index,
        })
    };
    let a = dv::<&str>(make(4, 1, Some(7)), &DeltaOpenBudget::default())
        .unwrap()
        .unwrap();
    let b = dv::<&str>(make(8, 2, Some(9)), &DeltaOpenBudget::default())
        .unwrap()
        .unwrap();
    assert_eq!(a.identity, b.identity);
    assert_eq!(a.max_row_index, Some(7));
    assert_eq!(b.max_row_index, Some(9));
    assert!(
        dv::<&str>(
            Some(DvFields {
                storage_type: "i".into(),
                path_or_inline: "00000".into(),
                offset: Some(0),
                size_in_bytes: 1,
                cardinality: 0,
                max_row_index: None
            }),
            &DeltaOpenBudget::default()
        )
        .is_err()
    );
}
#[test]
fn shared_constructor_preserves_original_interrupt_and_validates_real_stats_json() {
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    assert!(matches!(
        add(
            fields(),
            DeltaActionOrigin::Json {
                version: 0,
                line: 1
            },
            &mut Input { stop: true },
            &mut meter
        ),
        Err(DeltaError::Input("original-stop"))
    ));
    let mut bad = fields();
    bad.stats_raw = Some("{\"numRecords\":1,\"numRecords\":2}".into());
    assert!(matches!(
        add(
            bad,
            DeltaActionOrigin::Checkpoint {
                version: 10,
                member: 0,
                row: 0
            },
            &mut Input::default(),
            &mut meter
        ),
        Err(DeltaError::Json { .. })
    ));
}
#[test]
fn checkpoint_member_debug_never_dumps_its_raw_body() {
    let member = DeltaCheckpointMember {
        relative_path: "_delta_log/a.parquet".into(),
        bytes: Arc::from(b"secret-body".as_slice()),
        declared_size: 11,
        role: DeltaCheckpointMemberRole::Root,
        part: None,
        encoding: DeltaCheckpointEncoding::Parquet,
        action_count: 1,
        physical_stats: Some(DeltaCheckpointPhysicalStats {
            rows: 1,
            ..Default::default()
        }),
        unprojected_fields: vec!["add.stats_parsed".into()],
    };
    let debug = format!("{member:?}");
    assert!(debug.contains("bytes: 11"));
    assert!(!debug.contains("secret-body"));
}

fn metadata_value() -> Value {
    serde_json::json!({"id":"table","format":{"provider":"parquet","options":{}},"schemaString":"{\"type\":\"struct\",\"fields\":[]}","partitionColumns":[],"configuration":{}})
}
#[test]
fn required_json_metadata_maps_and_partition_list_never_default_absent_or_null() {
    for pointer in ["/partitionColumns", "/configuration", "/format/options"] {
        for null in [false, true] {
            let budget = DeltaOpenBudget::default();
            let ledger = WorkingLedger::new(&budget);
            let mut meter = Meter::new(&budget, &ledger);
            let mut value = metadata_value();
            if null {
                *value.pointer_mut(pointer).unwrap() = Value::Null;
            } else {
                let (parent, key) = pointer.rsplit_once('/').unwrap();
                let parent = if parent.is_empty() {
                    &mut value
                } else {
                    value.pointer_mut(parent).unwrap()
                };
                parent.as_object_mut().unwrap().remove(key);
            }
            assert!(
                from_json(
                    "metaData",
                    value,
                    DeltaActionOrigin::Json {
                        version: 0,
                        line: 1
                    },
                    &mut Input::default(),
                    &mut meter
                )
                .is_err(),
                "{pointer} null={null}"
            );
        }
    }
    for (pointer, value) in [
        ("/configuration", serde_json::json!({"bad":null})),
        ("/format/options", serde_json::json!({"bad":3})),
    ] {
        let budget = DeltaOpenBudget::default();
        let ledger = WorkingLedger::new(&budget);
        let mut meter = Meter::new(&budget, &ledger);
        let mut metadata = metadata_value();
        *metadata.pointer_mut(pointer).unwrap() = value;
        assert!(
            from_json(
                "metaData",
                metadata,
                DeltaActionOrigin::Json {
                    version: 0,
                    line: 1
                },
                &mut Input::default(),
                &mut meter
            )
            .is_err()
        );
    }
}
#[test]
fn required_file_fields_refuse_missing_or_null_and_typed_scalar_absence() {
    for field in ["partitionValues", "modificationTime"] {
        for null in [false, true] {
            let budget = DeltaOpenBudget::default();
            let ledger = WorkingLedger::new(&budget);
            let mut meter = Meter::new(&budget, &ledger);
            let mut value = serde_json::json!({"path":"p.parquet","size":1,"modificationTime":0,"dataChange":false,"partitionValues":{}});
            if null {
                value[field] = Value::Null;
            } else {
                value.as_object_mut().unwrap().remove(field);
            }
            assert!(
                from_json(
                    "add",
                    value,
                    DeltaActionOrigin::Json {
                        version: 0,
                        line: 1
                    },
                    &mut Input::default(),
                    &mut meter
                )
                .is_err()
            );
        }
    }
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    for value in [
        serde_json::json!({"path":"p.parquet"}),
        serde_json::json!({"path":"p.parquet","dataChange":null}),
    ] {
        assert!(
            from_json(
                "remove",
                value,
                DeltaActionOrigin::Json {
                    version: 0,
                    line: 1
                },
                &mut Input::default(),
                &mut meter
            )
            .is_err()
        );
    }
    let mut fields = fields();
    fields.modification_time = None;
    assert!(
        add(
            fields,
            DeltaActionOrigin::Checkpoint {
                version: 10,
                member: 0,
                row: 0
            },
            &mut Input::default(),
            &mut meter
        )
        .is_err()
    );
    let remove_fields = RemoveFields {
        path: "p.parquet".into(),
        dv: None,
        deletion_timestamp: None,
        data_change: None,
        extended_file_metadata: None,
        size: None,
        stats_raw: None,
        partition_values: BTreeMap::new(),
        tags: BTreeMap::new(),
        base_row_id: None,
        default_row_commit_version: None,
    };
    assert!(
        remove(
            remove_fields,
            DeltaActionOrigin::Checkpoint {
                version: 10,
                member: 0,
                row: 0
            },
            &mut Input::default(),
            &mut meter
        )
        .is_err()
    );
}
#[test]
fn protocol_feature_presence_obeys_versions_without_rejecting_future_inspection() {
    for (reader, writer, readers, writers, valid) in [
        (1, 2, None, None, true),
        (1, 2, Some(Vec::new()), None, false),
        (1, 2, None, Some(Vec::new()), false),
        (3, 7, None, Some(Vec::new()), false),
        (3, 7, Some(Vec::new()), None, false),
        (3, 7, Some(Vec::new()), Some(Vec::new()), true),
        (
            99,
            99,
            Some(vec!["future".to_owned()]),
            Some(Vec::new()),
            true,
        ),
    ] {
        let budget = DeltaOpenBudget::default();
        let ledger = WorkingLedger::new(&budget);
        let mut meter = Meter::new(&budget, &ledger);
        let result = protocol::<&str>(
            ProtocolFields {
                reader,
                writer,
                reader_features: readers,
                writer_features: writers,
            },
            &mut meter,
        );
        assert_eq!(result.is_ok(), valid, "reader{reader}/writer{writer}");
    }
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let DeltaAction::Txn(transaction) = from_json(
        "txn",
        serde_json::json!({"appId":"app","version":-1}),
        DeltaActionOrigin::Json {
            version: 0,
            line: 1,
        },
        &mut Input::default(),
        &mut meter,
    )
    .unwrap() else {
        panic!("txn")
    };
    assert_eq!(transaction.version, -1);
}

#[test]
fn original_json_add_optional_tags_preserve_missing_null_empty_and_nullable_entries() {
    for (tags, expected) in [
        (None, None),
        (Some(serde_json::Value::Null), None),
        (Some(serde_json::json!({})), Some(BTreeMap::new())),
        (
            Some(serde_json::json!({"k":null})),
            Some(BTreeMap::from([("k".to_owned(), None)])),
        ),
    ] {
        let budget = DeltaOpenBudget::default();
        let ledger = WorkingLedger::new(&budget);
        let mut meter = Meter::new(&budget, &ledger);
        let mut input = Input::default();
        let mut source = serde_json::json!({"path":"part.parquet","size":4,"modificationTime":3,"dataChange":true,"partitionValues":{}});
        if let Some(tags) = tags {
            source["tags"] = tags;
        }
        let DeltaAction::Add(actual) = from_json(
            "add",
            source,
            DeltaActionOrigin::Json {
                version: 0,
                line: 1,
            },
            &mut input,
            &mut meter,
        )
        .unwrap() else {
            panic!("real Add constructor");
        };
        assert_eq!(actual.tags, expected);
    }
}
