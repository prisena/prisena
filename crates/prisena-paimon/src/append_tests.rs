use super::*;
use crate::manifest::{DataFileMeta, FileKind};
use crate::partition::tests::measured;
use serde_json::json;
use std::convert::Infallible;

fn live() -> Result<(), Infallible> {
    Ok(())
}
fn schema(keys: &[&str]) -> Schema {
    crate::json::parse_schema(&serde_json::to_vec(&json!({
        "version":3,"id":0,"highestFieldId":40,"fields":[
            {"id":7,"name":"id","type":"INT NOT NULL"},
            {"id":40,"name":"p","type":"STRING"},
            {"id":5,"name":"flag","type":"BOOLEAN"},
            {"id":31,"name":"big","type":"BIGINT"}],
        "partitionKeys":keys,"primaryKeys":[],"options":{
            "file.format":"parquet","file.compression":"uncompressed","write-only":"true"},"timeMillis":0
    })).unwrap(),0,live).unwrap()
}
fn snapshot() -> Snapshot {
    crate::json::parse_snapshot(
        &serde_json::to_vec(&json!({
            "version":3,"id":1,"schemaId":0,"baseManifestList":"base",
            "deltaManifestList":"delta","commitUser":"unit","commitIdentifier":1,
            "commitKind":"APPEND","timeMillis":0,"nextRowId":0
        }))
        .unwrap(),
        1,
        live,
    )
    .unwrap()
}
fn entry(name: &str) -> ManifestEntry {
    ManifestEntry {
        version: 2,
        kind: FileKind::Add,
        partition: vec![0; 12],
        bucket: 0,
        total_buckets: -1,
        file: DataFileMeta {
            file_name: name.into(),
            file_size: 32,
            row_count: -1,
            file_source: Some(0),
            ..DataFileMeta::default()
        },
    }
}
fn input<'a>(
    schema: &'a Schema,
    snapshot: Option<&'a Snapshot>,
    entries: &'a [ManifestEntry],
) -> AppendInput<'a> {
    AppendInput {
        schema,
        snapshot,
        entries,
        indexes: None,
        changelog: None,
    }
}
fn admitted<'a>(
    schema: &'a Schema,
    snapshot: Option<&'a Snapshot>,
    entries: &'a [ManifestEntry],
) -> AppendRecipe<'a> {
    match plan_append(
        input(schema, snapshot, entries),
        AppendLimits::default(),
        live,
    )
    .unwrap()
    {
        AppendAdmission::Append(recipe) => recipe,
        other => panic!("unexpected profile {other:?}"),
    }
}
fn refuse(schema: &Schema, snapshot: &Snapshot, entries: &[ManifestEntry]) -> AppendRefusal {
    match plan_append(
        input(schema, Some(snapshot), entries),
        AppendLimits::default(),
        live,
    )
    .unwrap()
    {
        AppendAdmission::Unsupported(reason) => reason,
        other => panic!("unexpected recipe {other:?}"),
    }
}

#[test]
fn real_no_snapshot_and_constructed_empty_snapshot_keep_schema_and_zero_files() {
    let schema = schema(&[]);
    let recipe = admitted(&schema, None, &[]);
    assert_eq!(recipe.snapshot_id, None);
    assert_eq!(recipe.schema_id, 0);
    assert!(recipe.files.is_empty());
    assert_eq!(
        recipe
            .columns
            .iter()
            .map(|c| (c.field_index, c.field.id, c.kind, c.nullable))
            .collect::<Vec<_>>(),
        vec![
            (0, 7, ScalarKind::Int, false),
            (1, 40, ScalarKind::String, true),
            (2, 5, ScalarKind::Boolean, true),
            (3, 31, ScalarKind::BigInt, true)
        ]
    );
    // A protocol-only constructed empty Snapshot; Java did not create one.
    let snapshot = snapshot();
    assert_eq!(admitted(&schema, Some(&snapshot), &[]).snapshot_id, Some(1));
    let entries = [entry("a.parquet")];
    assert!(matches!(
        plan_append(
            input(&schema, None, &entries),
            AppendLimits::default(),
            live
        ),
        Err(AppendError::Invalid(_))
    ));
    let mut roles = input(&schema, None, &[]);
    roles.indexes = Some(&[]);
    assert!(matches!(
        plan_append(roles, AppendLimits::default(), live),
        Err(AppendError::Invalid(_))
    ));
    assert!(fixed_workspace_bytes() <= 4096);
    assert!(reconciliation_workspace_bytes() <= 1024 * 1024);
    println!(
        "append fixed workspace={}B; reconciliation/control={}B; total prepaid={}B",
        fixed_workspace_bytes(),
        reconciliation_workspace_bytes(),
        working_storage_bytes()
    );
    assert_eq!(working_storage_bytes(), 1024 * 1024 + 4096);
}

#[test]
fn canonical_options_are_explicit_and_unknown_profiles_preserve_metadata() {
    let snapshot = snapshot();
    let entries = [entry("a.parquet")];
    for (key, value) in [
        ("unknown", "true"),
        ("file.compression", "snappy"),
        ("file.format", "orc"),
        ("write-only", "false"),
        ("format-table.partition-path-only-value", "true"),
        ("partition.legacy-name", "TRUE"),
        ("partition.default-name", ""),
    ] {
        let mut schema = schema(&[]);
        schema.options.insert(key.into(), value.into());
        assert_eq!(refuse(&schema, &snapshot, &entries), AppendRefusal::Options);
        assert_eq!(schema.options[key], value);
    }
    for required in ["file.format", "file.compression", "write-only"] {
        let mut schema = schema(&[]);
        schema.options.remove(required);
        assert_eq!(refuse(&schema, &snapshot, &entries), AppendRefusal::Options);
    }
    let mut schema = schema(&[]);
    schema
        .options
        .insert("partition.default-name".into(), "D/%:".into());
    schema
        .options
        .insert("partition.legacy-name".into(), "false".into());
    schema.options.insert(
        "format-table.partition-path-only-value".into(),
        "false".into(),
    );
    assert_eq!(
        admitted(&schema, Some(&snapshot), &entries).files[0].relative_path,
        "bucket-0/a.parquet"
    );
    let mut partitioned = self::schema(&["p"]);
    partitioned.options = schema.options.clone();
    let mut null = entry("a.parquet");
    null.partition = vec![0; 20];
    null.partition[3] = 1;
    null.partition[5] = 1;
    assert_eq!(
        admitted(&partitioned, Some(&snapshot), &[null]).files[0].relative_path,
        "p=D%2F%25%3A/bucket-0/a.parquet"
    );
}

#[test]
fn primary_keys_types_and_identity_declarations_are_not_guessed() {
    let snapshot = snapshot();
    let entries = [entry("a.parquet")];
    let mut current = schema(&[]);
    current.primary_keys.push("id".into());
    assert_eq!(
        refuse(&current, &snapshot, &entries),
        AppendRefusal::PrimaryKey
    );
    for text in [
        "DATE",
        "TINYINT",
        "VARCHAR(10)",
        "DOUBLE",
        "INT ",
        "BOOLEAN NOT NULL NOT NULL",
    ] {
        let mut current = schema(&[]);
        current.fields[0].logical_type = LogicalType::Scalar(text.into());
        assert_eq!(
            refuse(&current, &snapshot, &entries),
            AppendRefusal::LogicalType
        );
    }
    let mut current = schema(&[]);
    current.fields[0].logical_type = LogicalType::Constructed(json!({"type":"ROW","fields":[]}));
    assert_eq!(
        refuse(&current, &snapshot, &entries),
        AppendRefusal::LogicalType
    );
    let mut current = schema(&[]);
    current.fields[1].id = current.fields[0].id;
    assert!(matches!(
        plan_append(
            input(&current, Some(&snapshot), &entries),
            AppendLimits::default(),
            live
        ),
        Err(AppendError::Invalid(_))
    ));
    let mut current = schema(&[]);
    current.fields[1].name = current.fields[0].name.clone();
    assert!(matches!(
        plan_append(
            input(&current, Some(&snapshot), &entries),
            AppendLimits::default(),
            live
        ),
        Err(AppendError::Invalid(_))
    ));
    let mut wrong = snapshot.clone();
    wrong.schema_id = 1;
    assert!(matches!(
        plan_append(
            input(&schema(&[]), Some(&wrong), &entries),
            AppendLimits::default(),
            live
        ),
        Err(AppendError::Invalid(_))
    ));
}

#[test]
fn index_changelog_deletes_evolution_and_physical_features_refuse_rows() {
    let schema = schema(&[]);
    let snapshot = snapshot();
    let original = entry("a.parquet");
    let mut role = input(&schema, Some(&snapshot), std::slice::from_ref(&original));
    role.indexes = Some(&[]);
    assert_eq!(
        plan_append(role, AppendLimits::default(), live).unwrap(),
        AppendAdmission::Unsupported(AppendRefusal::IndexOrChangelog)
    );
    let mut role = input(&schema, Some(&snapshot), std::slice::from_ref(&original));
    role.changelog = Some(&[]);
    assert_eq!(
        plan_append(role, AppendLimits::default(), live).unwrap(),
        AppendAdmission::Unsupported(AppendRefusal::IndexOrChangelog)
    );
    for mutate in [
        |s: &mut Snapshot| s.index_manifest = Some("index".into()),
        |s: &mut Snapshot| {
            s.changelog_manifest_list = Some(crate::json::ManifestReference {
                name: "changes".into(),
                declared_size: None,
            })
        },
    ] {
        let mut snapshot = snapshot.clone();
        mutate(&mut snapshot);
        assert_eq!(
            refuse(&schema, &snapshot, std::slice::from_ref(&original)),
            AppendRefusal::IndexOrChangelog
        );
    }
    let mut tracking = snapshot.clone();
    tracking.next_row_id = Some(1);
    assert_eq!(
        refuse(&schema, &tracking, std::slice::from_ref(&original)),
        AppendRefusal::SnapshotFeature
    );
    let mut old = original.clone();
    old.file.schema_id = 1;
    assert_eq!(
        refuse(&schema, &snapshot, &[old]),
        AppendRefusal::SchemaEvolution
    );
    for mutate in [
        |f: &mut DataFileMeta| f.embedded_index = Some(vec![]),
        |f: &mut DataFileMeta| f.extra_files = vec!["extra".into()],
        |f: &mut DataFileMeta| f.external_path = Some("../foreign".into()),
        |f: &mut DataFileMeta| f.first_row_id = Some(0),
        |f: &mut DataFileMeta| f.write_cols = Some(vec![]),
        |f: &mut DataFileMeta| {
            f.write_cols = Some(vec![]);
            f.write_cols_sequences = Some(vec![]);
        },
        |f: &mut DataFileMeta| {
            f.row_count = 2;
            f.delete_row_count = Some(1)
        },
        |f: &mut DataFileMeta| f.file_source = Some(99),
    ] {
        let mut item = original.clone();
        mutate(&mut item.file);
        assert_eq!(
            refuse(&schema, &snapshot, &[item]),
            AppendRefusal::FileFeature
        );
    }
    let mut deletion = original.clone();
    deletion.kind = FileKind::Delete;
    assert_eq!(
        refuse(&schema, &snapshot, &[original.clone(), deletion]),
        AppendRefusal::Deletes
    );
    let mut incoherent = original.clone();
    incoherent.file.write_cols_sequences = Some(vec![]);
    assert!(matches!(
        plan_append(
            input(&schema, Some(&snapshot), &[incoherent]),
            AppendLimits::default(),
            live
        ),
        Err(AppendError::Manifest(ManifestError::Invalid { .. }))
    ));
    let mut known = original;
    known.file.delete_row_count = Some(0);
    known.file.file_source = Some(1);
    assert_eq!(
        admitted(&schema, Some(&snapshot), &[known]).files[0].declared_rows,
        None
    );
}

#[test]
fn complete_internal_reconciliation_rejects_duplicates_and_path_aliases() {
    let schema = schema(&[]);
    let snapshot = snapshot();
    let item = entry("same.parquet");
    let duplicates = [item.clone(), item.clone()];
    assert!(matches!(
        plan_append(
            input(&schema, Some(&snapshot), &duplicates),
            AppendLimits::default(),
            live
        ),
        Err(AppendError::Manifest(
            ManifestError::DuplicateIdentity { .. }
        ))
    ));
    let mut conflicting = item.clone();
    conflicting.file.file_size += 1;
    assert!(matches!(
        plan_append(
            input(&schema, Some(&snapshot), &[item.clone(), conflicting]),
            AppendLimits::default(),
            live
        ),
        Err(AppendError::Manifest(
            ManifestError::ConflictingIdentity { .. }
        ))
    ));
    let mut level = item.clone();
    level.file.level = 1;
    assert_eq!(
        plan_append(
            input(&schema, Some(&snapshot), &[item, level]),
            AppendLimits::default(),
            live
        )
        .unwrap_err(),
        AppendError::Invalid("aliased relative data path")
    );
    let schema = self::schema(&["p"]);
    let mut null = entry("same.parquet");
    null.partition = vec![0; 20];
    null.partition[3] = 1;
    null.partition[5] = 1;
    let mut blank = entry("same.parquet");
    blank.partition = vec![0; 20];
    blank.partition[3] = 1;
    blank.partition[12] = b' ';
    blank.partition[19] = 0x81;
    assert_ne!(null.identity(), blank.identity());
    assert_eq!(
        plan_append(
            input(&schema, Some(&snapshot), &[null, blank]),
            AppendLimits::default(),
            live
        )
        .unwrap_err(),
        AppendError::Invalid("aliased relative data path")
    );
}

#[test]
fn complete_geometry_and_aggregate_quotes_precede_owned_output_allocations() {
    let schema = schema(&[]);
    let snapshot = snapshot();
    let entries = [entry("a.parquet")];
    let recipe = admitted(&schema, Some(&snapshot), &entries);
    let baseline = measured(|| manifest::reconcile(&entries, ManifestLimits::default(), live)).1;
    for limits in [
        AppendLimits {
            max_files: 0,
            ..AppendLimits::default()
        },
        AppendLimits {
            max_path_bytes: recipe.files[0].relative_path.len() - 1,
            ..AppendLimits::default()
        },
        AppendLimits {
            max_component_bytes: 8,
            ..AppendLimits::default()
        },
        AppendLimits {
            max_output_bytes: recipe.requested_storage_bytes - 1,
            ..AppendLimits::default()
        },
        AppendLimits {
            max_work_steps: recipe.charged_work_steps - 1,
            ..AppendLimits::default()
        },
    ] {
        let (result, allocations) =
            measured(|| plan_append(input(&schema, Some(&snapshot), &entries), limits, live));
        assert!(matches!(result, Err(AppendError::Limit(_))), "{result:?}");
        assert!(
            allocations <= baseline,
            "owned recipe allocated before full quote"
        );
    }
    let exact = AppendLimits {
        max_output_bytes: recipe.requested_storage_bytes,
        max_work_steps: recipe.charged_work_steps,
        ..AppendLimits::default()
    };
    assert!(matches!(
        plan_append(input(&schema, Some(&snapshot), &entries), exact, live),
        Ok(AppendAdmission::Append(_))
    ));
    let mut malformed = entries.clone();
    malformed[0].partition.truncate(2);
    let baseline = measured(|| manifest::reconcile(&malformed, ManifestLimits::default(), live)).1;
    let (result, allocations) = measured(|| {
        plan_append(
            input(&schema, Some(&snapshot), &malformed),
            AppendLimits::default(),
            live,
        )
    });
    assert!(matches!(
        result,
        Err(AppendError::Partition(partition::Error::Invalid(_)))
    ));
    assert_eq!(allocations, baseline);
    let mut small = entries.clone();
    small[0].file.file_size = 11;
    let (result, allocations) = measured(|| {
        plan_append(
            input(&schema, Some(&snapshot), &small),
            AppendLimits::default(),
            live,
        )
    });
    assert_eq!(
        result.unwrap_err(),
        AppendError::Invalid("Parquet declared size")
    );
    assert!(allocations <= baseline);
}

#[test]
fn every_limit_only_narrows_and_sixteen_files_and_255_byte_names_are_exact() {
    let schema = schema(&[]);
    let snapshot = snapshot();
    let entries: Vec<_> = (0..16).map(|i| entry(&format!("{i}.parquet"))).collect();
    assert_eq!(admitted(&schema, Some(&snapshot), &entries).files.len(), 16);
    let mut too_many = entries;
    too_many.push(entry("seventeen.parquet"));
    assert!(matches!(
        plan_append(
            input(&schema, Some(&snapshot), &too_many),
            AppendLimits::default(),
            live
        ),
        Err(AppendError::Limit("files"))
    ));
    let name = format!("{}.parquet", "a".repeat(247));
    assert_eq!(name.len(), 255);
    let exact = [entry(&name)];
    assert_eq!(
        admitted(&schema, Some(&snapshot), &exact).files[0]
            .relative_path
            .len(),
        264
    );
    let one_over = [entry(&format!("x{name}"))];
    assert!(matches!(
        plan_append(
            input(&schema, Some(&snapshot), &one_over),
            AppendLimits::default(),
            live
        ),
        Err(AppendError::Limit("name bytes"))
    ));
    let default = AppendLimits::default();
    for limits in [
        AppendLimits {
            max_files: 17,
            ..default
        },
        AppendLimits {
            max_columns: 33,
            ..default
        },
        AppendLimits {
            max_partition_keys: 31,
            ..default
        },
        AppendLimits {
            max_name_bytes: 256,
            ..default
        },
        AppendLimits {
            max_component_bytes: 256,
            ..default
        },
        AppendLimits {
            max_path_bytes: 4097,
            ..default
        },
        AppendLimits {
            max_output_bytes: default.max_output_bytes + 1,
            ..default
        },
        AppendLimits {
            max_work_steps: default.max_work_steps + 1,
            ..default
        },
    ] {
        let (result, allocations) =
            measured(|| plan_append(input(&schema, None, &[]), limits, live));
        assert_eq!(result.unwrap_err(), AppendError::Limit("policy"));
        assert_eq!(allocations, 0);
    }
    for limits in [
        AppendLimits {
            max_columns: 3,
            ..default
        },
        AppendLimits {
            max_work_steps: 0,
            ..default
        },
    ] {
        let (result, allocations) =
            measured(|| plan_append(input(&schema, None, &[]), limits, live));
        assert!(matches!(result, Err(AppendError::Limit(_))));
        assert_eq!(allocations, 0);
    }
}

#[test]
fn exact_32_columns_and_30_partition_components_leave_bucket_and_basename_within_32() {
    let mut schema = schema(&[]);
    schema.fields.clear();
    schema.highest_field_id = 31;
    for i in 0..32 {
        schema.fields.push(SchemaField {
            id: i,
            name: format!("k{i}"),
            logical_type: LogicalType::Scalar("INT".into()),
            description: None,
        });
    }
    assert_eq!(admitted(&schema, None, &[]).columns.len(), 32);
    let snapshot = snapshot();
    schema.partition_keys = schema.fields[..30].iter().map(|f| f.name.clone()).collect();
    let mut entry = entry("a.parquet");
    entry.partition = vec![0; 4 + 8 + 30 * 8];
    entry.partition[3] = 30;
    let recipe = admitted(&schema, Some(&snapshot), std::slice::from_ref(&entry));
    assert_eq!(recipe.files[0].relative_path.split('/').count(), 32);
    schema.partition_keys.push("k30".into());
    let (result, allocations) = measured(|| {
        plan_append(
            input(&schema, Some(&snapshot), std::slice::from_ref(&entry)),
            AppendLimits::default(),
            live,
        )
    });
    assert_eq!(
        result.unwrap_err(),
        AppendError::Limit("columns/partition keys")
    );
    assert_eq!(allocations, 0);
    schema.partition_keys.clear();
    schema.fields.push(SchemaField {
        id: 32,
        name: "extra".into(),
        logical_type: LogicalType::Scalar("INT".into()),
        description: None,
    });
    schema.highest_field_id = 32;
    assert!(matches!(
        plan_append(input(&schema, None, &[]), AppendLimits::default(), live),
        Err(AppendError::Limit("columns/partition keys"))
    ));
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Stop(usize);
#[test]
fn every_checkpoint_preserves_the_original_typed_interruption() {
    let schema = schema(&[]);
    let snapshot = snapshot();
    let entries = [entry("a.parquet")];
    let mut total = 0;
    plan_append(
        input(&schema, Some(&snapshot), &entries),
        AppendLimits::default(),
        || {
            total += 1;
            Ok::<_, Stop>(())
        },
    )
    .unwrap();
    for target in 1..=total {
        let mut calls = 0;
        let result = plan_append(
            input(&schema, Some(&snapshot), &entries),
            AppendLimits::default(),
            || {
                calls += 1;
                if calls == target {
                    Err(Stop(target))
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(result.unwrap_err(), AppendError::Interrupted(Stop(target)));
    }
}

fn hex(text: &str) -> Vec<u8> {
    assert!(text.len().is_multiple_of(2));
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
        .collect()
}
fn oracle_entries(case: &serde_json::Value) -> Vec<ManifestEntry> {
    case["officialMetadataActiveFiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            let identity = &file["identity"];
            let mut e = entry(identity["fileName"].as_str().unwrap());
            e.partition = hex(identity["partitionHex"].as_str().unwrap());
            e.bucket = identity["bucket"].as_i64().unwrap() as i32;
            e.file.level = identity["level"].as_i64().unwrap() as i32;
            e.file.schema_id = file["schemaId"].as_i64().unwrap();
            e.file.file_size = file["fileSize"].as_i64().unwrap();
            e.file.row_count = file["physicalRowCount"].as_i64().unwrap();
            e
        })
        .collect()
}
#[test]
fn six_new_official_java_observations_match_recipe_types_paths_and_declared_geometry() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/paimon-append-read-v1");
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "../../../test-data/paimon-append-read-v1/oracle.json"
    ))
    .unwrap();
    assert_eq!(oracle["cases"].as_array().unwrap().len(), 6);
    for case in oracle["cases"].as_array().unwrap() {
        let table = root.join(case["table"].as_str().unwrap());
        let schema = crate::json::parse_schema(
            &std::fs::read(table.join("schema/schema-0")).unwrap(),
            0,
            live,
        )
        .unwrap();
        let snapshot = case["snapshotId"].as_i64().map(|id| {
            crate::json::parse_snapshot(
                &std::fs::read(table.join(format!("snapshot/snapshot-{id}"))).unwrap(),
                id,
                live,
            )
            .unwrap()
        });
        // No-default protocol test supplies the independently observed typed
        // ADD facts. The feature test below additionally decodes every actual
        // selected list/manifest; these are not physical data/row reads.
        let entries = oracle_entries(case);
        let recipe = admitted(&schema, snapshot.as_ref(), &entries);
        assert_eq!(recipe.files.len(), entries.len());
        assert_eq!(recipe.snapshot_id, case["snapshotId"].as_i64());
        let expected: std::collections::BTreeMap<_, _> = case["officialBatchDataSplits"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|s| s["dataFiles"].as_array().unwrap().iter())
            .map(|f| {
                (
                    f["relativePath"].as_str().unwrap(),
                    (
                        f["fileSize"].as_u64().unwrap(),
                        f["physicalRowCount"].as_u64().unwrap(),
                    ),
                )
            })
            .collect();
        let observed: std::collections::BTreeMap<_, _> = recipe
            .files
            .iter()
            .map(|f| {
                assert_eq!(
                    std::fs::metadata(table.join(&f.relative_path))
                        .unwrap()
                        .len(),
                    f.declared_size
                );
                (
                    f.relative_path.as_str(),
                    (f.declared_size, f.declared_rows.unwrap()),
                )
            })
            .collect();
        assert_eq!(observed, expected);
        assert_eq!(
            recipe
                .columns
                .iter()
                .map(|c| c.field.name.as_str())
                .collect::<Vec<_>>(),
            case["logicalFieldOrder"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n.as_str().unwrap())
                .collect::<Vec<_>>()
        );
    }
}

#[cfg(feature = "metadata-zstd")]
#[test]
fn all_actual_new_base_and_delta_manifests_drive_the_same_official_recipes() {
    use crate::{normalize, ocf};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/paimon-append-read-v1");
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "../../../test-data/paimon-append-read-v1/oracle.json"
    ))
    .unwrap();
    for case in oracle["cases"].as_array().unwrap() {
        let Some(id) = case["snapshotId"].as_i64() else {
            continue;
        };
        let table = root.join(case["table"].as_str().unwrap());
        let schema = crate::json::parse_schema(
            &std::fs::read(table.join("schema/schema-0")).unwrap(),
            0,
            live,
        )
        .unwrap();
        let snapshot = crate::json::parse_snapshot(
            &std::fs::read(table.join(format!("snapshot/snapshot-{id}"))).unwrap(),
            id,
            live,
        )
        .unwrap();
        let mut all = Vec::new();
        for list in [&snapshot.base_manifest_list, &snapshot.delta_manifest_list] {
            let mut manifests = Vec::new();
            ocf::visit_records(
                &std::fs::read(table.join("manifest").join(&list.name)).unwrap(),
                || Ok(()),
                normalize::validate_list_schema,
                |schema, datum| {
                    manifests.push(normalize::normalize_list(schema, datum)?);
                    Ok(())
                },
            )
            .unwrap();
            for meta in manifests {
                ocf::visit_records(
                    &std::fs::read(table.join("manifest").join(&meta.file_name)).unwrap(),
                    || Ok(()),
                    normalize::validate_entry_schema,
                    |schema, datum| {
                        all.push(normalize::normalize_entry(schema, datum)?);
                        Ok(())
                    },
                )
                .unwrap();
            }
        }
        let recipe = admitted(&schema, Some(&snapshot), &all);
        let expected = oracle_entries(case);
        assert_eq!(recipe.files.len(), expected.len());
        for file in &recipe.files {
            let actual = &all[file.entry_index];
            let independent = expected
                .iter()
                .find(|e| e.identity() == actual.identity())
                .unwrap();
            assert_eq!(actual.file.schema_id, independent.file.schema_id);
            assert_eq!(actual.file.file_size, independent.file.file_size);
            assert_eq!(actual.file.row_count, independent.file.row_count);
        }
    }
}
