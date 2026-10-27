use super::*;
use crate::partition::tests::measured;
use serde_json::json;
use std::convert::Infallible;

fn live() -> Result<(), Infallible> {
    Ok(())
}
fn schema(id: i64, fields: &[(i32, &str, &str)], primary: &[&str], partition: &[&str]) -> Schema {
    let fields: Vec<_> = fields
        .iter()
        .map(|(id, name, kind)| json!({"id":id,"name":name,"type":kind}))
        .collect();
    let highest = fields
        .iter()
        .map(|f| f["id"].as_i64().unwrap())
        .max()
        .unwrap();
    crate::json::parse_schema(
        &serde_json::to_vec(&json!({
            "version":3,"id":id,"fields":fields,"highestFieldId":highest,
            "primaryKeys":primary,"partitionKeys":partition,"options":{},"timeMillis":0
        }))
        .unwrap(),
        id,
        live,
    )
    .unwrap()
}
fn ordinary(id: i64) -> Schema {
    schema(
        id,
        &[(0, "id", "INT NOT NULL"), (1, "payload", "STRING")],
        &["id"],
        &[],
    )
}
fn sequence_schema(id: i64) -> Schema {
    let mut s = schema(
        id,
        &[
            (0, "id", "INT NOT NULL"),
            (1, "payload", "STRING"),
            (2, "version", "BIGINT NOT NULL"),
        ],
        &["id"],
        &[],
    );
    s.options.insert("sequence.field".into(), "version".into());
    s.options
        .insert("sequence.field.sort-order".into(), "descending".into());
    s
}
fn refused(selected: &Schema, original: &Schema, limits: Limits) -> Error<Infallible> {
    let (result, allocations) = measured(|| plan_file_fields(selected, original, limits, live));
    assert_eq!(allocations, 0);
    result.unwrap_err()
}
fn fixture_schemas(table: &str) -> Vec<Schema> {
    let bytes: &[&[u8]] = match table {
        "seq_asc" => &[include_bytes!(
            "../../../test-data/paimon-p5-logical-v1/tables/seq_asc/schema/schema-0"
        )],
        "seq_desc" => &[include_bytes!(
            "../../../test-data/paimon-p5-logical-v1/tables/seq_desc/schema/schema-0"
        )],
        "pk_evolution" => &[
            include_bytes!(
                "../../../test-data/paimon-p5-logical-v1/tables/pk_evolution/schema/schema-0"
            ),
            include_bytes!(
                "../../../test-data/paimon-p5-logical-v1/tables/pk_evolution/schema/schema-1"
            ),
            include_bytes!(
                "../../../test-data/paimon-p5-logical-v1/tables/pk_evolution/schema/schema-2"
            ),
            include_bytes!(
                "../../../test-data/paimon-p5-logical-v1/tables/pk_evolution/schema/schema-3"
            ),
            include_bytes!(
                "../../../test-data/paimon-p5-logical-v1/tables/pk_evolution/schema/schema-4"
            ),
        ],
        "pk_widening" => &[
            include_bytes!(
                "../../../test-data/paimon-p5-logical-v1/tables/pk_widening/schema/schema-0"
            ),
            include_bytes!(
                "../../../test-data/paimon-p5-logical-v1/tables/pk_widening/schema/schema-1"
            ),
        ],
        _ => panic!("finite literal fixture"),
    };
    bytes
        .iter()
        .enumerate()
        .map(|(id, bytes)| crate::json::parse_schema(bytes, id as i64, live).unwrap())
        .collect()
}
#[test]
fn all_four_tables_and_thirteen_actual_snapshot_original_schema_pairs_are_compatible() {
    let reports = [
        (
            "seq_asc",
            include_str!("../../../test-data/paimon-p5-logical-v1/observed/seq_asc.json"),
        ),
        (
            "seq_desc",
            include_str!("../../../test-data/paimon-p5-logical-v1/observed/seq_desc.json"),
        ),
        (
            "pk_evolution",
            include_str!("../../../test-data/paimon-p5-logical-v1/observed/pk_evolution.json"),
        ),
        (
            "pk_widening",
            include_str!("../../../test-data/paimon-p5-logical-v1/observed/pk_widening.json"),
        ),
    ];
    let mut snapshots = 0;
    let mut checked_pairs = 0;
    for (table, raw) in reports {
        let report: serde_json::Value = serde_json::from_str(raw).unwrap();
        let schemas = fixture_schemas(table);
        for observation in report["observations"].as_array().unwrap() {
            assert_eq!(observation["literalRowsPassed"], true);
            let target = &schemas[observation["schemaId"].as_u64().unwrap() as usize];
            for file in observation["officialMetadataActiveFiles"]
                .as_array()
                .unwrap()
            {
                let original = &schemas[file["schemaId"].as_u64().unwrap() as usize];
                let (result, allocations) =
                    measured(|| plan_file_fields(target, original, Limits::default(), live));
                assert_eq!(allocations, 0);
                let plan = result.unwrap();
                assert!(std::ptr::eq(plan.selected_schema(), target));
                assert!(std::ptr::eq(plan.original_schema(), original));
                assert_eq!(plan.reads().len(), target.fields.len());
                assert_eq!(plan.columns().len(), target.fields.len());
                assert_eq!(target.fields[plan.key_target()].name, "id");
                assert_eq!(original.fields[plan.key_file()].name, "id");
                if table == "seq_asc" {
                    assert_eq!(plan.user_sequence(), Some((2, Direction::Ascending)));
                } else if table == "seq_desc" {
                    assert_eq!(plan.user_sequence(), Some((2, Direction::Descending)));
                } else {
                    assert_eq!(plan.user_sequence(), None);
                }
                checked_pairs += 1;
            }
            snapshots += 1;
        }
    }
    assert_eq!(snapshots, 13);
    assert_eq!(checked_pairs, 35);
}
#[test]
fn evolution_maps_ids_across_rename_reorder_nullable_add_and_same_name_new_identity() {
    use FieldRead::*;
    let schemas = fixture_schemas("pk_evolution");
    let plan = plan_file_fields(&schemas[4], &schemas[0], Limits::default(), live).unwrap();
    assert_eq!(
        plan.reads(),
        &[
            Partition { partition_field: 0 },
            Identity { file_field: 1 },
            Identity { file_field: 5 },
            Identity { file_field: 2 },
            Identity { file_field: 3 },
            MissingNull,
            MissingNull,
        ]
    );
    assert_eq!(schemas[0].fields[4].id, 4);
    assert_eq!(schemas[0].fields[4].name, "retired");
    assert_eq!(schemas[4].fields[6].id, 7);
    assert_eq!(schemas[4].fields[6].name, "retired");
    let third = plan_file_fields(&schemas[4], &schemas[3], Limits::default(), live).unwrap();
    assert_eq!(
        third.reads(),
        &[
            Partition { partition_field: 0 },
            Identity { file_field: 1 },
            Identity { file_field: 2 },
            Identity { file_field: 3 },
            Identity { file_field: 4 },
            Identity { file_field: 5 },
            MissingNull,
        ]
    );
    let second = plan_file_fields(&schemas[2], &schemas[1], Limits::default(), live).unwrap();
    assert_eq!(second.reads()[2], Identity { file_field: 5 });
    assert_eq!(second.reads()[3], Identity { file_field: 2 });
    assert_eq!(
        second.columns()[2],
        Column {
            kind: Kind::Boolean,
            nullable: true
        }
    );
}
#[test]
fn only_int_to_bigint_changes_target_kind_and_never_relabels_original_schema() {
    let schemas = fixture_schemas("pk_widening");
    let plan = plan_file_fields(&schemas[1], &schemas[0], Limits::default(), live).unwrap();
    assert_eq!(
        plan.reads(),
        &[
            FieldRead::Identity { file_field: 0 },
            FieldRead::IntToBigInt { file_field: 1 }
        ]
    );
    assert_eq!(
        plan.columns()[1],
        Column {
            kind: Kind::BigInt,
            nullable: true
        }
    );
    assert_eq!(
        plan.original_schema().fields[1].logical_type,
        LogicalType::Scalar("INT".into())
    );
    let first = plan_file_fields(&schemas[0], &schemas[0], Limits::default(), live).unwrap();
    assert_eq!(first.reads()[1], FieldRead::Identity { file_field: 1 });
    assert_eq!(first.columns()[1].kind, Kind::Int);
    let mut target = schemas[0].clone();
    target.id = 2;
    assert_eq!(
        refused(&target, &schemas[1], Limits::default()),
        Error::Unsupported(Refusal::TypeChange)
    );
}
#[test]
fn dropped_fields_need_no_target_slot_but_ambiguous_missing_ids_and_nullability_refuse() {
    let original = ordinary(0);
    let mut dropped = schema(1, &[(0, "id", "INT NOT NULL")], &["id"], &[]);
    dropped.highest_field_id = 1;
    assert_eq!(
        plan_file_fields(&dropped, &original, Limits::default(), live)
            .unwrap()
            .reads(),
        &[FieldRead::Identity { file_field: 0 }]
    );
    let old = schema(
        0,
        &[(0, "id", "INT NOT NULL"), (3, "other", "STRING")],
        &["id"],
        &[],
    );
    let target = schema(
        1,
        &[(0, "id", "INT NOT NULL"), (1, "unknown_old_id", "STRING")],
        &["id"],
        &[],
    );
    let mut target = target;
    target.highest_field_id = 3;
    assert_eq!(
        refused(&target, &old, Limits::default()),
        Error::Unsupported(Refusal::MissingField)
    );
    let nonnull = schema(
        1,
        &[(0, "id", "INT NOT NULL"), (2, "new", "STRING NOT NULL")],
        &["id"],
        &[],
    );
    assert_eq!(
        refused(&nonnull, &original, Limits::default()),
        Error::Unsupported(Refusal::MissingField)
    );
    let changed = schema(
        1,
        &[(0, "id", "INT NOT NULL"), (1, "payload", "STRING NOT NULL")],
        &["id"],
        &[],
    );
    assert_eq!(
        refused(&changed, &original, Limits::default()),
        Error::Unsupported(Refusal::NullabilityChange)
    );
    let mut reverse = original.clone();
    reverse.id = 2;
    assert_eq!(
        refused(&reverse, &changed, Limits::default()),
        Error::Unsupported(Refusal::NullabilityChange)
    );
}
#[test]
fn sparse_field_ids_do_not_inflate_storage_or_allocate_by_identity() {
    let original = schema(
        0,
        &[(0, "id", "INT NOT NULL"), (1 << 28, "old", "STRING")],
        &["id"],
        &[],
    );
    let selected = schema(
        1,
        &[
            (1 << 29, "new", "STRING"),
            (0, "id", "INT NOT NULL"),
            (1 << 28, "renamed", "STRING"),
        ],
        &["id"],
        &[],
    );
    let (result, allocations) =
        measured(|| plan_file_fields(&selected, &original, Limits::default(), live));
    assert_eq!(allocations, 0);
    let plan = result.unwrap();
    assert_eq!(
        plan.reads(),
        &[
            FieldRead::MissingNull,
            FieldRead::Identity { file_field: 0 },
            FieldRead::Identity { file_field: 1 }
        ]
    );
    assert_eq!(plan.key_target(), 1);
    assert_eq!(plan.key_file(), 0);
    assert_eq!(working_storage_bytes(), size_of::<FixedStorage<'_>>());
    assert!(working_storage_bytes() <= 4096);
}
#[test]
fn both_explicit_user_directions_reorder_by_identity_and_preserve_existing_merge_choice() {
    let original = sequence_schema(0);
    for (text, direction) in [
        ("ascending", Direction::Ascending),
        ("descending", Direction::Descending),
    ] {
        let mut original = original.clone();
        original
            .options
            .insert("sequence.field.sort-order".into(), text.into());
        let mut selected = original.clone();
        selected.id = 1;
        selected.fields.swap(0, 2);
        let plan = plan_file_fields(&selected, &original, Limits::default(), live).unwrap();
        assert_eq!(plan.user_sequence(), Some((0, direction)));
        assert_eq!(plan.reads()[0], FieldRead::Identity { file_field: 2 });
        // This module returns a field/direction choice, never a replacement
        // internal sequence or a value comparator/NULL fallback.
        let one = [plan.user_sequence().unwrap().0];
        let sequence = crate::merge::Sequence::UserFields {
            fields: &one,
            direction,
        };
        assert!(matches!(
            sequence,
            crate::merge::Sequence::UserFields { fields: [0], .. }
        ));
    }
}
#[test]
fn wrong_missing_multiple_and_historically_changed_user_sequence_never_fall_back() {
    for (field, direction, reason) in [
        ("version", "sideways", Refusal::SequenceConfiguration),
        ("missing", "ascending", Refusal::SequenceField),
        ("version,payload", "ascending", Refusal::SequenceField),
        ("", "ascending", Refusal::SequenceField),
        ("payload", "ascending", Refusal::SequenceType),
    ] {
        let mut s = sequence_schema(0);
        s.options.insert("sequence.field".into(), field.into());
        s.options
            .insert("sequence.field.sort-order".into(), direction.into());
        assert_eq!(
            refused(&s, &s, Limits::default()),
            Error::Unsupported(reason)
        );
    }
    for removed in ["sequence.field", "sequence.field.sort-order"] {
        let mut s = sequence_schema(0);
        s.options.remove(removed);
        assert_eq!(
            refused(&s, &s, Limits::default()),
            Error::Unsupported(Refusal::SequenceConfiguration)
        );
    }
    let original = sequence_schema(0);
    let mut selected = original.clone();
    selected.id = 1;
    selected
        .options
        .insert("sequence.field.sort-order".into(), "ascending".into());
    assert_eq!(
        refused(&selected, &original, Limits::default()),
        Error::Unsupported(Refusal::OptionsChanged)
    );
    let mut selected = original.clone();
    selected.id = 1;
    selected.fields[2].id = 3;
    selected.highest_field_id = 3;
    assert_eq!(
        refused(&selected, &original, Limits::default()),
        Error::Unsupported(Refusal::SequenceConfiguration)
    );
    let mut old_int = original.clone();
    old_int.fields[2].logical_type = LogicalType::Scalar("INT NOT NULL".into());
    let mut selected = original.clone();
    selected.id = 1;
    assert_eq!(
        refused(&selected, &old_int, Limits::default()),
        Error::Unsupported(Refusal::SequenceType)
    );
}
#[test]
fn key_and_partition_name_identity_type_order_changes_refuse() {
    let original = schema(
        0,
        &[
            (0, "p", "STRING NOT NULL"),
            (1, "id", "INT NOT NULL"),
            (2, "value", "STRING"),
        ],
        &["p", "id"],
        &["p"],
    );
    let mut variants = Vec::new();
    let mut s = original.clone();
    s.id = 1;
    s.primary_keys.swap(0, 1);
    variants.push(s);
    let mut s = original.clone();
    s.id = 1;
    s.fields[0].name = "q".into();
    s.primary_keys[0] = "q".into();
    s.partition_keys[0] = "q".into();
    variants.push(s);
    let mut s = original.clone();
    s.id = 1;
    s.fields[1].id = 3;
    s.highest_field_id = 3;
    variants.push(s);
    let mut s = original.clone();
    s.id = 1;
    s.fields[1].logical_type = LogicalType::Scalar("BIGINT NOT NULL".into());
    variants.push(s);
    let mut s = original.clone();
    s.id = 1;
    s.partition_keys.clear();
    variants.push(s);
    for s in variants {
        assert!(matches!(
            refused(&s, &original, Limits::default()),
            Error::Unsupported(_)
        ));
    }
    let mut duplicate = original.clone();
    duplicate.primary_keys.push("id".into());
    assert_eq!(
        refused(&duplicate, &original, Limits::default()),
        Error::Invalid("duplicate primary key")
    );
    let mut unknown = original.clone();
    unknown.partition_keys[0] = "absent".into();
    assert_eq!(
        refused(&unknown, &original, Limits::default()),
        Error::Invalid("missing partition field")
    );
}
#[test]
fn malformed_order_identity_scalar_and_same_schema_layout_refuse_without_storage() {
    let original = ordinary(0);
    let mut variants = Vec::new();
    let mut s = original.clone();
    s.id = -1;
    variants.push(s);
    let mut s = original.clone();
    s.fields[1].id = 0;
    variants.push(s);
    let mut s = original.clone();
    s.fields[1].id = KEY_BASE;
    s.highest_field_id = KEY_BASE;
    variants.push(s);
    let mut s = original.clone();
    s.fields[1].name = "id".into();
    variants.push(s);
    let mut s = original.clone();
    s.fields[1].name = "bad\nname".into();
    variants.push(s);
    let mut s = original.clone();
    s.highest_field_id = 0;
    variants.push(s);
    let mut s = original.clone();
    s.fields[1].name = "renamed_without_new_schema_id".into();
    variants.push(s);
    for s in variants {
        assert!(matches!(
            refused(&s, &original, Limits::default()),
            Error::Invalid(_)
        ));
    }
    let mut later = original.clone();
    later.id = 2;
    assert_eq!(
        refused(&original, &later, Limits::default()),
        Error::Invalid("Schema order")
    );
    let mut later = original.clone();
    later.highest_field_id = 3;
    assert_eq!(
        refused(&original, &later, Limits::default()),
        Error::Invalid("Schema order")
    );
    let mut unsupported = original.clone();
    unsupported.fields[1].logical_type =
        LogicalType::Constructed(json!({"type":"ARRAY","element":"STRING"}));
    assert_eq!(
        refused(&unsupported, &original, Limits::default()),
        Error::Unsupported(Refusal::LogicalType)
    );
    let mut unsupported = original.clone();
    unsupported.version = 4;
    assert_eq!(
        refused(&unsupported, &original, Limits::default()),
        Error::Unsupported(Refusal::Version)
    );
}
#[test]
fn every_limit_has_exact_and_one_less_checks_and_widening_refuses() {
    let original = sequence_schema(0);
    let mut selected = original.clone();
    selected.id = 1;
    selected.fields.swap(0, 2);
    selected.fields.push(crate::json::SchemaField {
        id: 3,
        name: "new".into(),
        logical_type: LogicalType::Scalar("BIGINT".into()),
        description: None,
    });
    selected.highest_field_id = 3;
    let used = plan_file_fields(&selected, &original, Limits::default(), live)
        .unwrap()
        .charged_work_steps();
    let exact = Limits {
        max_columns: 4,
        max_name_bytes: "sequence.field.sort-order".len(),
        max_type_bytes: "BIGINT NOT NULL".len(),
        max_options: 2,
        max_option_bytes: "descending".len(),
        max_work_steps: used,
    };
    assert_eq!(
        plan_file_fields(&selected, &original, exact, live)
            .unwrap()
            .charged_work_steps(),
        used
    );
    for axis in 0..6 {
        let mut l = exact;
        match axis {
            0 => l.max_columns -= 1,
            1 => l.max_name_bytes -= 1,
            2 => l.max_type_bytes -= 1,
            3 => l.max_options -= 1,
            4 => l.max_option_bytes -= 1,
            _ => l.max_work_steps -= 1,
        }
        assert!(matches!(refused(&selected, &original, l), Error::Limit(_)));
    }
    let hard = Limits::default();
    for axis in 0..6 {
        let mut l = hard;
        match axis {
            0 => l.max_columns = usize::MAX,
            1 => l.max_name_bytes = usize::MAX,
            2 => l.max_type_bytes = usize::MAX,
            3 => l.max_options = usize::MAX,
            4 => l.max_option_bytes = usize::MAX,
            _ => l.max_work_steps = u64::MAX,
        }
        assert_eq!(refused(&selected, &original, l), Error::Invalid("limits"));
    }
}
#[test]
fn every_observed_checkpoint_preserves_typed_interruption_and_allocates_no_plan() {
    let schemas = fixture_schemas("pk_evolution");
    let mut count = 0;
    plan_file_fields(&schemas[4], &schemas[0], Limits::default(), || {
        count += 1;
        Ok::<_, usize>(())
    })
    .unwrap();
    for stop in 0..count {
        let mut ordinal = 0;
        let (result, allocations) = measured(|| {
            plan_file_fields(&schemas[4], &schemas[0], Limits::default(), || {
                let current = ordinal;
                ordinal += 1;
                if current == stop { Err(stop) } else { Ok(()) }
            })
        });
        assert_eq!(result.unwrap_err(), Error::Interrupted(stop));
        assert_eq!(ordinal, stop + 1);
        assert_eq!(allocations, 0);
    }
}
#[test]
fn original_owning_interruption_is_not_reconstructed() {
    let original = ordinary(0);
    let mut cause = Some(Box::new(77_u64));
    let pointer = &**cause.as_ref().unwrap() as *const u64;
    let (result, allocations) = measured(|| {
        plan_file_fields(&original, &original, Limits::default(), || {
            Err::<(), _>(cause.take().unwrap())
        })
    });
    match result {
        Err(Error::Interrupted(cause)) => {
            assert_eq!(&*cause as *const u64, pointer);
            assert_eq!(*cause, 77);
        }
        _ => panic!("lost original cause"),
    }
    assert_eq!(allocations, 0);
}

#[test]
fn nullable_bigint_sequence_declarations_keep_data_null_checks_deferred() {
    let mut s = sequence_schema(0);
    s.fields[2].logical_type = LogicalType::Scalar("BIGINT".into());
    let (result, allocations) = measured(|| plan_file_fields(&s, &s, Limits::default(), live));
    let plan = result.unwrap();
    assert_eq!(allocations, 0);
    assert_eq!(plan.user_sequence(), Some((2, Direction::Descending)));
    assert_eq!(
        plan.columns()[2],
        Column {
            kind: Kind::BigInt,
            nullable: true
        }
    );
    // No row/value constructor is part of this interface: every actual NULL
    // must still be refused by native/merge before any logical row publication.
}
