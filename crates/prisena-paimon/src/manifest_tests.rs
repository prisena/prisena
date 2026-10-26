use super::*;
use std::convert::Infallible;

fn live() -> Result<(), Infallible> {
    Ok(())
}

fn entry(name: &str, kind: FileKind) -> ManifestEntry {
    ManifestEntry {
        version: 2,
        kind,
        partition: vec![0, 0, 0, 0],
        bucket: 0,
        total_buckets: 1,
        file: DataFileMeta {
            file_name: name.into(),
            file_size: 32,
            row_count: 3,
            min_sequence_number: 0,
            max_sequence_number: 2,
            schema_id: 0,
            ..Default::default()
        },
    }
}

fn list(name: &str) -> ManifestListEntry {
    ManifestListEntry {
        version: 2,
        file_name: name.into(),
        file_size: 128,
        num_added_files: 2,
        num_deleted_files: 1,
        schema_id: 0,
        ..Default::default()
    }
}

fn reconcile_ok(entries: &[ManifestEntry]) -> SnapshotFiles {
    reconcile(entries, ManifestLimits::default(), live).unwrap()
}

#[test]
fn base_and_delta_net_all_deletes_in_every_permutation() {
    let old = entry("same.parquet", FileKind::Add);
    let mut deleted = old.clone();
    deleted.kind = FileKind::Delete;
    let mut promoted = old.clone();
    promoted.file.level = 1;
    let records = [
        old,
        deleted,
        promoted,
        entry("other.parquet", FileKind::Add),
    ];
    for a in 0..4 {
        for b in 0..4 {
            for c in 0..4 {
                for d in 0..4 {
                    let order = [a, b, c, d];
                    if (0..4).any(|i| (i + 1..4).any(|j| order[i] == order[j])) {
                        continue;
                    }
                    let input: Vec<_> = order.into_iter().map(|i| records[i].clone()).collect();
                    let result = reconcile_ok(&input);
                    let active: Vec<_> = result
                        .active_indices
                        .iter()
                        .map(|i| (input[*i].file.file_name.as_str(), input[*i].file.level))
                        .collect();
                    assert_eq!(active, [("other.parquet", 0), ("same.parquet", 1)]);
                    assert_eq!((result.observed_adds, result.observed_deletes), (3, 1));
                }
            }
        }
    }
}

#[test]
fn delete_can_drop_nonidentity_stats_and_still_cancel_add() {
    let mut add = entry("a.parquet", FileKind::Add);
    add.file.key_stats = Some(BinaryTableStats {
        min_values: vec![3],
        max_values: vec![7],
        null_counts: Some(vec![Some(0)]),
    });
    let mut delete = add.clone();
    delete.kind = FileKind::Delete;
    delete.file.key_stats = None;
    delete.file.file_source = Some(1);
    assert!(reconcile_ok(&[delete, add]).active_indices.is_empty());
}

#[test]
fn all_seven_identity_fields_participate_without_normalizing_partition() {
    let original = entry("a.parquet", FileKind::Delete);
    for field in 0..7 {
        let mut add = original.clone();
        add.kind = FileKind::Add;
        match field {
            0 => add.partition = vec![0, 0, 0, 1],
            1 => {
                add.bucket = 1;
                add.total_buckets = 2;
            }
            2 => add.file.level = 1,
            3 => add.file.file_name = "b.parquet".into(),
            4 => add.file.extra_files = vec!["a.parquet.index".into()],
            5 => add.file.embedded_index = Some(vec![0]),
            6 => add.file.external_path = Some("file:///outside/a.parquet".into()),
            _ => unreachable!(),
        }
        let input = [original.clone(), add];
        let result = reconcile_ok(&input);
        assert_eq!(result.active_indices, [1], "identity field {field}");
        assert_ne!(input[0].identity(), input[1].identity());
    }
}

#[test]
fn identity_preserves_extra_file_order_and_absent_vs_empty_index() {
    let mut delete = entry("a.parquet", FileKind::Delete);
    delete.file.extra_files = vec!["one.index".into(), "two.index".into()];
    let mut add = delete.clone();
    add.kind = FileKind::Add;
    add.file.extra_files.reverse();
    assert_eq!(reconcile_ok(&[delete, add]).active_indices, [1]);
    let delete = entry("b.parquet", FileKind::Delete);
    let mut add = delete.clone();
    add.kind = FileKind::Add;
    add.file.embedded_index = Some(Vec::new());
    assert_eq!(reconcile_ok(&[delete, add]).active_indices, [1]);
}

#[test]
fn same_kind_duplicate_and_conflict_have_explicit_refusals() {
    for kind in [FileKind::Add, FileKind::Delete] {
        let original = entry("a.parquet", kind);
        let repeated = [original.clone(), original.clone()];
        assert!(
            matches!(reconcile(&repeated, ManifestLimits::default(), live), Err(ManifestError::DuplicateIdentity { kind: k, .. }) if k == kind)
        );
        let mut changed = original.clone();
        changed.file.file_size += 1;
        assert!(
            matches!(reconcile(&[original, changed], ManifestLimits::default(), live), Err(ManifestError::ConflictingIdentity { kind: k, .. }) if k == kind)
        );
    }
}

#[test]
fn duplicate_is_not_hidden_by_an_opposite_kind() {
    let add = entry("a.parquet", FileKind::Add);
    let mut delete = add.clone();
    delete.kind = FileKind::Delete;
    assert!(matches!(
        reconcile(&[add.clone(), delete, add], ManifestLimits::default(), live),
        Err(ManifestError::DuplicateIdentity { .. })
    ));
}

#[test]
fn external_and_special_layout_evidence_is_preserved_and_flagged() {
    let mut add = entry("a.parquet", FileKind::Add);
    add.file.external_path = Some("s3://foreign/bucket/a.parquet".into());
    add.file.first_row_id = Some(8);
    add.file.write_cols = Some(vec!["value".into()]);
    add.file.write_cols_sequences = Some(vec![22]);
    add.file.file_source = Some(17);
    let records = [add];
    let result = reconcile_ok(&records);
    assert_eq!(
        result.row_limitations,
        [
            RowSourceLimitation::ExternalPath,
            RowSourceLimitation::RowTracking,
            RowSourceLimitation::DataEvolution,
            RowSourceLimitation::UnknownFileSource
        ]
    );
    assert_eq!(
        records[0].file.external_path.as_deref(),
        Some("s3://foreign/bucket/a.parquet")
    );
    assert_eq!(records[0].partition, [0, 0, 0, 0]);
    let mut delete = records[0].clone();
    delete.kind = FileKind::Delete;
    assert!(
        reconcile_ok(&[records[0].clone(), delete])
            .row_limitations
            .is_empty()
    );
}

#[test]
fn unknown_physical_count_and_optional_stats_stay_unknown() {
    let mut add = entry("a.parquet", FileKind::Add);
    add.file.row_count = -1;
    add.file.delete_row_count = Some(3);
    add.file.value_stats = Some(BinaryTableStats {
        min_values: vec![],
        max_values: vec![],
        null_counts: Some(vec![None, Some(3)]),
    });
    assert_eq!(reconcile_ok(&[add]).active_indices, [0]);
    assert_ne!(BinaryTableStats::default().null_counts, Some(Vec::new()));
}

#[test]
fn source_names_are_normal_relative_without_decoding_escape_spellings() {
    for name in [
        "",
        "/a",
        "../a",
        "a/../b",
        "a//b",
        "./a",
        "a/.",
        "a/",
        "C:a",
        "a\\b",
        "a\0b",
        "a\u{0085}b",
    ] {
        assert!(
            matches!(
                reconcile(
                    &[entry(name, FileKind::Add)],
                    ManifestLimits::default(),
                    live
                ),
                Err(ManifestError::Invalid {
                    field: ManifestField::FileName,
                    ..
                })
            ),
            "{name:?}"
        );
    }
    let valid = [
        entry("literal%2Fname.parquet", FileKind::Add),
        entry("α/名字.parquet", FileKind::Add),
    ];
    assert_eq!(reconcile_ok(&valid).active_indices.len(), 2);
    let mut bad_extra = entry("a.parquet", FileKind::Add);
    bad_extra.file.extra_files = vec!["../escape.index".into()];
    assert!(matches!(
        reconcile(&[bad_extra], ManifestLimits::default(), live),
        Err(ManifestError::Invalid {
            field: ManifestField::ExtraFiles,
            ..
        })
    ));
}

#[test]
fn numeric_and_optional_alignment_contracts_refuse_malformed_evidence() {
    for field in 0..11 {
        let mut add = entry("a.parquet", FileKind::Add);
        match field {
            0 => add.version = 1,
            1 => add.file.file_size = -1,
            2 => add.file.row_count = -2,
            3 => add.file.schema_id = -1,
            4 => add.file.level = -1,
            5 => add.bucket = -1,
            6 => add.total_buckets = 0,
            7 => add.file.min_sequence_number = 3,
            8 => add.file.delete_row_count = Some(4),
            9 => add.file.first_row_id = Some(-1),
            10 => add.file.write_cols_sequences = Some(vec![1]),
            _ => unreachable!(),
        }
        assert!(
            matches!(
                reconcile(&[add], ManifestLimits::default(), live),
                Err(ManifestError::Invalid { .. })
            ),
            "field {field}"
        );
    }
}

#[test]
fn entry_count_total_capacity_work_and_output_limits_precede_success() {
    let records = [
        entry("a.parquet", FileKind::Add),
        entry("b.parquet", FileKind::Add),
    ];
    let baseline = reconcile_ok(&records);
    let exact = ManifestLimits {
        max_entries: 2,
        max_total_bytes: baseline.input_storage_bytes,
        max_work_steps: baseline.work_steps,
        ..Default::default()
    };
    assert_eq!(reconcile(&records, exact, live).unwrap(), baseline);
    for (limits, expected) in [
        (
            ManifestLimits {
                max_entries: 1,
                ..exact
            },
            ManifestLimit::Entries,
        ),
        (
            ManifestLimits {
                max_total_bytes: baseline.input_storage_bytes - 1,
                ..exact
            },
            ManifestLimit::TotalBytes,
        ),
        (
            ManifestLimits {
                max_work_steps: baseline.work_steps - 1,
                ..exact
            },
            ManifestLimit::Work,
        ),
        (
            ManifestLimits {
                max_output_bytes: 0,
                ..exact
            },
            ManifestLimit::OutputBytes,
        ),
        (
            ManifestLimits {
                max_field_bytes: 1,
                ..exact
            },
            ManifestLimit::FieldBytes,
        ),
        (
            ManifestLimits {
                max_path_bytes: 1,
                ..exact
            },
            ManifestLimit::PathBytes,
        ),
        (
            ManifestLimits {
                max_path_components: 0,
                ..exact
            },
            ManifestLimit::PathComponents,
        ),
    ] {
        assert_eq!(
            reconcile(&records, limits, live),
            Err(ManifestError::Limit(expected))
        );
    }
    let overwide = ManifestLimits {
        max_entries: ManifestLimits::default().max_entries + 1,
        ..Default::default()
    };
    assert_eq!(
        reconcile(&[], overwide, live),
        Err(ManifestError::Limit(ManifestLimit::Policy))
    );
}

#[test]
fn unused_retained_capacity_and_nested_collection_limits_are_checked() {
    let mut record = entry("a.parquet", FileKind::Add);
    record.file.extra_files = Vec::with_capacity(5);
    let limits = ManifestLimits {
        max_collection_items: 4,
        ..Default::default()
    };
    assert_eq!(
        reconcile(&[record], limits, live),
        Err(ManifestError::Limit(ManifestLimit::CollectionItems))
    );
    let mut record = entry("a.parquet", FileKind::Add);
    record.partition = Vec::with_capacity(65 * 1024);
    assert_eq!(
        reconcile(&[record], ManifestLimits::default(), live),
        Err(ManifestError::Limit(ManifestLimit::FieldBytes))
    );
}

#[test]
fn interruption_preserves_the_exact_generic_cause_during_validation_and_sort() {
    #[derive(Debug, Eq, PartialEq)]
    enum Cause {
        Cancelled(u64),
    }
    let records: Vec<_> = (0..8)
        .rev()
        .map(|n| entry(&format!("{n}.parquet"), FileKind::Add))
        .collect();
    for at in [1, 20, 100] {
        let mut calls = 0;
        let result = reconcile(&records, ManifestLimits::default(), || {
            calls += 1;
            if calls == at {
                Err(Cause::Cancelled(77))
            } else {
                Ok(())
            }
        });
        assert_eq!(
            result,
            Err(ManifestError::Interrupted(Cause::Cancelled(77)))
        );
        assert_eq!(calls, at);
    }
}

#[test]
fn complete_manifest_list_preserves_declarations_and_optional_fields() {
    let records = [list("manifest-one"), list("manifest-two")];
    let summary = validate_manifest_list(&records, ManifestLimits::default(), live).unwrap();
    assert_eq!(
        (
            summary.entries,
            summary.declared_adds,
            summary.declared_deletes
        ),
        (2, 4, 2)
    );
    let limits = ManifestLimits {
        max_manifest_list_entries: 2,
        max_total_bytes: summary.input_storage_bytes,
        max_work_steps: summary.work_steps,
        ..Default::default()
    };
    assert_eq!(
        validate_manifest_list(&records, limits, live).unwrap(),
        summary
    );
    assert_eq!(
        validate_manifest_list(
            &records,
            ManifestLimits {
                max_manifest_list_entries: 1,
                ..limits
            },
            live
        ),
        Err(ManifestError::Limit(ManifestLimit::ManifestListEntries))
    );
    assert_eq!(
        validate_manifest_list(
            &records,
            ManifestLimits {
                max_total_bytes: summary.input_storage_bytes - 1,
                ..limits
            },
            live
        ),
        Err(ManifestError::Limit(ManifestLimit::TotalBytes))
    );
    assert_eq!(
        validate_manifest_list(
            &records,
            ManifestLimits {
                max_work_steps: summary.work_steps - 1,
                ..limits
            },
            live
        ),
        Err(ManifestError::Limit(ManifestLimit::Work))
    );
    assert!(matches!(
        validate_manifest_list(
            &[list("same"), list("same")],
            ManifestLimits::default(),
            live
        ),
        Err(ManifestError::DuplicateManifest { .. })
    ));
}

#[test]
fn list_versions_bounds_stats_extra_paths_and_interruptions_are_checked() {
    for field in 0..7 {
        let mut record = list("manifest-one");
        match field {
            0 => record.version = 1,
            1 => record.num_added_files = -1,
            2 => record.min_bucket = Some(0),
            3 => {
                record.min_level = Some(2);
                record.max_level = Some(1);
            }
            4 => record.extra_files = Some(vec!["../escape".into()]),
            5 => {
                record.partition_stats = Some(BinaryTableStats {
                    null_counts: Some(vec![Some(-1)]),
                    ..Default::default()
                })
            }
            6 => record.total_buckets = Some(-1),
            _ => unreachable!(),
        }
        assert!(matches!(
            validate_manifest_list(&[record], ManifestLimits::default(), live),
            Err(ManifestError::Invalid { .. })
        ));
    }
    assert_eq!(
        validate_manifest_list(&[list("manifest-one")], ManifestLimits::default(), || Err(
            "deadline"
        )),
        Err(ManifestError::Interrupted("deadline"))
    );
}

#[test]
fn empty_snapshot_and_delete_only_have_no_fabricated_active_or_logical_rows() {
    assert_eq!(reconcile_ok(&[]), SnapshotFiles::default());
    let result = reconcile_ok(&[entry("a.parquet", FileKind::Delete)]);
    assert!(result.active_indices.is_empty());
    assert_eq!((result.observed_adds, result.observed_deletes), (0, 1));
}

#[test]
fn stream_validation_preserves_duplicate_identities_without_imposing_batch_membership() {
    let repeated = vec![entry("change.parquet", FileKind::Add); 2];
    assert!(validate_entries(&repeated, ManifestLimits::default(), live).is_ok());
    assert!(matches!(
        reconcile(&repeated, ManifestLimits::default(), live),
        Err(ManifestError::DuplicateIdentity { .. })
    ));
    let mut invalid = repeated.clone();
    invalid[1].file.file_size = -1;
    assert!(matches!(
        validate_entries(&invalid, ManifestLimits::default(), live),
        Err(ManifestError::Invalid {
            record: 1,
            field: ManifestField::FileSize
        })
    ));
    assert!(matches!(
        validate_entries(
            &repeated,
            ManifestLimits {
                max_entries: 1,
                ..ManifestLimits::default()
            },
            live
        ),
        Err(ManifestError::Limit(ManifestLimit::Entries))
    ));
    assert_eq!(
        validate_entries(&repeated, ManifestLimits::default(), || Err(
            "canceled-original"
        )),
        Err(ManifestError::Interrupted("canceled-original"))
    );
}
