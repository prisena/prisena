//! Real selected-Snapshot metadata recipes. File access here is trusted fixture
//! setup only; the leaf's production interfaces perform no filesystem access.
//! None of these checks decode data files, apply DV payloads or execute SQL.

use crate::{json, manifest, normalize, ocf};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn list(path: &Path) -> Vec<manifest::ManifestListEntry> {
    let bytes = fs::read(path).unwrap();
    let mut entries = Vec::new();
    let observed = ocf::visit_records(
        &bytes,
        || Ok(()),
        normalize::validate_list_schema,
        |schema, datum| {
            entries.push(normalize::normalize_list(schema, datum)?);
            Ok(())
        },
    )
    .unwrap_or_else(|error| panic!("{}: {error:?}", path.display()));
    assert_eq!(observed.decoded_records, entries.len());
    entries
}

fn data(path: &Path) -> Vec<manifest::ManifestEntry> {
    let bytes = fs::read(path).unwrap();
    let mut entries = Vec::new();
    let observed = ocf::visit_records(
        &bytes,
        || Ok(()),
        normalize::validate_entry_schema,
        |schema, datum| {
            entries.push(normalize::normalize_entry(schema, datum)?);
            Ok(())
        },
    )
    .unwrap_or_else(|error| panic!("{}: {error:?}", path.display()));
    assert_eq!(observed.decoded_records, entries.len());
    entries
}

fn index(path: &Path) -> Vec<normalize::IndexManifestEntry> {
    let bytes = fs::read(path).unwrap();
    let mut entries = Vec::new();
    let observed = ocf::visit_records(
        &bytes,
        || Ok(()),
        normalize::validate_index_schema,
        |schema, datum| {
            entries.push(normalize::normalize_index(schema, datum)?);
            Ok(())
        },
    )
    .unwrap_or_else(|error| panic!("{}: {error:?}", path.display()));
    assert_eq!(observed.decoded_records, entries.len());
    entries
}

#[test]
fn every_current_and_reference_ocf_member_has_complete_typed_normalization() {
    let mut observed = 0;
    for (base, tables) in [
        (
            root().join("test-data/paimon-standard-v1"),
            vec!["append", "pk_mor", "pk_dv"],
        ),
        (
            root().join("spikes/paimon-reintroduction/fixtures"),
            vec!["append_only", "pk_mor", "pk_dv", "schema_evo"],
        ),
    ] {
        for table in tables {
            for member in fs::read_dir(base.join(table).join("manifest")).unwrap() {
                let path = member.unwrap().path();
                let name = path.file_name().unwrap().to_str().unwrap();
                if name.starts_with("manifest-list-") {
                    let entries = list(&path);
                    manifest::validate_manifest_list(
                        &entries,
                        manifest::ManifestLimits::default(),
                        || Ok::<_, ()>(()),
                    )
                    .unwrap();
                } else if name.starts_with("index-manifest-") {
                    for entry in index(&path) {
                        assert_eq!(entry.version, 1);
                    }
                } else {
                    assert!(name.starts_with("manifest-"));
                    let entries = data(&path);
                    manifest::reconcile(&entries, manifest::ManifestLimits::default(), || {
                        Ok::<_, ()>(())
                    })
                    .unwrap();
                }
                observed += 1;
            }
        }
    }
    assert_eq!(observed, 94);
}

struct Recipe {
    entries: Vec<manifest::ManifestEntry>,
    files: manifest::SnapshotFiles,
    index: Vec<normalize::IndexManifestEntry>,
    selected_schema: i64,
}

fn recipe(table: &Path, snapshot_id: i64) -> Recipe {
    let bytes = fs::read(table.join(format!("snapshot/snapshot-{snapshot_id}"))).unwrap();
    let snapshot = json::parse_snapshot(&bytes, snapshot_id, || Ok::<_, ()>(())).unwrap();
    let bytes = fs::read(table.join(format!("schema/schema-{}", snapshot.schema_id))).unwrap();
    let schema = json::parse_schema(&bytes, snapshot.schema_id, || Ok::<_, ()>(())).unwrap();
    assert_eq!(schema.id, snapshot.schema_id);
    let mut manifests = Vec::new();
    for reference in [&snapshot.base_manifest_list, &snapshot.delta_manifest_list] {
        let path = table.join("manifest").join(&reference.name);
        if let Some(size) = reference.declared_size {
            assert_eq!(fs::metadata(&path).unwrap().len(), size as u64);
        }
        manifests.extend(list(&path));
    }
    manifest::validate_manifest_list(&manifests, manifest::ManifestLimits::default(), || {
        Ok::<_, ()>(())
    })
    .unwrap();
    let mut entries = Vec::new();
    for reference in &manifests {
        let path = table.join("manifest").join(&reference.file_name);
        assert_eq!(
            fs::metadata(&path).unwrap().len(),
            reference.file_size as u64
        );
        let records = data(&path);
        let adds = records
            .iter()
            .filter(|entry| entry.kind == manifest::FileKind::Add)
            .count();
        assert_eq!(adds as i64, reference.num_added_files);
        assert_eq!((records.len() - adds) as i64, reference.num_deleted_files);
        entries.extend(records);
    }
    let files = manifest::reconcile(&entries, manifest::ManifestLimits::default(), || {
        Ok::<_, ()>(())
    })
    .unwrap();
    let mut required_schema_ids = BTreeSet::new();
    for &active in &files.active_indices {
        let entry = &entries[active];
        required_schema_ids.insert(entry.file.schema_id);
        // This corpus is unpartitioned and uses the ordinary default data path.
        assert!(schema.partition_keys.is_empty());
        let path = table
            .join(format!("bucket-{}", entry.bucket))
            .join(&entry.file.file_name);
        assert_eq!(
            fs::metadata(path).unwrap().len(),
            entry.file.file_size as u64
        );
    }
    for schema_id in required_schema_ids {
        let bytes = fs::read(table.join(format!("schema/schema-{schema_id}"))).unwrap();
        json::parse_schema(&bytes, schema_id, || Ok::<_, ()>(())).unwrap();
    }
    let index = snapshot
        .index_manifest
        .as_ref()
        .map(|reference| index(&table.join("manifest").join(reference)))
        .unwrap_or_default();
    Recipe {
        entries,
        files,
        index,
        selected_schema: schema.id,
    }
}

#[test]
fn current_writer_selected_recipes_resolve_every_manifest_and_original_file_schema() {
    let base = root().join("test-data/paimon-standard-v1");
    let provenance: Value =
        serde_json::from_slice(&fs::read(base.join("PROVENANCE.json")).unwrap()).unwrap();
    let oracles = provenance["oracles"].as_array().unwrap();
    assert_eq!(oracles.len(), 10);
    for oracle in oracles {
        let table = oracle["table"].as_str().unwrap();
        let snapshot = oracle["snapshotId"].as_i64().unwrap();
        let recipe = recipe(&base.join(table), snapshot);
        assert_eq!(recipe.selected_schema, oracle["schemaId"].as_i64().unwrap());
        assert!(!recipe.files.active_indices.is_empty());
        println!(
            "current {table}/{snapshot}: {} active metadata identities, {} observed ADD + {} DELETE",
            recipe.files.active_indices.len(),
            recipe.files.observed_adds,
            recipe.files.observed_deletes
        );
        if table == "pk_dv" && oracle["batch"].as_i64().unwrap() >= 2 {
            let cardinality: i64 = recipe
                .index
                .iter()
                .filter(|entry| entry.kind == manifest::FileKind::Add)
                .filter_map(|entry| entry.deletion_vector_ranges.as_ref())
                .flatten()
                .flatten()
                .filter_map(|range| range.cardinality)
                .sum();
            assert_eq!(
                cardinality,
                oracle["observedDeletionCardinality"].as_i64().unwrap()
            );
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn selected_active_identities_match_independent_official_java_file_entry_merge() {
    let base = root().join("test-data/paimon-standard-v1");
    let oracle: Value =
        serde_json::from_slice(&fs::read(base.join("METADATA_ORACLE.json")).unwrap()).unwrap();
    assert_eq!(oracle["status"], "passed");
    assert_eq!(oracle["inputFilesUnchanged"], true);
    let cases = oracle["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 10);
    for case in cases {
        let table = case["table"].as_str().unwrap();
        let id = case["snapshotId"].as_i64().unwrap();
        let result = recipe(&base.join(table), id);
        let expected = case["officialMetadataActiveFiles"].as_array().unwrap();
        assert_eq!(result.files.active_indices.len(), expected.len());
        for &active in &result.files.active_indices {
            let entry = &result.entries[active];
            let identity = serde_json::json!({
                "partitionHex":hex(&entry.partition),"bucket":entry.bucket,
                "level":entry.file.level,"fileName":entry.file.file_name,
                "extraFiles":entry.file.extra_files,
                "embeddedIndexHex":entry.file.embedded_index.as_deref().map(hex),
                "externalPath":entry.file.external_path,
            });
            let file = expected
                .iter()
                .find(|file| file["identity"] == identity)
                .unwrap_or_else(|| {
                    panic!("{table}/{id}: missing independent Java identity {identity}")
                });
            assert_eq!(file["schemaId"], entry.file.schema_id);
            assert_eq!(file["fileSize"], entry.file.file_size);
            assert_eq!(file["physicalRowCount"], entry.file.row_count);
            assert_eq!(file["minSequenceNumber"], entry.file.min_sequence_number);
            assert_eq!(file["maxSequenceNumber"], entry.file.max_sequence_number);
            assert_eq!(
                file["deleteRowCount"],
                serde_json::json!(entry.file.delete_row_count)
            );
            assert_eq!(file["minKeyHex"], hex(&entry.file.min_key));
            assert_eq!(file["maxKeyHex"], hex(&entry.file.max_key));
        }
    }
}

#[test]
fn archived_pinned_snapshots_keep_schema_evolution_and_nonempty_dv_metadata_distinct() {
    let base = root().join("spikes/paimon-reintroduction/fixtures");
    let early = recipe(&base.join("append_only"), 1);
    let latest = recipe(&base.join("append_only"), 2);
    assert!(early.files.active_indices.len() < latest.files.active_indices.len());
    let schema = recipe(&base.join("schema_evo"), 2);
    assert_eq!(schema.selected_schema, 1);
    assert_eq!(
        schema
            .files
            .active_indices
            .iter()
            .map(|&i| schema.entries[i].file.schema_id)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([0, 1])
    );
    let masked = recipe(&base.join("pk_dv"), 5);
    let successor = recipe(&base.join("pk_dv"), 8);
    let ranges = |recipe: &Recipe| {
        recipe
            .index
            .iter()
            .filter(|entry| entry.kind == manifest::FileKind::Add)
            .filter_map(|entry| entry.deletion_vector_ranges.as_ref())
            .flatten()
            .flatten()
            .count()
    };
    assert_eq!(ranges(&masked), 1);
    assert_eq!(ranges(&successor), 0);
}
