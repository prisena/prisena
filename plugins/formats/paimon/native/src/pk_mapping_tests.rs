use super::super::pk_cache::Work;
use super::*;
use parquet::schema::parser::parse_message_type;
use std::{convert::Infallible, sync::Arc};

fn bind(
    physical: &SchemaDescriptor,
    logical: &json::Schema,
    key: usize,
    stored: i32,
) -> Result<Bound, Error<Infallible>> {
    super::bind(
        physical,
        logical,
        key,
        stored,
        &mut Work::new(192 * 1024 * 1024).unwrap(),
        &mut || Ok(()),
    )
}

fn logical() -> json::Schema {
    json::parse_schema(
        include_bytes!("../../../../../test-data/paimon-standard-v1/pk_mor/schema/schema-0"),
        0,
        || Ok::<_, ()>(()),
    )
    .unwrap()
}
fn physical(text: &str) -> SchemaDescriptor {
    SchemaDescriptor::new(Arc::new(parse_message_type(text).unwrap()))
}
const ORIGINAL: &str = "message paimon_schema { required int32 _KEY_id = 1073741823; required int64 _SEQUENCE_NUMBER = 2147483646; required int32 _VALUE_KIND (INTEGER(8,true)) = 2147483645; required int32 id = 0; optional binary value (STRING) = 1; }";

#[test]
fn all_eight_official_physical_schemas_bind_exact_hidden_and_value_ids() {
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../test-data/paimon-pk-oracle-v1/oracle.json"
    ))
    .unwrap();
    let logical = logical();
    let mut count = 0;
    for file in oracle["physicalFiles"].as_array().unwrap() {
        let descriptor = physical(file["schemaText"].as_str().unwrap());
        let bound = bind(&descriptor, &logical, 0, 1_073_741_823).unwrap();
        assert_eq!(bound.mapping.key, 0);
        assert_eq!(bound.mapping.sequence, 1);
        assert_eq!(bound.mapping.kind, 2);
        assert_eq!(&bound.mapping.values[..2], &[3, 4]);
        assert_eq!(&bound.selected[..5], &[0, 1, 2, 3, 4]);
        assert_eq!(bound.column_count, 2);
        assert_eq!(bound.key_column, 0);
        count += 1;
    }
    assert_eq!(count, 8);
}

#[test]
fn reordered_physical_positions_keep_exact_original_repetition_and_identity() {
    let descriptor = physical(
        "message p { optional binary value (STRING) = 1; required int32 _VALUE_KIND (INTEGER(8,true)) = 2147483645; required int32 id = 0; required int32 _KEY_id = 1073741823; required int64 _SEQUENCE_NUMBER = 2147483646; }",
    );
    let bound = bind(&descriptor, &logical(), 0, 1_073_741_823).unwrap();
    assert_eq!(
        (
            bound.mapping.key,
            bound.mapping.sequence,
            bound.mapping.kind
        ),
        (3, 4, 1)
    );
    assert_eq!(&bound.mapping.values[..2], &[2, 0]);
    assert!(!bound.columns[0].nullable);
}

#[test]
fn ordinary_physical_repetition_matches_original_schema_in_both_directions() {
    for (from, to) in [
        ("required int32 id = 0", "optional int32 id = 0"),
        (
            "optional binary value (STRING) = 1",
            "required binary value (STRING) = 1",
        ),
    ] {
        assert_eq!(
            bind(
                &physical(&ORIGINAL.replace(from, to)),
                &logical(),
                0,
                1_073_741_823
            )
            .err(),
            Some(Error::Schema),
            "original nullable/nonnullable repetition: {from} -> {to}",
        );
    }
}

#[test]
fn malformed_hidden_ids_types_names_nullability_and_foreign_fields_refuse() {
    let declared = logical();
    for (from, to) in [
        ("_KEY_id", "_KEY_other"),
        ("1073741823", "1073741824"),
        ("required int32 _KEY_id", "optional int32 _KEY_id"),
        (
            "required int64 _SEQUENCE_NUMBER",
            "required int32 _SEQUENCE_NUMBER",
        ),
        ("2147483646", "2147483644"),
        ("INTEGER(8,true)", "INTEGER(8,false)"),
        ("INTEGER(8,true)", "INTEGER(16,true)"),
        ("required int32 _VALUE_KIND", "optional int32 _VALUE_KIND"),
        (
            "optional binary value (STRING) = 1",
            "optional binary value (STRING) = 2",
        ),
        ("required int32 id = 0", "required int64 id = 0"),
    ] {
        assert!(
            bind(
                &physical(&ORIGINAL.replace(from, to)),
                &declared,
                0,
                1_073_741_823
            )
            .is_err(),
            "{from} -> {to}"
        );
    }
}

#[test]
fn thirty_two_logical_plus_three_hidden_is_an_explicit_separate_physical_boundary() {
    use std::fmt::Write;
    let mut logical = logical();
    for index in 2..32 {
        let mut field = logical.fields[0].clone();
        field.id = index;
        field.name = format!("value_{index}");
        field.logical_type = json::LogicalType::Scalar("INT".into());
        logical.fields.push(field);
    }
    logical.highest_field_id = 31;
    let mut text = String::from(
        "message p { required int32 _KEY_id = 1073741823; required int64 _SEQUENCE_NUMBER = 2147483646; required int32 _VALUE_KIND (INTEGER(8,true)) = 2147483645; required int32 id = 0; optional binary value (STRING) = 1;",
    );
    for index in 2..32 {
        write!(&mut text, " optional int32 value_{index} = {index};").unwrap();
    }
    text.push_str(" }");
    let bound = bind(&physical(&text), &logical, 0, 1_073_741_823).unwrap();
    assert_eq!(bound.column_count, 32);
    assert_eq!(bound.mapping.selected_count, 35);
    assert_eq!(&bound.selected[..35], &(0..35).collect::<Vec<_>>());
    let extra_physical =
        text.strip_suffix('}').unwrap().to_owned() + " optional int32 foreign = 100; }";
    assert_eq!(
        bind(&physical(&extra_physical), &logical, 0, 1_073_741_823).err(),
        Some(Error::Limit)
    );
    let mut extra_logical = logical.fields[2].clone();
    extra_logical.id = 32;
    extra_logical.name = "value_32".into();
    logical.fields.push(extra_logical);
    assert_eq!(
        bind(&physical(&text), &logical, 0, 1_073_741_823).err(),
        Some(Error::Schema)
    );
}

#[test]
fn mapping_exact_work_one_less_and_two_files_share_one_cumulative_limit() {
    let descriptor = physical(ORIGINAL);
    let logical = logical();
    let mut baseline = Work::new(192 * 1024 * 1024).unwrap();
    super::bind(
        &descriptor,
        &logical,
        0,
        1_073_741_823,
        &mut baseline,
        &mut || Ok::<_, Infallible>(()),
    )
    .unwrap();
    let required = baseline.used();
    assert!(required > 0);
    for less in [true, false] {
        let mut work = Work::new(required - u64::from(less)).unwrap();
        let result = super::bind(
            &descriptor,
            &logical,
            0,
            1_073_741_823,
            &mut work,
            &mut || Ok::<_, Infallible>(()),
        );
        if less {
            assert!(matches!(result, Err(Error::Work)));
        } else {
            assert_eq!(result.unwrap().mapping.selected_count, 5);
        }
    }
    for less in [true, false] {
        let mut work = Work::new(2 * required - u64::from(less)).unwrap();
        super::bind(
            &descriptor,
            &logical,
            0,
            1_073_741_823,
            &mut work,
            &mut || Ok::<_, Infallible>(()),
        )
        .unwrap();
        let result = super::bind(
            &descriptor,
            &logical,
            0,
            1_073_741_823,
            &mut work,
            &mut || Ok::<_, Infallible>(()),
        );
        assert_eq!(
            result.is_ok(),
            !less,
            "second file cannot mint a fresh work limit"
        );
        if less {
            assert!(matches!(result, Err(Error::Work)));
        }
    }
}

#[test]
fn every_mapping_checkpoint_returns_the_same_typed_owning_cause_before_results() {
    let descriptor = physical(ORIGINAL);
    let logical = logical();
    let mut total = 0;
    super::bind(
        &descriptor,
        &logical,
        0,
        1_073_741_823,
        &mut Work::new(192 * 1024 * 1024).unwrap(),
        &mut || {
            total += 1;
            Ok::<_, Box<u64>>(())
        },
    )
    .unwrap();
    for stop in 1..=total {
        let mut calls = 0;
        let mut cause = Some(Box::new(73_u64));
        let original = &**cause.as_ref().unwrap() as *const u64;
        let result = super::bind(
            &descriptor,
            &logical,
            0,
            1_073_741_823,
            &mut Work::new(192 * 1024 * 1024).unwrap(),
            &mut || {
                calls += 1;
                if calls == stop {
                    Err(cause.take().unwrap())
                } else {
                    Ok(())
                }
            },
        );
        match result {
            Err(Error::Interrupted(cause)) => {
                assert_eq!(&*cause as *const u64, original);
                assert_eq!(*cause, 73);
            }
            _ => panic!("mapping did not preserve interruption at checkpoint {stop}"),
        }
        assert_eq!(calls, stop);
    }
}

#[test]
fn mapping_prepays_dynamic_name_comparison_work_without_heap_allocation() {
    use super::super::append_test_alloc::measured;
    let mut logical = logical();
    let descriptor = physical(ORIGINAL);
    let mut short = Work::new(192 * 1024 * 1024).unwrap();
    super::bind(
        &descriptor,
        &logical,
        0,
        1_073_741_823,
        &mut short,
        &mut || Ok::<_, Infallible>(()),
    )
    .unwrap();
    let name = "n".repeat(255);
    logical.fields[1].name = name.clone();
    let descriptor = physical(&ORIGINAL.replace("binary value", &format!("binary {name}")));
    let mut long = Work::new(192 * 1024 * 1024).unwrap();
    let (result, allocations) = measured(|| {
        super::bind(
            &descriptor,
            &logical,
            0,
            1_073_741_823,
            &mut long,
            &mut || Ok::<_, Infallible>(()),
        )
    });
    assert!(result.is_ok());
    assert_eq!(allocations, 0);
    assert!(
        long.used() - short.used() >= 255,
        "source bytes must not be free scalar steps"
    );
}

#[test]
fn thirty_five_original_file_schema_pairs_preserve_three_distinct_ordinal_layers() {
    use std::path::PathBuf;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../test-data/paimon-p5-logical-v1");
    let mut pairs = 0;
    for table in ["seq_asc", "seq_desc", "pk_evolution", "pk_widening"] {
        let oracle: serde_json::Value = serde_json::from_slice(
            &std::fs::read(root.join(format!("observed/{table}.json"))).unwrap(),
        )
        .unwrap();
        for observation in oracle["observations"].as_array().unwrap() {
            let selected_id = observation["schemaId"].as_i64().unwrap();
            let selected = json::parse_schema(
                &std::fs::read(root.join(format!("tables/{table}/schema/schema-{selected_id}")))
                    .unwrap(),
                selected_id,
                || Ok::<_, ()>(()),
            )
            .unwrap();
            for active in observation["officialMetadataActiveFiles"]
                .as_array()
                .unwrap()
            {
                let original_id = active["schemaId"].as_i64().unwrap();
                let original = json::parse_schema(
                    &std::fs::read(
                        root.join(format!("tables/{table}/schema/schema-{original_id}")),
                    )
                    .unwrap(),
                    original_id,
                    || Ok::<_, ()>(()),
                )
                .unwrap();
                let file = oracle["physicalFiles"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|f| {
                        f["path"]
                            .as_str()
                            .unwrap()
                            .ends_with(active["fileName"].as_str().unwrap())
                    })
                    .unwrap();
                let plan = prisena_paimon::field_mapping::plan_file_fields(
                    &selected,
                    &original,
                    Default::default(),
                    || Ok::<_, ()>(()),
                )
                .unwrap();
                let mut work = Work::new(192 * 1024 * 1024).unwrap();
                let bound = super::bind_file(
                    &physical(file["schemaText"].as_str().unwrap()),
                    &selected,
                    &original,
                    plan.key_target(),
                    original.fields[plan.key_file()].id + 1_073_741_823,
                    &mut work,
                    &mut live,
                )
                .unwrap();
                assert_eq!(
                    &bound.mapping.target_reads[..selected.fields.len()],
                    plan.reads()
                );
                assert_eq!(bound.mapping.source_count, original.fields.len());
                assert_eq!(bound.mapping.target_count, selected.fields.len());
                assert_eq!(&bound.columns[..selected.fields.len()], plan.columns());
                assert!(work.used() > plan.charged_work_steps());
                pairs += 1;
            }
        }
    }
    assert_eq!(pairs, 35);
}

#[test]
fn every_original_physical_field_is_required_but_logical_partition_uses_manifest() {
    let original = json::parse_schema(
        include_bytes!(
            "../../../../../test-data/paimon-p5-logical-v1/tables/pk_evolution/schema/schema-0"
        ),
        0,
        || Ok::<_, ()>(()),
    )
    .unwrap();
    let report: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../test-data/paimon-p5-logical-v1/observed/pk_evolution.json"
    ))
    .unwrap();
    let text = report["physicalFiles"][0]["schemaText"].as_str().unwrap();
    let plan = prisena_paimon::field_mapping::plan_file_fields(
        &original,
        &original,
        Default::default(),
        || Ok::<_, ()>(()),
    )
    .unwrap();
    let without_partition = text.replace("  required binary p (STRING) = 0;\n", "");
    assert!(
        super::bind_file(
            &physical(&without_partition),
            &original,
            &original,
            plan.key_target(),
            1_073_741_824,
            &mut Work::new(192 * 1024 * 1024).unwrap(),
            &mut live
        )
        .is_err()
    );
    let bound = super::bind_file(
        &physical(text),
        &original,
        &original,
        plan.key_target(),
        1_073_741_824,
        &mut Work::new(192 * 1024 * 1024).unwrap(),
        &mut live,
    )
    .unwrap();
    assert_eq!(bound.mapping.values[0], 3);
    assert!(matches!(
        bound.mapping.target_reads[0],
        prisena_paimon::field_mapping::FieldRead::Partition { partition_field: 0 }
    ));
    let missing_ordinary = text.replace("  optional int32 quantity = 3;\n", "");
    assert!(
        super::bind_file(
            &physical(&missing_ordinary),
            &original,
            &original,
            plan.key_target(),
            1_073_741_824,
            &mut Work::new(192 * 1024 * 1024).unwrap(),
            &mut live
        )
        .is_err()
    );
}

fn live() -> Result<(), Infallible> {
    Ok(())
}
