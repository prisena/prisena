use super::super::input::{IndexCapture, ListCapture, MemberKind, SchemaCapture};
use super::*;
use prisena_paimon::json;
use std::sync::Arc;

// Descriptor-free protocol fixtures: no SDK TableMemberId, Job or source
// authority is manufactured. The actual Open pipeline needs its own tests.
fn witness() -> LocalSourceWitness {
    LocalSourceWitness {
        device: 1,
        inode: 2,
        length: 32,
        modified_seconds: -3,
        modified_nanoseconds: 4,
        changed_seconds: 5,
        changed_nanoseconds: 6,
    }
}
fn entry() -> manifest::ManifestEntry {
    manifest::ManifestEntry {
        version: 2,
        kind: manifest::FileKind::Add,
        partition: vec![0; 12],
        bucket: 0,
        total_buckets: -1,
        file: manifest::DataFileMeta {
            file_name: "a.parquet".into(),
            file_size: 32,
            row_count: -1,
            file_source: Some(0),
            ..Default::default()
        },
    }
}
fn live() -> Result<(), AdapterFailure> {
    Ok(())
}
fn inspection() -> Inspection {
    let schema = json::parse_schema(
        br#"{"version":3,"id":0,"highestFieldId":31,"fields":[{"id":7,"name":"id","type":"INT NOT NULL"},{"id":31,"name":"text","type":"STRING"}],"partitionKeys":[],"primaryKeys":[],"options":{"file.format":"parquet","file.compression":"uncompressed","write-only":"true"},"timeMillis":0}"#,
        0,
        live,
    )
    .unwrap();
    let snapshot = json::parse_snapshot(
        br#"{"version":3,"id":1,"schemaId":0,"baseManifestList":"base","deltaManifestList":"delta","commitUser":"unit","commitIdentifier":1,"commitKind":"APPEND","timeMillis":0,"nextRowId":0}"#,
        1,
        live,
    )
    .unwrap();
    let entries = vec![entry()];
    let files = manifest::reconcile(&entries, manifest::ManifestLimits::default(), live).unwrap();
    Inspection {
        source_revision: "original-metadata-revision".into(),
        snapshot: Some(snapshot),
        snapshot_member: None,
        schemas: vec![SchemaCapture { member: 0, schema }],
        members: vec![Member {
            relative: "schema/schema-0".into(),
            kind: MemberKind::Schema,
            witness: LocalSourceWitness {
                inode: 100,
                ..witness()
            },
            bytes: Arc::from([]),
        }],
        lists: vec![],
        manifests: vec![],
        entries,
        changelog_entries: vec![],
        indexes: vec![],
        files,
        latest_hint: None,
        decoded_bytes: 0,
    }
}
fn refusal(inspection: &Inspection) -> RowRefusal {
    match plan(inspection, live).unwrap() {
        Recipe::MetadataOnly(reason) => reason,
        Recipe::Append(_) => panic!("expected a row-profile refusal"),
    }
}

#[test]
fn exact_all_records_and_declared_empty_roles_reach_the_leaf_policy() {
    let mut value = inspection();
    let Recipe::Append(recipe) = plan(&value, live).unwrap() else {
        panic!("ordinary append should produce a source-free recipe")
    };
    assert_eq!(recipe.files.len(), 1);
    assert_eq!(recipe.files[0].relative_path, "bucket-0/a.parquet");
    assert_eq!(recipe.columns[0].field_index, 0);
    assert_eq!(recipe.columns[0].field.id, 7);
    assert!(!recipe.columns[0].nullable);
    drop(recipe);
    // A DELETE outside the caller's retained active-index set must still be
    // passed to the leaf; this bridge never plans from inspection.files alone.
    let mut deleted = value.entries[0].clone();
    deleted.kind = manifest::FileKind::Delete;
    value.entries.push(deleted);
    assert_eq!(refusal(&value), RowRefusal::Profile(AppendRefusal::Deletes));
    value.entries.pop();
    value.indexes.push(IndexCapture {
        member: 0,
        entries: vec![],
    });
    assert_eq!(
        refusal(&value),
        RowRefusal::Profile(AppendRefusal::IndexOrChangelog)
    );
    value.indexes.clear();
    value.lists.push(ListCapture {
        role: ListRole::Changelog,
        member: 0,
        entries: vec![],
    });
    assert_eq!(
        refusal(&value),
        RowRefusal::Profile(AppendRefusal::IndexOrChangelog)
    );
    value.lists.clear();
    value.snapshot = None;
    value.entries.clear();
    let Recipe::Append(recipe) = plan(&value, live).unwrap() else {
        panic!("schema-only append")
    };
    assert_eq!(recipe.snapshot_id, None);
    assert!(recipe.files.is_empty());
    assert_eq!(recipe.columns.len(), 2);
}

#[test]
fn opaque_invalid_partition_remains_metadata_but_original_interruption_does_not() {
    let mut value = inspection();
    value.entries[0].partition.truncate(11);
    assert_eq!(refusal(&value), RowRefusal::InvalidPartition);
    let original = AdapterFailure::new("originalCancelCategory", "original-job-subject");
    let result = plan(&value, || Err(original.clone()));
    match result {
        Err(error) => assert_eq!(error, original),
        Ok(_) => panic!("interruption cannot become a metadata-only row shortfall"),
    }
    value.entries[0].partition = vec![0; 12];
    value.entries[0].file.schema_id = 1;
    assert_eq!(
        refusal(&value),
        RowRefusal::Profile(AppendRefusal::SchemaEvolution)
    );
    value.entries[0].file.schema_id = 0;
    value.schemas.clear();
    assert_eq!(
        plan(&value, live).err().unwrap().code,
        "paimonInvalidMetadata"
    );
}

#[test]
fn original_input_member_and_temporary_fd_capacity_is_shared() {
    assert_eq!(capacity(112, 16).unwrap(), None);
    assert_eq!(capacity(113, 16).unwrap(), Some(RowRefusal::MemberCapacity));
    assert_eq!(capacity(128, 0).unwrap(), None);
    assert!(capacity(129, 0).is_err());
    assert!(capacity(1, 17).is_err());
    let limits = input::table_input_limits();
    assert_eq!(limits.max_members, 128);
    assert_eq!(limits.max_descriptors, 133);
    assert_eq!(1 + 112 + 16 + 4, limits.max_descriptors);
    assert!(working_storage_bytes().unwrap() < 2 * 1024 * 1024);
}

#[test]
fn observed_size_and_all_metadata_or_prior_inode_aliases_refuse_explicitly() {
    let mut observed = witness();
    let mut metadata = inspection().members;
    assert!(verify_observation("bucket-0/a.parquet", 32, observed, &metadata, []).is_ok());
    observed.length += 1;
    let error = verify_observation("bucket-0/a.parquet", 32, observed, &metadata, []).unwrap_err();
    assert_eq!(
        (&*error.code, &*error.subject),
        ("sourceChanged", "paimon-data-size")
    );
    observed = witness();
    metadata[0].kind = MemberKind::LatestHint;
    metadata[0].relative = "snapshot/LATEST".into();
    metadata[0].witness = observed;
    let error = verify_observation("bucket-0/a.parquet", 32, observed, &metadata, []).unwrap_err();
    assert_eq!(
        (&*error.code, &*error.subject),
        ("paimonDataMemberAlias", "metadata-file")
    );
    metadata[0].witness.device += 1;
    assert!(verify_observation("bucket-0/a.parquet", 32, observed, &metadata, []).is_ok());
    let error = verify_observation(
        "bucket-0/a.parquet",
        32,
        observed,
        &metadata,
        [("bucket-1/another.parquet", observed)],
    )
    .unwrap_err();
    assert_eq!(
        (&*error.code, &*error.subject),
        ("paimonDataMemberAlias", "data-file")
    );
    let error = verify_observation(
        "bucket-0/a.parquet",
        32,
        observed,
        &metadata,
        [(
            "bucket-0/a.parquet",
            LocalSourceWitness {
                inode: 999,
                ..observed
            },
        )],
    )
    .unwrap_err();
    assert_eq!(error.code, "paimonDataMemberAlias");
    // Source poison/path bytes never enter an owned failure payload.
    let error =
        verify_observation("private-source-poison", 0, observed, &metadata, []).unwrap_err();
    assert!(!format!("{error:?}").contains("private-source-poison"));
}

fn revision_with(
    entry: &manifest::ManifestEntry,
    path: &str,
    witness: LocalSourceWitness,
    metadata_revision: &str,
    schema: i64,
    snapshot: Option<i64>,
    rows: Option<u64>,
) -> String {
    let columns = [ColumnBinding {
        field_index: 0,
        kind: ScalarKind::Int,
        nullable: false,
    }];
    let mut revision = Revision::new(metadata_revision, schema, snapshot, &columns, 1).unwrap();
    revision.file(entry, path, 32, rows, witness, live).unwrap();
    revision.finish().unwrap()
}
fn revision(entry: &manifest::ManifestEntry, witness: LocalSourceWitness) -> String {
    revision_with(
        entry,
        "bucket-0/a.parquet",
        witness,
        "metadata-v1",
        0,
        Some(1),
        None,
    )
}

#[test]
fn held_revision_covers_all_seven_original_identity_fields_and_all_witness_fields() {
    let original = entry();
    let observed = witness();
    let baseline = revision(&original, observed);
    assert!(baseline.starts_with(REVISION_PREFIX));
    assert_eq!(baseline.len(), REVISION_BYTES);
    for field in 0..7 {
        let mut changed = original.clone();
        match field {
            0 => changed.partition[8] = 1,
            1 => changed.bucket = 1,
            2 => changed.file.level = 1,
            3 => changed.file.file_name = "b.parquet".into(),
            4 => changed.file.extra_files.push("sidecar".into()),
            5 => changed.file.embedded_index = Some(vec![]),
            6 => changed.file.external_path = Some(String::new()),
            _ => unreachable!(),
        }
        assert_ne!(
            revision(&changed, observed),
            baseline,
            "identity field {field}"
        );
    }
    for field in 0..7 {
        let mut changed = observed;
        match field {
            0 => changed.device += 1,
            1 => changed.inode += 1,
            2 => changed.length += 1,
            3 => changed.modified_seconds += 1,
            4 => changed.modified_nanoseconds += 1,
            5 => changed.changed_seconds += 1,
            6 => changed.changed_nanoseconds += 1,
            _ => unreachable!(),
        }
        assert_ne!(
            revision(&original, changed),
            baseline,
            "witness field {field}"
        );
    }
    assert_ne!(
        revision_with(
            &original,
            "bucket-1/a.parquet",
            observed,
            "metadata-v1",
            0,
            Some(1),
            None
        ),
        baseline
    );
    assert_ne!(
        revision_with(
            &original,
            "bucket-0/a.parquet",
            observed,
            "metadata-v2",
            0,
            Some(1),
            None
        ),
        baseline
    );
    assert_ne!(
        revision_with(
            &original,
            "bucket-0/a.parquet",
            observed,
            "metadata-v1",
            1,
            Some(1),
            None
        ),
        baseline
    );
    assert_ne!(
        revision_with(
            &original,
            "bucket-0/a.parquet",
            observed,
            "metadata-v1",
            0,
            Some(2),
            None
        ),
        baseline
    );
    assert_ne!(
        revision_with(
            &original,
            "bucket-0/a.parquet",
            observed,
            "metadata-v1",
            0,
            Some(1),
            Some(0)
        ),
        baseline
    );
    assert_ne!(
        revision_with(
            &original,
            "bucket-0/a.parquet",
            observed,
            "metadata-v1",
            0,
            None,
            None
        ),
        baseline
    );
}

#[test]
fn revision_does_not_publish_a_prefix_or_swallow_the_original_interrupt() {
    let original = entry();
    let observed = witness();
    let mut partial = Revision::new("metadata", 0, Some(1), &[], 2).unwrap();
    partial
        .file(&original, "bucket-0/a.parquet", 32, None, observed, live)
        .unwrap();
    assert!(partial.finish().is_err());
    let mut stopped = Revision::new("metadata", 0, Some(1), &[], 1).unwrap();
    let original_error = AdapterFailure::new("originalSourceRevoked", "source");
    let error = stopped
        .file(&original, "bucket-0/a.parquet", 32, None, observed, || {
            Err(original_error.clone())
        })
        .unwrap_err();
    assert_eq!(error, original_error);
    assert!(stopped.finish().is_err());
    // Extra identities are length-delimited: no concatenate-and-hash ambiguity.
    let mut left = original.clone();
    left.file.extra_files = vec!["ab".into(), "c".into()];
    let mut right = original;
    right.file.extra_files = vec!["a".into(), "bc".into()];
    assert_ne!(revision(&left, observed), revision(&right, observed));
}

#[test]
fn independent_retention_audit_observes_unused_vec_and_string_capacity() {
    let revision = Revision::new("metadata", 0, None, &[], 0)
        .unwrap()
        .finish()
        .unwrap();
    let mut path = String::new();
    path.try_reserve_exact(255).unwrap();
    path.push('x');
    let base_capacity = path.capacity();
    let before = audit_bindings(4, 4, [&path], &revision).unwrap();
    path.try_reserve_exact(1000).unwrap();
    let after = audit_bindings(4, 4, [&path], &revision).unwrap();
    assert_eq!(after - before, path.capacity() - base_capacity);
    assert_eq!(path.len(), 1, "only owned capacity changed");
    let with_more_slots = audit_bindings(5, 5, [&path], &revision).unwrap();
    assert_eq!(
        with_more_slots - after,
        size_of::<ColumnBinding>() + size_of::<DataBinding>()
    );
    assert!(audit_bindings(MAX_COLUMNS + 1, 1, [&path], &revision).is_err());
    assert!(audit_bindings(1, 0, [&path], &revision).is_err());
    path.try_reserve_exact(MAX_PATH_BYTES + 1).unwrap();
    assert!(audit_bindings(1, 1, [&path], &revision).is_err());
}
