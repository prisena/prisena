use super::*;
use crate::manifest::{DataFileMeta, FileKind};
use crate::partition::tests::measured;
use serde_json::json;
use std::convert::Infallible;

fn live() -> Result<(), Infallible> {
    Ok(())
}
fn schema() -> Schema {
    crate::json::parse_schema(
        &serde_json::to_vec(&json!({
            "version":3,"id":0,"highestFieldId":40,"fields":[
                {"id":7,"name":"id","type":"INT NOT NULL"},
                {"id":40,"name":"payload","type":"STRING"},
                {"id":5,"name":"flag","type":"BOOLEAN"},
                {"id":31,"name":"big","type":"BIGINT"}],
            "partitionKeys":[],"primaryKeys":["id"],"options":{
                "bucket":"1","file.format":"parquet","file.compression":"uncompressed",
                "write-only":"true","merge-engine":"deduplicate"},"timeMillis":0
        }))
        .unwrap(),
        0,
        live,
    )
    .unwrap()
}
fn snapshot() -> Snapshot {
    crate::json::parse_snapshot(
        &serde_json::to_vec(&json!({
            "version":3,"id":1,"schemaId":0,"baseManifestList":"base",
            "deltaManifestList":"delta","commitUser":"unit","commitIdentifier":1,
            "commitKind":"APPEND","timeMillis":0,"nextRowId":0,
            "totalRecordCount":999999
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
        total_buckets: 1,
        file: DataFileMeta {
            file_name: name.into(),
            file_size: 32,
            row_count: -1,
            file_source: Some(0),
            ..Default::default()
        },
    }
}
fn input<'a>(
    schema: &'a Schema,
    snapshot: Option<&'a Snapshot>,
    entries: &'a [ManifestEntry],
) -> Input<'a> {
    Input {
        schema,
        snapshot,
        entries,
        indexes: None,
        changelog: None,
    }
}
fn recipe<'a>(
    schema: &'a Schema,
    snapshot: &'a Snapshot,
    entries: &'a [ManifestEntry],
) -> Recipe<'a> {
    match plan_primary_key(
        input(schema, Some(snapshot), entries),
        Limits::default(),
        live,
    )
    .unwrap()
    {
        Admission::PrimaryKey(recipe) => recipe,
        other => panic!("unexpected refusal {other:?}"),
    }
}
fn refusal(schema: &Schema, snapshot: &Snapshot, entries: &[ManifestEntry]) -> Refusal {
    match plan_primary_key(
        input(schema, Some(snapshot), entries),
        Limits::default(),
        live,
    )
    .unwrap()
    {
        Admission::Unsupported(reason) => reason,
        other => panic!("unexpected recipe {other:?}"),
    }
}

#[test]
fn complete_reconciliation_promotes_level_and_preserves_real_unknown_declared_counts() {
    let schema = schema();
    let snapshot = snapshot();
    let mut old = entry("old.parquet");
    old.file.level = 0;
    old.file.row_count = 9;
    let mut deleted = old.clone();
    deleted.kind = FileKind::Delete;
    // DELETE identity can legitimately omit the old physical statistics.
    deleted.file.value_stats = None;
    let mut promoted = old.clone();
    promoted.file.level = 1;
    promoted.file.delete_row_count = Some(2);
    let unknown = entry("unknown.parquet");
    for entries in [
        vec![
            old.clone(),
            deleted.clone(),
            promoted.clone(),
            unknown.clone(),
        ],
        vec![unknown, promoted, deleted, old],
    ] {
        let plan = recipe(&schema, &snapshot, &entries);
        assert_eq!(plan.key_field_index, 0);
        assert_eq!(plan.stored_key_field_id, 1_073_741_830);
        let paths: std::collections::BTreeMap<_, _> = plan
            .files
            .iter()
            .map(|f| (f.relative_path.as_str(), f.declared_rows))
            .collect();
        assert_eq!(
            paths,
            std::collections::BTreeMap::from([
                ("bucket-0/old.parquet", Some(9)),
                ("bucket-0/unknown.parquet", None)
            ])
        );
        assert_eq!(
            entries[plan
                .files
                .iter()
                .find(|f| f.relative_path.ends_with("old.parquet"))
                .unwrap()
                .entry_index]
                .file
                .level,
            1
        );
        assert_eq!(
            plan.columns.iter().map(|c| c.field.id).collect::<Vec<_>>(),
            [7, 40, 5, 31]
        );
        // Snapshot999999 remains a declaration, not a recipe row-total answer.
        assert_eq!(snapshot.total_record_count, Some(999999));
    }
}

#[test]
fn raw_same_name_identity_variants_never_alias_one_physical_member() {
    let schema = schema();
    let snapshot = snapshot();
    let a = entry("same.parquet");
    for kind in [0, 1] {
        let mut b = a.clone();
        if kind == 0 {
            b.file.level = 1;
        } else {
            b.partition[4] = 1;
        }
        let entries = [a.clone(), b];
        assert!(matches!(
            plan_primary_key(
                input(&schema, Some(&snapshot), &entries),
                Limits::default(),
                live
            ),
            Err(Error::Invalid("aliased relative data path"))
        ));
    }
}

#[test]
fn schema_only_pk_and_committed_empty_snapshot_are_distinct_zero_file_recipes() {
    let schema = schema();
    let snapshot = snapshot();
    let Admission::PrimaryKey(empty) =
        plan_primary_key(input(&schema, None, &[]), Limits::default(), live).unwrap()
    else {
        panic!("no-Snapshot recipe refused")
    };
    assert_eq!(empty.snapshot_id, None);
    assert!(empty.files.is_empty());
    assert_eq!(empty.columns.len(), schema.fields.len());
    assert_eq!(empty.dv_role, deletion_association::IndexRole::KnownAbsent);
    assert_eq!(empty.dv_payload_count, 0);
    assert!(empty.dv_ranges.iter().all(Option::is_none));
    let committed = recipe(&schema, &snapshot, &[]);
    assert!(committed.files.is_empty());
    assert_eq!(committed.snapshot_id, Some(1));
    assert_eq!(
        committed.requested_storage_bytes,
        empty.requested_storage_bytes
    );
    // The request uses the CURRENT Option-bearing Recipe shell, not an old
    // qualified Layout number. Neither result gains a P/W payment token.
    assert_eq!(
        empty.requested_storage_bytes,
        size_of::<Recipe<'_>>() + schema.fields.len() * size_of::<ColumnRef<'_>>()
    );
    assert!(empty.requested_storage_bytes <= Limits::default().max_output_bytes);
}

#[test]
fn no_snapshot_still_requires_complete_empty_roles_and_exact_semantic_policy() {
    let schema = schema();
    let entries = [entry("unexpected.parquet")];
    for input in [
        input(&schema, None, &entries),
        Input {
            indexes: Some(&[]),
            ..input(&schema, None, &[])
        },
        Input {
            changelog: Some(&[]),
            ..input(&schema, None, &[])
        },
    ] {
        let (result, allocations) = measured(|| plan_primary_key(input, Limits::default(), live));
        assert!(matches!(
            result,
            Err(Error::Invalid("no Snapshot metadata roles"))
        ));
        assert_eq!(allocations, 0);
    }
    for (key, value) in [
        ("merge-engine", "aggregate"),
        ("file.format", "orc"),
        ("file.compression", "zstd"),
        ("unknown", "value"),
    ] {
        let mut changed = schema.clone();
        changed.options.insert(key.into(), value.into());
        let (result, allocations) =
            measured(|| plan_primary_key(input(&changed, None, &[]), Limits::default(), live));
        assert!(matches!(
            result,
            Ok(Admission::Unsupported(Refusal::Options))
        ));
        assert_eq!(allocations, 0);
    }
}

#[test]
fn no_snapshot_never_means_net_zero_manifest_entries_or_deleted_versions() {
    let schema = schema();
    let snapshot = snapshot();
    let add = entry("cancelled.parquet");
    let mut delete = add.clone();
    delete.kind = FileKind::Delete;
    let entries = [add, delete];
    let complete = manifest::reconcile(&entries, ManifestLimits::default(), live).unwrap();
    assert!(complete.active_indices.is_empty());
    assert_eq!((complete.observed_adds, complete.observed_deletes), (1, 1));
    assert!(matches!(
        plan_primary_key(input(&schema, None, &entries), Limits::default(), live),
        Err(Error::Invalid("no Snapshot metadata roles"))
    ));
    let selected = recipe(&schema, &snapshot, &entries);
    assert_eq!(selected.snapshot_id, Some(1));
    assert!(selected.files.is_empty());
}

#[test]
fn no_snapshot_dv_on_uses_the_same_exact_seven_option_known_absent_association() {
    let schema = crate::json::parse_schema(
        include_bytes!("../../../test-data/paimon-standard-v1/pk_dv/schema/schema-0"),
        0,
        live,
    )
    .unwrap();
    let Admission::PrimaryKey(plan) =
        plan_primary_key(input(&schema, None, &[]), Limits::default(), live).unwrap()
    else {
        panic!("exact DV no-Snapshot recipe refused")
    };
    assert!(plan.dv_enabled);
    assert_eq!(plan.snapshot_id, None);
    assert!(plan.files.is_empty());
    assert_eq!(plan.dv_role, deletion_association::IndexRole::KnownAbsent);
    assert_eq!(plan.dv_payload_count, 0);
    assert!(plan.dv_payloads.iter().all(Option::is_none));
    assert!(plan.dv_ranges.iter().all(Option::is_none));
    let mut changed = schema.clone();
    changed.options.insert("lookup-wait".into(), "false".into());
    assert!(matches!(
        plan_primary_key(input(&changed, None, &[]), Limits::default(), live).unwrap(),
        Admission::Unsupported(Refusal::DeletionVectors("options"))
    ));
}

#[test]
fn no_snapshot_keeps_output_quote_before_growth_and_original_interruption() {
    let schema = schema();
    let Admission::PrimaryKey(quoted) =
        plan_primary_key(input(&schema, None, &[]), Limits::default(), live).unwrap()
    else {
        panic!("quote refused")
    };
    let exact = quoted.requested_storage_bytes;
    let (result, allocations) = measured(|| {
        plan_primary_key(
            input(&schema, None, &[]),
            Limits {
                max_output_bytes: exact - 1,
                ..Limits::default()
            },
            live,
        )
    });
    assert!(matches!(result, Err(Error::Limit("output bytes"))));
    assert_eq!(allocations, 0);
    assert!(matches!(
        plan_primary_key(
            input(&schema, None, &[]),
            Limits {
                max_output_bytes: exact,
                ..Limits::default()
            },
            live
        )
        .unwrap(),
        Admission::PrimaryKey(_)
    ));
    #[derive(Debug, PartialEq)]
    struct Stop(u32);
    let (result, allocations) = measured(|| {
        plan_primary_key(input(&schema, None, &[]), Limits::default(), || {
            Err(Stop(17))
        })
    });
    assert!(matches!(result, Err(Error::Interrupted(Stop(17)))));
    assert_eq!(allocations, 0);
}

#[test]
fn unsupported_mor_options_are_early_allocation_free_refusals() {
    let original = schema();
    let snapshot = snapshot();
    let entries = [entry("a.parquet")];
    for (key, value) in [
        ("sequence.field", "big"),
        ("sequence.field.sort-order", "descending"),
        ("sequence.snapshot-ordering", "true"),
        ("ignore-delete", "true"),
        ("deduplicate.ignore-delete", "false"),
        ("rowkind.field", "kind"),
        ("bucket-key", "id"),
        ("unknown", "value"),
    ] {
        let mut schema = original.clone();
        schema.options.insert(key.into(), value.into());
        let (result, calls) = measured(|| {
            plan_primary_key(
                input(&schema, Some(&snapshot), &entries),
                Limits::default(),
                live,
            )
        });
        assert!(
            matches!(result, Ok(Admission::Unsupported(Refusal::Options))),
            "{key}"
        );
        assert_eq!(calls, 0, "{key}");
    }
    for (key, value) in [
        ("bucket", "-1"),
        ("file.format", "orc"),
        ("file.compression", "zstd"),
        ("write-only", "false"),
        ("merge-engine", "partial-update"),
        ("merge-engine", "aggregate"),
        ("merge-engine", "first-row"),
    ] {
        let mut schema = original.clone();
        schema.options.insert(key.into(), value.into());
        assert_eq!(refusal(&schema, &snapshot, &entries), Refusal::Options);
    }
    for key in [
        "bucket",
        "file.format",
        "file.compression",
        "write-only",
        "merge-engine",
    ] {
        let mut schema = original.clone();
        schema.options.remove(key);
        assert_eq!(refusal(&schema, &snapshot, &entries), Refusal::Options);
    }
}

#[test]
fn partial_dv_profile_refuses_with_only_complete_reconciliation_allocations() {
    let mut schema = schema();
    schema
        .options
        .insert("deletion-vectors.enabled".into(), "true".into());
    let snapshot = snapshot();
    let entries = [entry("a.parquet")];
    let limits = Limits::default();
    // PK uses this scratch ceiling with its remaining work allowance. This
    // baseline uses the same complete input and a sufficient full work cap;
    // it does not reconstruct PK's private preceding work debits.
    let (reconciled, base_calls) = measured(|| {
        manifest::reconcile(
            &entries,
            ManifestLimits {
                max_output_bytes: SCRATCH,
                max_work_steps: limits.max_work_steps,
                ..ManifestLimits::default()
            },
            live,
        )
    });
    assert!(reconciled.is_ok());
    assert!(base_calls > 0);
    let (result, calls) =
        measured(|| plan_primary_key(input(&schema, Some(&snapshot), &entries), limits, live));
    assert!(matches!(
        result,
        Ok(Admission::Unsupported(Refusal::DeletionVectors("options")))
    ));
    // The separately paid reconciliation scratch is not a Recipe allocation
    // or a second reconciliation; do not require all DV refusals to allocate 0.
    assert_eq!(calls, base_calls);
}

#[test]
fn unsupported_key_shape_future_schema_and_even_empty_index_roles_refuse() {
    let schema0 = schema();
    let snapshot0 = snapshot();
    let entries = [entry("a.parquet")];
    let mut schema = schema0.clone();
    schema.partition_keys.push("payload".into());
    assert_eq!(refusal(&schema, &snapshot0, &entries), Refusal::Key);
    for ty in ["INT", "BIGINT NOT NULL", "STRING NOT NULL"] {
        let mut schema = schema0.clone();
        schema.fields[0].logical_type = LogicalType::Scalar(ty.into());
        assert_eq!(refusal(&schema, &snapshot0, &entries), Refusal::Key);
    }
    let mut schema = schema0.clone();
    schema.primary_keys.push("big".into());
    assert_eq!(refusal(&schema, &snapshot0, &entries), Refusal::Key);
    let mut old = entries[0].clone();
    old.file.schema_id = 1;
    assert!(matches!(
        plan_primary_key(
            input(&schema0, Some(&snapshot0), &[old]),
            Limits::default(),
            live
        ),
        Err(Error::Invalid("original file Schema ID"))
    ));
    for with_index in [false, true] {
        let mut input = input(&schema0, Some(&snapshot0), &entries);
        if with_index {
            input.indexes = Some(&[]);
        } else {
            input.changelog = Some(&[]);
        }
        assert!(matches!(
            plan_primary_key(input, Limits::default(), live).unwrap(),
            Admission::Unsupported(Refusal::IndexOrChangelog)
        ));
    }
}

#[test]
fn duplicate_keys_ids_and_hidden_id_collisions_are_rejected_before_constructors() {
    let snapshot = snapshot();
    let entries = [entry("a.parquet")];
    for mode in 0..4 {
        let mut schema = schema();
        match mode {
            0 => schema.fields[1].id = schema.fields[0].id,
            1 => schema.fields[1].name = schema.fields[0].name.clone(),
            2 => {
                schema.fields[0].id = KEY_BASE;
                schema.highest_field_id = KEY_BASE;
            }
            _ => {
                schema.fields[0].id = 2_147_483_645 - KEY_BASE;
                schema.highest_field_id = 2_147_483_645 - KEY_BASE;
            }
        }
        let (result, calls) = measured(|| {
            plan_primary_key(
                input(&schema, Some(&snapshot), &entries),
                Limits::default(),
                live,
            )
        });
        assert!(matches!(result, Err(Error::Invalid(_))));
        assert_eq!(calls, 0);
    }
}

#[test]
fn requested_result_quote_is_exact_and_one_less_allocates_no_recipe() {
    let schema = schema();
    let snapshot = snapshot();
    let entries = [entry("a.parquet"), entry("b.parquet")];
    let plan = recipe(&schema, &snapshot, &entries);
    let actual = size_of::<Recipe<'_>>()
        + plan.columns.capacity() * size_of::<ColumnRef<'_>>()
        + plan.files.capacity() * size_of::<FileRecipe>()
        + plan
            .files
            .iter()
            .map(|f| f.relative_path.capacity())
            .sum::<usize>();
    assert_eq!(actual, plan.requested_storage_bytes);
    let exact = Limits {
        max_output_bytes: actual,
        max_work_steps: plan.charged_work_steps,
        ..Limits::default()
    };
    let exact_plan =
        plan_primary_key(input(&schema, Some(&snapshot), &entries), exact, live).unwrap();
    assert!(matches!(exact_plan, Admission::PrimaryKey(_)));
    // The reconciler's temporary allocations are independently caller-paid.
    // A refused output quote must not add owned recipe allocations to those.
    let (reconciled, base_calls) =
        measured(|| manifest::reconcile(&entries, ManifestLimits::default(), live));
    assert!(reconciled.is_ok());
    let (result, calls) = measured(|| {
        plan_primary_key(
            input(&schema, Some(&snapshot), &entries),
            Limits {
                max_output_bytes: actual - 1,
                ..Limits::default()
            },
            live,
        )
    });
    assert!(matches!(result, Err(Error::Limit("output bytes"))));
    assert_eq!(calls, base_calls);
    assert!(matches!(
        plan_primary_key(
            input(&schema, Some(&snapshot), &entries),
            Limits {
                max_work_steps: plan.charged_work_steps - 1,
                ..Limits::default()
            },
            live
        ),
        Err(Error::Limit("work"))
    ));
}

#[test]
fn every_observed_checkpoint_keeps_the_same_owning_interrupt() {
    let schema = schema();
    let snapshot = snapshot();
    let entries = [entry("a.parquet"), entry("b.parquet")];
    let mut count = 0;
    plan_primary_key(
        input(&schema, Some(&snapshot), &entries),
        Limits::default(),
        || {
            count += 1;
            Ok::<_, Box<u64>>(())
        },
    )
    .unwrap();
    for stop in 0..count {
        let cause = Box::new(77u64);
        let ptr = &*cause as *const u64;
        let mut cause = Some(cause);
        let mut current = 0;
        let result = plan_primary_key(
            input(&schema, Some(&snapshot), &entries),
            Limits::default(),
            || {
                let ordinal = current;
                current += 1;
                if ordinal == stop {
                    Err(cause.take().unwrap())
                } else {
                    Ok(())
                }
            },
        );
        match result {
            Err(Error::Interrupted(cause)) => {
                assert_eq!(&*cause as *const u64, ptr);
                assert_eq!(*cause, 77);
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn four_official_mor_recipes_match_trusted_metadata_identity_facts() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/paimon-standard-v1/pk_mor");
    let schema = crate::json::parse_schema(
        &std::fs::read(root.join("schema/schema-0")).unwrap(),
        0,
        live,
    )
    .unwrap();
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "../../../test-data/paimon-standard-v1/METADATA_ORACLE.json"
    ))
    .unwrap();
    let mut cases = 0;
    for case in oracle["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["table"] == "pk_mor")
    {
        let id = case["snapshotId"].as_i64().unwrap();
        let snapshot = crate::json::parse_snapshot(
            &std::fs::read(root.join(format!("snapshot/snapshot-{id}"))).unwrap(),
            id,
            live,
        )
        .unwrap();
        // No-default recipe check uses independently observed ACTIVE ADD facts.
        // It does not stand in for complete OCF capture or physical row reads.
        let entries: Vec<_> = case["officialMetadataActiveFiles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                let mut e = entry(f["identity"]["fileName"].as_str().unwrap());
                e.file.file_size = f["fileSize"].as_i64().unwrap();
                e.file.row_count = f["physicalRowCount"].as_i64().unwrap();
                e.file.level = f["identity"]["level"].as_i64().unwrap() as i32;
                e.file.schema_id = f["schemaId"].as_i64().unwrap();
                e
            })
            .collect();
        let plan = recipe(&schema, &snapshot, &entries);
        assert_eq!(plan.files.len(), entries.len());
        assert_eq!(plan.stored_key_field_id, 1_073_741_823);
        for file in &plan.files {
            assert_eq!(
                std::fs::metadata(root.join(&file.relative_path))
                    .unwrap()
                    .len(),
                file.declared_size
            );
        }
        cases += 1;
    }
    assert_eq!(cases, 4);
}

#[cfg(feature = "metadata-zstd")]
#[test]
fn actual_complete_base_plus_delta_members_produce_all_four_official_mor_recipes() {
    use crate::{normalize, ocf};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/paimon-standard-v1/pk_mor");
    let schema = crate::json::parse_schema(
        &std::fs::read(root.join("schema/schema-0")).unwrap(),
        0,
        live,
    )
    .unwrap();
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "../../../test-data/paimon-standard-v1/METADATA_ORACLE.json"
    ))
    .unwrap();
    let mut cases = 0;
    for case in oracle["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["table"] == "pk_mor")
    {
        let id = case["snapshotId"].as_i64().unwrap();
        let snapshot = crate::json::parse_snapshot(
            &std::fs::read(root.join(format!("snapshot/snapshot-{id}"))).unwrap(),
            id,
            live,
        )
        .unwrap();
        let mut lists = Vec::new();
        for list in [&snapshot.base_manifest_list, &snapshot.delta_manifest_list] {
            ocf::visit_records(
                &std::fs::read(root.join("manifest").join(&list.name)).unwrap(),
                || Ok::<_, normalize::NormalizeError>(()),
                normalize::validate_list_schema,
                |writer, datum| {
                    lists.push(normalize::normalize_list(writer, datum)?);
                    Ok(())
                },
            )
            .unwrap();
        }
        manifest::validate_manifest_list(&lists, ManifestLimits::default(), live).unwrap();
        let mut entries = Vec::new();
        for member in &lists {
            ocf::visit_records(
                &std::fs::read(root.join("manifest").join(&member.file_name)).unwrap(),
                || Ok::<_, normalize::NormalizeError>(()),
                normalize::validate_entry_schema,
                |writer, datum| {
                    entries.push(normalize::normalize_entry(writer, datum)?);
                    Ok(())
                },
            )
            .unwrap();
        }
        let plan = recipe(&schema, &snapshot, &entries);
        let expected = case["officialMetadataActiveFiles"].as_array().unwrap();
        assert_eq!(plan.files.len(), expected.len());
        for file in &plan.files {
            let entry = &entries[file.entry_index];
            let expected = expected
                .iter()
                .find(|e| e["identity"]["fileName"] == entry.file.file_name)
                .unwrap();
            assert_eq!(
                entry.file.level as i64,
                expected["identity"]["level"].as_i64().unwrap()
            );
            assert_eq!(
                entry.bucket as i64,
                expected["identity"]["bucket"].as_i64().unwrap()
            );
            assert_eq!(file.declared_size, expected["fileSize"].as_u64().unwrap());
            assert_eq!(file.declared_rows, expected["physicalRowCount"].as_u64());
            assert_eq!(entry.file.schema_id, expected["schemaId"].as_i64().unwrap());
            assert_eq!(
                file.relative_path,
                format!("bucket-0/{}", entry.file.file_name)
            );
            assert_eq!(
                std::fs::metadata(root.join(&file.relative_path))
                    .unwrap()
                    .len(),
                file.declared_size
            );
        }
        cases += 1;
    }
    assert_eq!(cases, 4);
}

#[test]
fn each_closed_axis_and_path_geometry_refuses_before_recipe_construction() {
    let schema = schema();
    let snapshot = snapshot();
    let entries = [entry("a.parquet")];
    let hard = Limits::default();
    let wider = [
        Limits {
            max_files: hard.max_files + 1,
            ..hard
        },
        Limits {
            max_columns: hard.max_columns + 1,
            ..hard
        },
        Limits {
            max_name_bytes: hard.max_name_bytes + 1,
            ..hard
        },
        Limits {
            max_path_bytes: usize::MAX,
            ..hard
        },
        Limits {
            max_output_bytes: usize::MAX,
            ..hard
        },
        Limits {
            max_work_steps: u64::MAX,
            ..hard
        },
    ];
    for limits in wider {
        let (result, calls) =
            measured(|| plan_primary_key(input(&schema, Some(&snapshot), &entries), limits, live));
        assert!(matches!(result, Err(Error::Limit("policy"))));
        assert_eq!(calls, 0);
    }
    // Malformed typed manifest paths fail the shared protocol before the
    // narrower PK basename/suffix classifier. Do not turn syntax into fallback.
    for name in ["../x.parquet", "x\\y.parquet", "s3:x.parquet"] {
        let entries = [entry(name)];
        assert!(matches!(
            plan_primary_key(input(&schema, Some(&snapshot), &entries), hard, live),
            Err(Error::Manifest(manifest::ManifestError::Invalid {
                record: 0,
                field: manifest::ManifestField::FileName
            }))
        ));
    }
    for name in ["x/y.parquet", "x.PARQUET"] {
        assert_eq!(
            refusal(&schema, &snapshot, &[entry(name)]),
            Refusal::FileLayout
        );
    }
    let plan = recipe(&schema, &snapshot, &entries);
    let path = plan.files[0].relative_path.len();
    assert!(matches!(
        plan_primary_key(
            input(&schema, Some(&snapshot), &entries),
            Limits {
                max_path_bytes: path,
                ..hard
            },
            live
        )
        .unwrap(),
        Admission::PrimaryKey(_)
    ));
    assert!(matches!(
        plan_primary_key(
            input(&schema, Some(&snapshot), &entries),
            Limits {
                max_path_bytes: path - 1,
                ..hard
            },
            live
        ),
        Err(Error::Limit("path bytes"))
    ));
}

fn dv_schema() -> Schema {
    crate::json::parse_schema(
        include_bytes!("../../../test-data/paimon-standard-v1/pk_dv/schema/schema-0"),
        0,
        live,
    )
    .unwrap()
}
fn dv_index() -> crate::normalize::IndexManifestEntry {
    crate::normalize::IndexManifestEntry {
        version: 1,
        kind: FileKind::Add,
        partition: vec![0; 12],
        bucket: 0,
        index_type: "DELETION_VECTORS".into(),
        file_name: "index-test".into(),
        file_size: 31,
        row_count: 1,
        deletion_vector_ranges: Some(vec![Some(crate::normalize::DeletionVectorRange {
            data_file_name: "data-a.parquet".into(),
            offset: 1,
            length: 22,
            cardinality: Some(1),
        })]),
        external_path: None,
        global_index: None,
    }
}
#[test]
fn dv_recipe_uses_one_original_reconciliation_and_preserves_known_absent_vs_complete_roles() {
    let schema = dv_schema();
    let mut snapshot = snapshot();
    let mut e = entry("data-a.parquet");
    e.file.level = 5;
    let entries = [e];
    let absent = recipe(&schema, &snapshot, &entries);
    assert!(absent.dv_enabled);
    assert_eq!(absent.dv_role, deletion_association::IndexRole::KnownAbsent);
    assert_eq!(absent.dv_payload_count, 0);
    snapshot.index_manifest = Some("index-manifest-test".into());
    let indexes = [dv_index()];
    let result = plan_primary_key(
        Input {
            indexes: Some(&indexes),
            ..input(&schema, Some(&snapshot), &entries)
        },
        Limits::default(),
        live,
    )
    .unwrap();
    let Admission::PrimaryKey(result) = result else {
        panic!("DV metadata association refused")
    };
    assert_eq!(result.dv_payload_count, 1);
    assert_eq!(result.dv_payloads[0].unwrap().index_record, 0);
    assert!(std::ptr::eq(
        result.dv_payloads[0].unwrap().metadata,
        &indexes[0]
    ));
    assert_eq!(result.dv_ranges[0].unwrap().file_entry, 0);
}
#[test]
fn dv_metadata_null_ambiguous_and_foreign_or_partial_mor_profiles_never_become_no_dv() {
    let schema = dv_schema();
    let mut snapshot = snapshot();
    snapshot.index_manifest = Some("index-manifest-test".into());
    let mut e = entry("data-a.parquet");
    e.file.level = 5;
    let entries = [e];
    let mut indexes = vec![dv_index()];
    indexes[0].deletion_vector_ranges = None;
    assert!(matches!(
        plan_primary_key(
            Input {
                indexes: Some(&indexes),
                ..input(&schema, Some(&snapshot), &entries)
            },
            Limits::default(),
            live
        )
        .unwrap(),
        Admission::Unsupported(Refusal::DeletionVectors("unknown DV ranges"))
    ));
    indexes = vec![dv_index(), dv_index()];
    indexes[1].file_name = "index-second".into();
    assert!(matches!(
        plan_primary_key(
            Input {
                indexes: Some(&indexes),
                ..input(&schema, Some(&snapshot), &entries)
            },
            Limits::default(),
            live
        ),
        Err(Error::Invalid("duplicate bucketed index lifecycle"))
    ));
    let mut foreign = schema.clone();
    foreign
        .options
        .insert("deletion-vectors.merge-on-read".into(), "true".into());
    assert_eq!(refusal(&foreign, &snapshot, &entries), Refusal::Options);
    let mut l0 = entries.clone();
    l0[0].file.level = 0;
    assert!(matches!(
        plan_primary_key(
            Input {
                indexes: Some(&[dv_index()]),
                ..input(&schema, Some(&snapshot), &l0)
            },
            Limits::default(),
            live
        )
        .unwrap(),
        Admission::Unsupported(Refusal::DeletionVectors("active DV Level-0"))
    ));
}
