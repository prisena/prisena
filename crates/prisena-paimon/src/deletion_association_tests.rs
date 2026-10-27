use super::*;
use crate::{
    manifest::{self, DataFileMeta},
    normalize::{DeletionVectorRange, GlobalIndex},
    partition::tests::measured,
};
use serde_json::json;
use std::convert::Infallible;

fn live() -> Result<(), Infallible> {
    Ok(())
}
struct Fixture {
    schema: Schema,
    snapshot: Snapshot,
    entries: Vec<ManifestEntry>,
    indexes: Vec<IndexManifestEntry>,
    captured: bool,
}
fn data(name: &str) -> ManifestEntry {
    ManifestEntry {
        version: 2,
        kind: FileKind::Add,
        partition: vec![0; 12],
        bucket: 0,
        total_buckets: 1,
        file: DataFileMeta {
            file_name: name.into(),
            file_size: 100,
            row_count: -1,
            schema_id: 0,
            level: 5,
            ..Default::default()
        },
    }
}
fn range(name: &str, offset: i32) -> Option<DeletionVectorRange> {
    Some(DeletionVectorRange {
        data_file_name: name.into(),
        offset,
        length: 22,
        cardinality: Some(1),
    })
}
fn fixture() -> Fixture {
    let schema = crate::json::parse_schema(
        include_bytes!("../../../test-data/paimon-standard-v1/pk_dv/schema/schema-0"),
        0,
        live,
    )
    .unwrap();
    let snapshot = crate::json::parse_snapshot(&serde_json::to_vec(&json!({
        "version":3,"id":1,"schemaId":0,"baseManifestList":"base","deltaManifestList":"delta",
        "commitUser":"unit","commitIdentifier":1,"commitKind":"APPEND","timeMillis":0,"indexManifest":"index-manifest-unit"
    })).unwrap(), 1, live).unwrap();
    Fixture {
        schema,
        snapshot,
        entries: vec![data("data-a.parquet")],
        indexes: vec![IndexManifestEntry {
            version: 1,
            kind: FileKind::Add,
            partition: vec![0; 12],
            bucket: 0,
            index_type: INDEX_TYPE.into(),
            file_name: "index-a".into(),
            file_size: 31,
            row_count: 1,
            deletion_vector_ranges: Some(vec![range("data-a.parquet", 1)]),
            external_path: None,
            global_index: None,
        }],
        captured: true,
    }
}
impl Fixture {
    fn reconciled(&self) -> SnapshotFiles {
        manifest::reconcile(&self.entries, manifest::ManifestLimits::default(), live).unwrap()
    }
    fn input<'a>(&'a self, reconciled: &'a SnapshotFiles) -> Input<'a> {
        Input {
            schema: &self.schema,
            snapshot: Some(&self.snapshot),
            entries: &self.entries,
            reconciled,
            indexes: self.captured.then_some(self.indexes.as_slice()),
        }
    }
}
fn check<'a>(
    f: &'a Fixture,
    active: &'a SnapshotFiles,
    limits: Limits,
) -> Result<Association<'a>, Error<Infallible>> {
    let (result, allocations) = measured(|| associate(f.input(active), limits, |_| Ok(())));
    assert_eq!(allocations, 0);
    result
}
fn refused(f: &Fixture) -> Error<Infallible> {
    let active = f.reconciled();
    check(f, &active, Limits::default()).unwrap_err()
}

#[test]
fn original_full_entry_indices_and_known_no_range_are_distinct_from_lookup_overflow() {
    let mut f = fixture();
    f.entries.insert(0, data("data-b.parquet"));
    let active = f.reconciled();
    let result = check(&f, &active, Limits::default()).unwrap();
    assert_eq!(result.role(), IndexRole::Complete);
    assert_eq!(result.payload_count(), 1);
    assert_eq!(result.range_count(), 1);
    let ordinal = active.active_indices.iter().position(|n| *n == 1).unwrap();
    let r = result.range_for_file(ordinal).unwrap().unwrap();
    assert_eq!(
        (
            r.file_entry,
            r.payload,
            r.range_ordinal,
            r.offset,
            r.declared_body_bytes,
            r.declared_cardinality
        ),
        (1, 0, 0, 1, 22, 1)
    );
    assert_eq!(result.range_for_file(1 - ordinal), Ok(None));
    assert_eq!(result.range_for_file(2), Err(LookupError::OutOfRange));
    assert_eq!(
        result.payload(0).unwrap().relative_path_bytes,
        "index/index-a".len()
    );
    assert!(std::ptr::eq(
        result.payload(0).unwrap().metadata,
        &f.indexes[0]
    ));
    assert!(result.payload(1).is_none());
}
#[test]
fn absent_and_complete_empty_manifest_and_empty_payload_have_separate_evidence() {
    let mut f = fixture();
    f.snapshot.index_manifest = None;
    f.captured = false;
    let active = f.reconciled();
    let a = check(&f, &active, Limits::default()).unwrap();
    assert_eq!(a.role(), IndexRole::KnownAbsent);
    assert_eq!((a.payload_count(), a.range_count()), (0, 0));
    f.snapshot.index_manifest = Some("index-manifest-unit".into());
    f.captured = true;
    f.indexes.clear();
    let a = check(&f, &active, Limits::default()).unwrap();
    assert_eq!(a.role(), IndexRole::Complete);
    assert_eq!(a.payload_count(), 0);
    f.indexes = fixture().indexes;
    f.indexes[0].deletion_vector_ranges = Some(vec![]);
    f.indexes[0].row_count = 0;
    f.indexes[0].file_size = 1;
    let a = check(&f, &active, Limits::default()).unwrap();
    assert_eq!((a.payload_count(), a.range_count()), (1, 0));
    assert_eq!(a.payload(0).unwrap().metadata.file_size, 1); // Query still owes actual version1.
    f.indexes[0].file_size = 2;
    assert_eq!(
        refused(&f),
        Error::Unsupported("conditional Bitmap32 coverage")
    );
}
#[test]
fn missing_and_unknown_index_evidence_never_becomes_no_dv() {
    let mut f = fixture();
    f.captured = false;
    assert_eq!(refused(&f), Error::Unsupported("uncaptured index role"));
    f.captured = true;
    f.snapshot.index_manifest = None;
    assert_eq!(refused(&f), Error::Invalid("undeclared index role"));
    let mut f = fixture();
    f.indexes[0].deletion_vector_ranges = None;
    assert_eq!(refused(&f), Error::Unsupported("unknown DV ranges"));
    f.indexes[0].deletion_vector_ranges = Some(vec![None]);
    assert_eq!(refused(&f), Error::Unsupported("null DV range"));
    f.indexes[0].deletion_vector_ranges = fixture().indexes.remove(0).deletion_vector_ranges;
    f.indexes[0].deletion_vector_ranges.as_mut().unwrap()[0]
        .as_mut()
        .unwrap()
        .cardinality = None;
    assert_eq!(refused(&f), Error::Unsupported("unknown DV cardinality"));
}
#[test]
fn every_active_l0_refuses_even_if_unreferenced_or_no_index_exists() {
    let mut f = fixture();
    let mut extra = data("data-b.parquet");
    extra.file.level = 0;
    f.entries.push(extra);
    assert_eq!(refused(&f), Error::Unsupported("active DV Level-0"));
    f.captured = false;
    f.snapshot.index_manifest = None;
    assert_eq!(refused(&f), Error::Unsupported("active DV Level-0"));
}
#[test]
fn exact_seven_options_do_not_inherit_mor_or_unknown_visibility_controls() {
    for key in fixture().schema.options.keys() {
        let mut f = fixture();
        f.schema.options.remove(key);
        assert_eq!(refused(&f), Error::Unsupported("options"));
        let mut f = fixture();
        f.schema.options.insert(key.clone(), "unknown".into());
        assert_eq!(refused(&f), Error::Unsupported("options"));
    }
    for key in [
        "deletion-vectors.merge-on-read",
        "index-file-in-data-file-dir",
        "global-index.external-path",
        "write-only",
    ] {
        let mut f = fixture();
        f.schema.options.insert(key.into(), "true".into());
        assert_eq!(refused(&f), Error::Unsupported("options"));
    }
}
#[test]
fn active_index_boundaries_defend_against_handmade_snapshotfiles_without_granting_completeness() {
    let f = fixture();
    for (indices, label) in [
        (vec![1], "active index"),
        (vec![0, 0], "duplicate active index"),
    ] {
        let a = SnapshotFiles {
            active_indices: indices,
            ..Default::default()
        };
        assert_eq!(
            check(&f, &a, Limits::default()).unwrap_err(),
            Error::Invalid(label)
        );
    }
    let mut f = fixture();
    let mut b = f.entries[0].clone();
    b.file.level = 4;
    f.entries.push(b);
    assert_eq!(
        refused(&f),
        Error::Invalid("ambiguous active data identity")
    );
    let mut f = fixture();
    f.entries[0].kind = FileKind::Delete;
    let a = SnapshotFiles {
        active_indices: vec![0],
        ..Default::default()
    };
    assert_eq!(
        check(&f, &a, Limits::default()).unwrap_err(),
        Error::Invalid("active ADD")
    );
}
#[test]
fn finalized_index_lifecycle_and_payload_aliases_are_unique_not_last_put() {
    let mut f = fixture();
    let mut second = f.indexes[0].clone();
    second.file_name = "index-b".into();
    f.indexes.push(second);
    assert_eq!(
        refused(&f),
        Error::Invalid("duplicate bucketed index lifecycle")
    );
    f.indexes[1].partition[0] = 1;
    f.indexes[1].file_name = "index-a".into();
    assert_eq!(refused(&f), Error::Invalid("aliased index payload"));
    let mut f = fixture();
    f.indexes[0].kind = FileKind::Delete;
    assert_eq!(refused(&f), Error::Unsupported("final ADD-only index"));
    f.indexes[0].kind = FileKind::Add;
    f.indexes[0].index_type = "HASH".into();
    assert_eq!(refused(&f), Error::Unsupported("index type/bucket"));
}
#[test]
fn external_global_and_non_basename_payloads_are_not_readable_paths() {
    for name in [
        "../index-a",
        "index-a/b",
        "index-a\\b",
        "index-a:remote",
        "index-a\0",
        "other-a",
    ] {
        let mut f = fixture();
        f.indexes[0].file_name = name.into();
        assert_eq!(refused(&f), Error::Unsupported("index basename"));
    }
    let mut f = fixture();
    f.indexes[0].external_path = Some("/tmp/index-a".into());
    assert_eq!(refused(&f), Error::Unsupported("external/global index"));
    f.indexes[0].external_path = None;
    f.indexes[0].global_index = Some(GlobalIndex {
        row_range_start: 0,
        row_range_end: 1,
        index_field_id: 0,
        extra_field_ids: None,
        index_meta: None,
        source_meta: None,
    });
    assert_eq!(refused(&f), Error::Unsupported("external/global index"));
}
#[test]
fn partition_bucket_and_unique_active_filename_association_are_exact() {
    let mut f = fixture();
    f.indexes[0].partition[11] = 1;
    assert_eq!(refused(&f), Error::Unsupported("inactive range target"));
    f.indexes[0].partition[11] = 0;
    f.indexes[0].bucket = 1;
    assert_eq!(refused(&f), Error::Unsupported("index type/bucket"));
    let mut f = fixture();
    f.entries[0].file.file_name = "data-other.parquet".into();
    assert_eq!(refused(&f), Error::Unsupported("inactive range target"));
    let mut f = fixture();
    let r = f.indexes[0].deletion_vector_ranges.as_mut().unwrap();
    r.push(range("data-a.parquet", 31));
    f.indexes[0].file_size = 61;
    f.indexes[0].row_count = 2;
    assert_eq!(refused(&f), Error::Invalid("duplicate range target"));
}
#[test]
fn conditional32_geometry_is_tight_and_does_not_confirm_actual_encoding() {
    for (offset, length, size) in [
        (0, 22, 31),
        (-1, 22, 31),
        (1, 3, 31),
        (1, -1, 31),
        (2, 22, 32),
        (1, 22, 32),
        (1, 22, 30),
    ] {
        let mut f = fixture();
        let r = f.indexes[0].deletion_vector_ranges.as_mut().unwrap()[0]
            .as_mut()
            .unwrap();
        r.offset = offset;
        r.length = length;
        f.indexes[0].file_size = size;
        assert!(matches!(
            refused(&f),
            Error::Invalid("range offset" | "range body declaration")
                | Error::Unsupported("conditional Bitmap32 coverage")
        ));
    }
    let mut f = fixture();
    f.entries.push(data("data-b.parquet"));
    f.indexes[0]
        .deletion_vector_ranges
        .as_mut()
        .unwrap()
        .push(range("data-b.parquet", 30));
    f.indexes[0].file_size = 61;
    f.indexes[0].row_count = 2;
    assert_eq!(
        refused(&f),
        Error::Invalid("overlapping conditional ranges")
    );
    let f = fixture();
    let active = f.reconciled();
    let a = check(&f, &active, Limits::default()).unwrap();
    assert_eq!(a.range_count(), 1); // No bytes were supplied to association.
    let unknown = [0, 0, 0, 22, 0, 0, 0, 0];
    assert!(matches!(
        crate::deletion_vector::inspect_bitmap32_prefix(&unknown, 22),
        Err(crate::deletion_vector::Error::Unsupported(_))
    ));
}
#[test]
fn range_declarations_do_not_claim_actual_eof_cardinality_or_rows() {
    let mut f = fixture();
    f.indexes[0].row_count = -1;
    assert_eq!(refused(&f), Error::Invalid("declared range count"));
    let mut f = fixture();
    f.indexes[0].deletion_vector_ranges.as_mut().unwrap()[0]
        .as_mut()
        .unwrap()
        .cardinality = Some(-1);
    assert_eq!(refused(&f), Error::Invalid("DV cardinality"));
    f.indexes[0].deletion_vector_ranges.as_mut().unwrap()[0]
        .as_mut()
        .unwrap()
        .cardinality = Some(ROWS as i64 + 1);
    assert_eq!(refused(&f), Error::Limit("declared cardinality"));
    let f = fixture();
    let active = f.reconciled();
    let a = check(&f, &active, Limits::default()).unwrap();
    assert_eq!(
        a.range_for_file(0).unwrap().unwrap().declared_cardinality,
        1
    );
    assert_eq!(f.entries[0].file.row_count, -1); // Unknown declaration does not become an EOF measurement.
}
#[test]
fn fixed_maxima_are_exact_and_every_axis_only_narrows() {
    let mut f = fixture();
    f.entries.clear();
    let mut ranges = Vec::new();
    for n in 0..FILES {
        let name = format!("data-{n}.parquet");
        f.entries.push(data(&name));
        ranges.push(range(&name, 1 + n as i32 * 30));
    }
    f.indexes[0].deletion_vector_ranges = Some(ranges);
    f.indexes[0].row_count = FILES as i64;
    f.indexes[0].file_size = 1 + FILES as i64 * 30;
    let active = f.reconciled();
    let a = check(&f, &active, Limits::default()).unwrap();
    assert_eq!((a.active_count(), a.range_count()), (FILES, FILES));
    for i in 0..FILES {
        assert_eq!(
            a.range_for_file(i).unwrap().unwrap().file_entry,
            active.active_indices[i]
        );
    }
    assert_eq!(
        check(
            &f,
            &active,
            Limits {
                max_files: FILES - 1,
                ..Default::default()
            }
        )
        .unwrap_err(),
        Error::Limit("active files")
    );
    assert_eq!(
        check(
            &f,
            &active,
            Limits {
                max_ranges: FILES - 1,
                ..Default::default()
            }
        )
        .unwrap_err(),
        Error::Limit("ranges")
    );
    assert_eq!(
        check(
            &f,
            &active,
            Limits {
                max_payloads: 0,
                ..Default::default()
            }
        )
        .unwrap_err(),
        Error::Limit("payloads")
    );
    for limits in [
        Limits {
            max_files: FILES + 1,
            ..Default::default()
        },
        Limits {
            max_payloads: FILES + 1,
            ..Default::default()
        },
        Limits {
            max_ranges: FILES + 1,
            ..Default::default()
        },
        Limits {
            max_storage_bytes: STORAGE + 1,
            ..Default::default()
        },
        Limits {
            max_work_steps: WORK + 1,
            ..Default::default()
        },
    ] {
        assert_eq!(
            check(&f, &active, limits).unwrap_err(),
            Error::Limit("policy")
        );
    }
}
#[test]
fn work_and_storage_exact_limits_precede_original_charge_and_no_local_refill_occurs() {
    let f = fixture();
    let active = f.reconciled();
    let mut paid = 0;
    let a = associate(f.input(&active), Limits::default(), |n| {
        paid += n;
        Ok::<_, Infallible>(())
    })
    .unwrap();
    let steps = a.charged_work_steps();
    assert_eq!(paid, steps);
    assert_eq!(working_storage_bytes(), size_of::<FixedStorage<'_>>());
    assert!(working_storage_bytes() <= STORAGE);
    assert!(working_storage_bytes() >= size_of::<Association<'_>>() + size_of::<Budget<'_, ()>>());
    assert_eq!(
        size_of::<Budget<'_, ()>>(),
        size_of::<Budget<'_, [u8; 8192]>>()
    );
    assert!(a.requested_storage_bytes() < working_storage_bytes());
    check(
        &f,
        &active,
        Limits {
            max_work_steps: steps,
            max_storage_bytes: working_storage_bytes(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        check(
            &f,
            &active,
            Limits {
                max_storage_bytes: working_storage_bytes() - 1,
                ..Default::default()
            }
        )
        .unwrap_err(),
        Error::Limit("storage")
    );
    let mut charged = 0;
    assert_eq!(
        associate(
            f.input(&active),
            Limits {
                max_work_steps: steps - 1,
                ..Default::default()
            },
            |n| {
                charged += n;
                Ok::<_, Infallible>(())
            }
        )
        .unwrap_err(),
        Error::Limit("work")
    );
    assert_eq!(charged, steps - 1); // Final publication step was refused BEFORE callback.
    let mut remaining = steps;
    let mut debit = |n| {
        remaining = remaining
            .checked_sub(n)
            .ok_or("same original account exhausted")?;
        Ok(())
    };
    associate(f.input(&active), Limits::default(), &mut debit).unwrap();
    assert_eq!(
        associate(f.input(&active), Limits::default(), &mut debit).unwrap_err(),
        Error::Interrupted("same original account exhausted")
    );
}
#[test]
fn every_original_callback_error_is_preserved_without_heap_or_partial_result() {
    #[derive(Debug, Eq, PartialEq)]
    struct Stop(usize);
    let f = fixture();
    let active = f.reconciled();
    let mut calls = 0;
    associate(f.input(&active), Limits::default(), |_| {
        calls += 1;
        Ok::<_, Infallible>(())
    })
    .unwrap();
    for stop in 0..calls {
        let mut reached = 0;
        let (r, allocations) = measured(|| {
            associate(f.input(&active), Limits::default(), |_| {
                let here = reached;
                reached += 1;
                if here == stop {
                    Err(Stop(here))
                } else {
                    Ok(())
                }
            })
        });
        assert_eq!(allocations, 0);
        assert_eq!(r.unwrap_err(), Error::Interrupted(Stop(stop)));
        assert_eq!(reached, stop + 1);
    }
}

#[cfg(feature = "metadata-zstd")]
#[test]
fn all_four_actual_dv_snapshots_associate_complete_manifests_against_independent_java_metadata() {
    use crate::{normalize, ocf};
    use std::{fs, path::Path};
    fn lists(path: &Path) -> Vec<manifest::ManifestListEntry> {
        let b = fs::read(path).unwrap();
        let mut out = Vec::new();
        ocf::visit_records(
            &b,
            || Ok(()),
            normalize::validate_list_schema,
            |s, d| {
                out.push(normalize::normalize_list(s, d)?);
                Ok(())
            },
        )
        .unwrap();
        out
    }
    fn entries(path: &Path) -> Vec<ManifestEntry> {
        let b = fs::read(path).unwrap();
        let mut out = Vec::new();
        ocf::visit_records(
            &b,
            || Ok(()),
            normalize::validate_entry_schema,
            |s, d| {
                out.push(normalize::normalize_entry(s, d)?);
                Ok(())
            },
        )
        .unwrap();
        out
    }
    fn indexes(path: &Path) -> Vec<IndexManifestEntry> {
        let b = fs::read(path).unwrap();
        let mut out = Vec::new();
        ocf::visit_records(
            &b,
            || Ok(()),
            normalize::validate_index_schema,
            |s, d| {
                out.push(normalize::normalize_index(s, d)?);
                Ok(())
            },
        )
        .unwrap();
        out
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-data/paimon-standard-v1");
    let table = root.join("pk_dv");
    let oracle: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("METADATA_ORACLE.json")).unwrap()).unwrap();
    let schema =
        crate::json::parse_schema(&fs::read(table.join("schema/schema-0")).unwrap(), 0, live)
            .unwrap();
    for id in [2, 4, 6, 8] {
        let s = crate::json::parse_snapshot(
            &fs::read(table.join(format!("snapshot/snapshot-{id}"))).unwrap(),
            id,
            live,
        )
        .unwrap();
        let mut all = Vec::new();
        for reference in [&s.base_manifest_list, &s.delta_manifest_list] {
            for m in lists(&table.join("manifest").join(&reference.name)) {
                all.extend(entries(&table.join("manifest").join(m.file_name)));
            }
        }
        let active = manifest::reconcile(&all, manifest::ManifestLimits::default(), live).unwrap();
        let ix = s
            .index_manifest
            .as_ref()
            .map(|name| indexes(&table.join("manifest").join(name)));
        let (a, allocations) = measured(|| {
            associate(
                Input {
                    schema: &schema,
                    snapshot: Some(&s),
                    entries: &all,
                    reconciled: &active,
                    indexes: ix.as_deref(),
                },
                Limits::default(),
                |_| Ok::<_, Infallible>(()),
            )
        });
        assert_eq!(allocations, 0);
        let a = a.unwrap();
        let o = oracle["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["table"] == "pk_dv" && c["snapshotId"] == id)
            .unwrap();
        assert_eq!(
            a.active_count(),
            o["officialMetadataActiveFiles"].as_array().unwrap().len()
        );
        assert_eq!(
            a.payload_count(),
            o["indexManifestEntries"].as_array().unwrap().len()
        );
        assert_eq!(
            a.role(),
            if id == 2 {
                IndexRole::KnownAbsent
            } else {
                IndexRole::Complete
            }
        );
        for p in 0..a.payload_count() {
            let payload = a.payload(p).unwrap();
            let expected = &o["indexManifestEntries"][p];
            assert_eq!(
                payload.metadata.file_name,
                expected["fileName"].as_str().unwrap()
            );
            assert_eq!(
                payload.metadata.file_size,
                expected["fileSize"].as_i64().unwrap()
            );
            let bytes = fs::read(table.join("index").join(&payload.metadata.file_name)).unwrap();
            assert_eq!(bytes[0], 1);
            for ordinal in 0..a.active_count() {
                if let Some(r) = a.range_for_file(ordinal).unwrap() {
                    if r.payload != p {
                        continue;
                    }
                    let e = &expected["dvRanges"][r.range_ordinal];
                    assert_eq!(
                        all[r.file_entry].file.file_name,
                        e["dataFileName"].as_str().unwrap()
                    );
                    assert_eq!(r.offset, e["offset"].as_u64().unwrap());
                    assert_eq!(r.declared_body_bytes, e["length"].as_u64().unwrap());
                    assert_eq!(r.declared_cardinality, e["cardinality"].as_u64().unwrap());
                    let prefix: &[u8; 8] = bytes[r.offset as usize..r.offset as usize + 8]
                        .try_into()
                        .unwrap();
                    let span = crate::deletion_vector::inspect_bitmap32_prefix(
                        prefix,
                        r.declared_body_bytes,
                    )
                    .unwrap();
                    assert!(r.offset as usize + span <= bytes.len()); // Actual bytes confirm only prefix geometry, not EOF/CRC/native rows.
                }
            }
        }
    }
}

#[test]
fn all_sixteen_payload_slots_preserve_opaque_partition_groups_and_one_over_refuses() {
    // Synthetic opaque groups exercise storage; this does not decode partitions
    // or claim these groups belong to the unpartitioned native PK profile.
    let mut f = fixture();
    f.entries.clear();
    f.indexes.clear();
    for n in 0..FILES {
        let mut e = data("data-a.parquet");
        e.partition[11] = n as u8;
        f.entries.push(e);
        let mut p = fixture().indexes.remove(0);
        p.partition[11] = n as u8;
        p.file_name = format!("index-{n}");
        f.indexes.push(p);
    }
    let active = f.reconciled();
    let a = check(&f, &active, Limits::default()).unwrap();
    assert_eq!(
        (a.active_count(), a.payload_count(), a.range_count()),
        (FILES, FILES, FILES)
    );
    assert_eq!(
        check(
            &f,
            &active,
            Limits {
                max_payloads: FILES - 1,
                ..Default::default()
            }
        )
        .unwrap_err(),
        Error::Limit("payloads")
    );
    f.indexes.push(fixture().indexes.remove(0));
    assert_eq!(refused(&f), Error::Limit("payloads"));
}
#[test]
fn conditional_frame_capacity_is_derived_from_the_finite_row_ceiling_not_measured_rows() {
    let mut f = fixture();
    f.indexes[0].file_size = FRAME as i64 + 1;
    let r = f.indexes[0].deletion_vector_ranges.as_mut().unwrap()[0]
        .as_mut()
        .unwrap();
    r.length = (FRAME - 8) as i32;
    r.cardinality = Some(ROWS as i64);
    let active = f.reconciled();
    check(&f, &active, Limits::default()).unwrap();
    f.indexes[0].file_size += 1;
    f.indexes[0].deletion_vector_ranges.as_mut().unwrap()[0]
        .as_mut()
        .unwrap()
        .length += 1;
    assert_eq!(refused(&f), Error::Limit("conditional frame bytes"));
}

#[test]
fn no_snapshot_is_exact_profile_known_absent_with_complete_zero_reconciliation() {
    let f = fixture();
    let empty = manifest::reconcile(&[], manifest::ManifestLimits::default(), live).unwrap();
    let input = Input {
        schema: &f.schema,
        snapshot: None,
        entries: &[],
        reconciled: &empty,
        indexes: None,
    };
    let (result, allocations) =
        measured(|| associate(input, Limits::default(), |_| Ok::<_, Infallible>(())));
    assert_eq!(allocations, 0);
    let association = result.unwrap();
    assert_eq!(association.role(), IndexRole::KnownAbsent);
    assert_eq!(association.active_count(), 0);
    assert_eq!(association.payload_count(), 0);
    assert_eq!(association.range_count(), 0);
    assert_eq!(association.range_for_file(0), Err(LookupError::OutOfRange));
    assert!(association.payload(0).is_none());
    assert!(working_storage_bytes() <= Limits::default().max_storage_bytes);
    let exact = association.charged_work_steps();
    let input = || Input {
        schema: &f.schema,
        snapshot: None,
        entries: &[],
        reconciled: &empty,
        indexes: None,
    };
    assert_eq!(
        associate(
            input(),
            Limits {
                max_work_steps: exact - 1,
                ..Limits::default()
            },
            |_| Ok::<_, Infallible>(())
        )
        .unwrap_err(),
        Error::Limit("work")
    );
    assert_eq!(
        associate(
            input(),
            Limits {
                max_work_steps: exact,
                ..Limits::default()
            },
            |_| Ok::<_, Infallible>(())
        )
        .unwrap()
        .charged_work_steps(),
        exact
    );
}

#[test]
fn no_snapshot_refuses_residue_and_does_not_turn_uncaptured_into_known_absent() {
    let f = fixture();
    let empty = SnapshotFiles::default();
    for active in [
        SnapshotFiles {
            observed_adds: 1,
            ..Default::default()
        },
        SnapshotFiles {
            observed_deletes: 1,
            ..Default::default()
        },
        SnapshotFiles {
            input_storage_bytes: 1,
            ..Default::default()
        },
        SnapshotFiles {
            work_steps: 1,
            ..Default::default()
        },
        SnapshotFiles {
            active_indices: vec![0],
            ..Default::default()
        },
    ] {
        let input = Input {
            schema: &f.schema,
            snapshot: None,
            entries: &[],
            reconciled: &active,
            indexes: None,
        };
        let (result, allocations) =
            measured(|| associate(input, Limits::default(), |_| Ok::<_, Infallible>(())));
        assert_eq!(
            result.unwrap_err(),
            Error::Invalid("no Snapshot metadata roles")
        );
        assert_eq!(allocations, 0);
    }
    for (entries, indexes) in [(&f.entries[..], None), (&[][..], Some(&[][..]))] {
        let input = Input {
            schema: &f.schema,
            snapshot: None,
            entries,
            reconciled: &empty,
            indexes,
        };
        assert_eq!(
            associate(input, Limits::default(), |_| Ok::<_, Infallible>(())).unwrap_err(),
            Error::Invalid("no Snapshot metadata roles")
        );
    }
    let mut changed = f.schema;
    changed.options.insert("lookup-wait".into(), "false".into());
    assert_eq!(
        associate(
            Input {
                schema: &changed,
                snapshot: None,
                entries: &[],
                reconciled: &empty,
                indexes: None
            },
            Limits::default(),
            |_| Ok::<_, Infallible>(())
        )
        .unwrap_err(),
        Error::Unsupported("options")
    );
}

#[test]
fn no_snapshot_association_preserves_original_typed_stop_and_storage_cap() {
    let f = fixture();
    let empty = SnapshotFiles::default();
    let input = || Input {
        schema: &f.schema,
        snapshot: None,
        entries: &[],
        reconciled: &empty,
        indexes: None,
    };
    #[derive(Debug, PartialEq)]
    struct Stop(u8);
    assert_eq!(
        associate(input(), Limits::default(), |_| Err(Stop(4))).unwrap_err(),
        Error::Interrupted(Stop(4))
    );
    let (result, allocations) = measured(|| {
        associate(
            input(),
            Limits {
                max_storage_bytes: working_storage_bytes() - 1,
                ..Limits::default()
            },
            |_| Ok::<_, Infallible>(()),
        )
    });
    assert_eq!(result.unwrap_err(), Error::Limit("storage"));
    assert_eq!(allocations, 0);
}
