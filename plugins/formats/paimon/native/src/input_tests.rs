use super::*;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::MetadataExt;

// This private in-memory protocol harness is not native source acceptance.
// Runtime/Host tests exercise the production NativeAccess with actual Jobs.
#[derive(Clone)]
struct Memory {
    directories: BTreeMap<String, LocalSourceDirectoryListing>,
    files: BTreeMap<String, (Arc<[u8]>, LocalSourceWitness)>,
    reads: Vec<String>,
    checks: usize,
    stop: Option<usize>,
}
fn witness(metadata: &fs::Metadata) -> LocalSourceWitness {
    LocalSourceWitness {
        device: metadata.dev(),
        inode: metadata.ino(),
        length: metadata.len(),
        modified_seconds: metadata.mtime(),
        modified_nanoseconds: metadata.mtime_nsec(),
        changed_seconds: metadata.ctime(),
        changed_nanoseconds: metadata.ctime_nsec(),
    }
}
impl Memory {
    fn fixture(name: &str) -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../test-data/paimon-standard-v1")
            .join(name);
        let mut directories = BTreeMap::new();
        let mut files = BTreeMap::new();
        for relative in ["", "schema", "snapshot"] {
            let path = root.join(relative);
            let mut entries = Vec::new();
            for entry in fs::read_dir(&path).unwrap() {
                let entry = entry.unwrap();
                let metadata = entry.metadata().unwrap();
                entries.push(LocalSourceDirectoryEntry {
                    name: entry.file_name().into_string().unwrap(),
                    kind: if metadata.is_dir() {
                        LocalSourceEntryKind::Directory
                    } else {
                        LocalSourceEntryKind::File
                    },
                    witness: witness(&metadata),
                });
            }
            entries.sort_by(|left, right| left.name.cmp(&right.name));
            directories.insert(
                relative.into(),
                LocalSourceDirectoryListing {
                    witness: witness(&fs::metadata(&path).unwrap()),
                    raw_entries: entries.len() + 2,
                    retained_bytes: 0,
                    entries,
                },
            );
        }
        // No data file or DV/index payload is loaded, even by this harness.
        for directory in ["schema", "snapshot", "manifest"] {
            for entry in fs::read_dir(root.join(directory)).unwrap() {
                let path = entry.unwrap().path();
                let relative = format!(
                    "{directory}/{}",
                    path.file_name().unwrap().to_str().unwrap()
                );
                files.insert(
                    relative,
                    (
                        Arc::from(fs::read(&path).unwrap()),
                        witness(&fs::metadata(path).unwrap()),
                    ),
                );
            }
        }
        Self {
            directories,
            files,
            reads: Vec::new(),
            checks: 0,
            stop: None,
        }
    }
    fn replace(&mut self, path: &str, bytes: Vec<u8>) {
        let old = self
            .files
            .get(path)
            .map(|value| value.1)
            .unwrap_or_else(|| self.files.values().next().unwrap().1);
        let observed = LocalSourceWitness {
            length: bytes.len() as u64,
            modified_seconds: old.modified_seconds + 1,
            ..old
        };
        self.files.insert(path.into(), (Arc::from(bytes), observed));
        let (parent, name) = path.rsplit_once('/').unwrap();
        if let Some(directory) = self.directories.get_mut(parent) {
            if let Some(entry) = directory
                .entries
                .iter_mut()
                .find(|entry| entry.name == name)
            {
                entry.witness = observed;
            } else {
                directory.entries.push(LocalSourceDirectoryEntry {
                    name: name.into(),
                    kind: LocalSourceEntryKind::File,
                    witness: observed,
                });
                directory.raw_entries += 1;
            }
            directory.witness.modified_seconds += 1;
        }
    }
    fn remove_hint(&mut self) {
        self.files.remove("snapshot/LATEST");
        let directory = self.directories.get_mut("snapshot").unwrap();
        directory.entries.retain(|entry| entry.name != "LATEST");
        directory.raw_entries -= 1;
        directory.witness.modified_seconds += 1;
    }
    fn empty() -> Self {
        let mut value = Self::fixture("append");
        value.files.retain(|name, _| name.starts_with("schema/"));
        value.directories.remove("snapshot");
        let root = value.directories.get_mut("").unwrap();
        root.entries.retain(|entry| entry.name == "schema");
        root.raw_entries = root.entries.len() + 2;
        value
    }
}
impl Access for Memory {
    fn check(&mut self) -> Result<(), AdapterFailure> {
        self.checks += 1;
        if self.stop.is_some_and(|stop| self.checks >= stop) {
            Err(AdapterFailure::new("originalCancel", "original-job-cause"))
        } else {
            Ok(())
        }
    }
    fn list(
        &mut self,
        directory: Option<&str>,
    ) -> Result<LocalSourceDirectoryListing, AdapterFailure> {
        self.check()?;
        self.directories
            .get(directory.unwrap_or(""))
            .cloned()
            .ok_or_else(|| AdapterFailure::new("sourceTreeNotFound", "memory"))
    }
    fn read(
        &mut self,
        relative: &str,
        kind: MemberKind,
        limit: usize,
        expected: Option<LocalSourceWitness>,
        declared: Option<i64>,
    ) -> Result<Member, AdapterFailure> {
        self.check()?;
        let (bytes, witness) = self
            .files
            .get(relative)
            .ok_or_else(|| AdapterFailure::new("sourceTreeNotFound", "memory"))?;
        if bytes.len() > limit {
            return Err(budget("source-bytes"));
        }
        if expected.is_some_and(|value| value != *witness)
            || declared.is_some_and(|value| value < 0 || value as usize != bytes.len())
        {
            return Err(AdapterFailure::new("sourceChanged", "memory"));
        }
        self.reads.push(relative.into());
        Ok(Member {
            relative: relative.into(),
            witness: *witness,
            kind,
            bytes: Arc::clone(bytes),
        })
    }
}

#[test]
fn current_profiles_capture_real_complete_metadata_and_no_physical_payload() {
    for (name, active, snapshot) in [("append", 2, 2), ("pk_mor", 4, 4), ("pk_dv", 3, 8)] {
        let mut source = Memory::fixture(name);
        let inspection = inspect(&mut source, Path::new("bound-root")).unwrap();
        assert_eq!(inspection.snapshot.as_ref().unwrap().id, snapshot);
        assert_eq!(inspection.schema().id, 0);
        assert_eq!(inspection.files.active_indices.len(), active);
        assert!(inspection.members.len() <= MAX_MEMBERS);
        assert!(inspection.decoded_bytes > 0 && inspection.decoded_bytes < MAX_DECODED_BYTES);
        assert!(inspection.retained_bytes().unwrap() < SEMANTIC_RETAINED_QUOTE as u64);
        assert!(source.reads.iter().all(|path| path.starts_with("schema/")
            || path.starts_with("snapshot/")
            || path.starts_with("manifest/")));
        assert_eq!(inspection.indexes.len(), usize::from(name == "pk_dv"));
        for capture in &inspection.manifests {
            let entries = &inspection.entries[capture.entries.clone()];
            let declared = &inspection.lists[capture.list].entries[capture.list_entry];
            assert_eq!(
                entries
                    .iter()
                    .filter(|entry| entry.kind == manifest::FileKind::Add)
                    .count() as i64,
                declared.num_added_files
            );
            assert_eq!(
                entries
                    .iter()
                    .filter(|entry| entry.kind == manifest::FileKind::Delete)
                    .count() as i64,
                declared.num_deleted_files
            );
        }
    }
}

#[test]
fn stale_changed_absent_hints_and_new_unselected_schema_do_not_move_a_snapshot_revision() {
    let mut source = Memory::fixture("pk_dv");
    let expected = inspect(&mut source, Path::new("bound-root"))
        .unwrap()
        .source_revision;
    source.replace("snapshot/LATEST", b"999999".to_vec());
    let selected = inspect(&mut source, Path::new("bound-root")).unwrap();
    assert_eq!(selected.snapshot.unwrap().id, 8);
    assert_eq!(selected.latest_hint, Some(999999));
    assert_eq!(selected.source_revision, expected);
    source.remove_hint();
    let selected = inspect(&mut source, Path::new("bound-root")).unwrap();
    assert_eq!(selected.latest_hint, None);
    assert_eq!(selected.source_revision, expected);
    let mut schema: Value = serde_json::from_slice(&source.files["schema/schema-0"].0).unwrap();
    schema["id"] = serde_json::json!(99);
    source.replace("schema/schema-99", serde_json::to_vec(&schema).unwrap());
    source.reads.clear();
    let selected = inspect(&mut source, Path::new("bound-root")).unwrap();
    assert_eq!(selected.schema().id, 0);
    assert_eq!(selected.source_revision, expected);
    assert!(!source.reads.iter().any(|path| path == "schema/schema-99"));
}

#[test]
fn no_snapshot_has_its_own_exact_schema_recipe_and_never_invents_snapshot_zero() {
    let mut source = Memory::empty();
    let inspection = inspect(&mut source, Path::new("empty-root")).unwrap();
    assert!(inspection.snapshot.is_none());
    assert!(inspection.snapshot_member.is_none());
    assert!(inspection.lists.is_empty());
    assert!(inspection.manifests.is_empty());
    assert!(inspection.entries.is_empty());
    assert!(inspection.indexes.is_empty());
    assert!(inspection.files.active_indices.is_empty());
    assert_eq!(inspection.schemas.len(), 1);
    assert_eq!(inspection.schema().id, 0);
    assert_eq!(source.reads, ["schema/schema-0"]);
}

#[test]
fn maximum_legal_ids_and_the_selected_exact_schema_are_authoritative() {
    assert_eq!(
        legal_id("snapshot-9223372036854775807", "snapshot-", 1),
        Some(i64::MAX)
    );
    for name in [
        "snapshot-0",
        "snapshot-01",
        "snapshot--1",
        "snapshot-9223372036854775808",
        "snapshot-1.tmp",
    ] {
        assert_eq!(legal_id(name, "snapshot-", 1), None);
    }
    let mut source = Memory::fixture("append");
    source.replace("snapshot/snapshot-3", b"{broken".to_vec());
    source.reads.clear();
    assert!(inspect(&mut source, Path::new("root")).is_err());
    assert!(
        source
            .reads
            .iter()
            .any(|path| path == "snapshot/snapshot-3")
    );
    assert!(
        !source
            .reads
            .iter()
            .any(|path| path == "snapshot/snapshot-2")
    );
    let mut source = Memory::fixture("append");
    source.files.remove("schema/schema-0");
    source
        .directories
        .get_mut("schema")
        .unwrap()
        .entries
        .clear();
    assert!(inspect(&mut source, Path::new("root")).is_err());
}

#[test]
fn raw_listing_limits_are_aggregate_and_not_double_debited() {
    let mut exact = Memory::empty();
    exact.directories.get_mut("").unwrap().raw_entries = 1024;
    exact.directories.get_mut("schema").unwrap().raw_entries = 1024;
    assert!(inspect(&mut exact, Path::new("root")).is_ok());
    let mut too_many = Memory::fixture("append");
    too_many.directories.get_mut("").unwrap().raw_entries = 1024;
    too_many.directories.get_mut("schema").unwrap().raw_entries = 1024;
    assert_eq!(
        inspect(&mut too_many, Path::new("root")).unwrap_err().code,
        "paimonBudgetExceeded"
    );
    assert!(too_many.reads.is_empty());
    let mut too_many = Memory::empty();
    too_many.directories.get_mut("").unwrap().raw_entries = 1025;
    assert_eq!(
        inspect(&mut too_many, Path::new("root")).unwrap_err().code,
        "paimonBudgetExceeded"
    );
}

#[test]
fn schema_member_json_and_semantic_counts_refuse_before_corresponding_arena_growth() {
    let mut source = Memory::empty();
    let mut counts = Counts::new();
    for id in 0..=MAX_SCHEMAS {
        let mut value: Value = serde_json::from_slice(&source.files["schema/schema-0"].0).unwrap();
        value["id"] = serde_json::json!(id);
        source.replace(
            &format!("schema/schema-{id}"),
            serde_json::to_vec(&value).unwrap(),
        );
    }
    // Rebuild after replacing schema-0 so the frozen member and listing use
    // the same witness. This test isolates the schema-count cap, not a source
    // mutation (which is independently and correctly refused by member()).
    let mut inspection = inspect(&mut source, Path::new("root")).unwrap();
    inspection.schemas.clear();
    inspection.members.clear();
    source.reads.clear();
    let listing = source.directories["schema"].clone();
    for id in 0..MAX_SCHEMAS {
        schema(
            &mut source,
            &mut inspection,
            &mut counts,
            &listing,
            id as i64,
        )
        .unwrap();
    }
    let before = source.reads.len();
    assert!(
        schema(
            &mut source,
            &mut inspection,
            &mut counts,
            &listing,
            MAX_SCHEMAS as i64
        )
        .is_err()
    );
    assert_eq!(source.reads.len(), before);
    let mut counts = Counts::new();
    counts.semantic = SEMANTIC_RETAINED_QUOTE;
    assert!(counts.record(&avro::Datum::Int(1), 4).is_err());
    assert_eq!(counts.records, 0);
    let mut counts = Counts::new();
    counts.records = MAX_ENTRIES;
    assert!(counts.record(&avro::Datum::Int(1), 4).is_err());
    let mut source = Memory::empty();
    source.replace(
        "schema/schema-0",
        vec![b' '; json::MAX_JSON_DOCUMENT_BYTES + 1],
    );
    assert!(inspect(&mut source, Path::new("root")).is_err());
    assert!(source.reads.is_empty());
}

#[test]
fn typed_job_interruption_is_not_replaced_by_a_parser_or_codec_message() {
    let mut source = Memory::fixture("append");
    source.stop = Some(18);
    let error = inspect(&mut source, Path::new("root")).unwrap_err();
    assert_eq!(error.code, "originalCancel");
    assert_eq!(error.subject, "original-job-cause");
    let original = AdapterFailure::new("originalDeadline", "exact-marker");
    let returned = metadata_error(ocf::MetadataError::Records(avro::AvroError::Interrupted(
        original.clone(),
    )));
    assert_eq!(
        (returned.code, returned.subject),
        (original.code, original.subject)
    );
    assert_eq!(
        normalized(normalize::NormalizeError::Allocation).code,
        "paimonBudgetExceeded"
    );
    assert_eq!(
        zstd_error(prisena_paimon::zstd::Error::DecodedOutputLimit).code,
        "paimonBudgetExceeded"
    );
}

#[test]
fn revision_is_content_role_path_and_witness_bound_without_a_clock_or_acquisition_id() {
    let mut source = Memory::fixture("append");
    let a = inspect(&mut source, Path::new("root-a")).unwrap();
    let b = inspect(&mut source, Path::new("root-b")).unwrap();
    assert_ne!(a.source_revision, b.source_revision);
    let c = inspect(&mut source, Path::new("root-a")).unwrap();
    assert_eq!(a.source_revision, c.source_revision);
    let root = source.directories[""].witness;
    let schema = source.directories["schema"].witness;
    let snapshots = Some(source.directories["snapshot"].witness);
    let mut mutated = c;
    let member = mutated
        .members
        .iter_mut()
        .find(|member| member.kind == MemberKind::Manifest)
        .unwrap();
    member.witness.changed_nanoseconds += 1;
    assert_ne!(
        a.source_revision,
        revision(
            &mutated,
            Path::new("root-a"),
            root,
            schema,
            snapshots,
            || Ok(())
        )
        .unwrap()
    );
}

#[test]
fn layout_guard_and_independent_capacity_audit_cover_more_than_logical_lengths() {
    for (name, actual, maximum) in [
        ("Datum", size_of::<avro::Datum<'static>>(), 32),
        ("Node", size_of::<avro::Node>(), 64),
        ("Field", size_of::<avro::Field>(), 128),
        ("SchemaField", size_of::<json::SchemaField>(), 128),
        ("Schema", size_of::<json::Schema>(), 512),
        ("ManifestEntry", size_of::<manifest::ManifestEntry>(), 1024),
        (
            "ManifestListEntry",
            size_of::<manifest::ManifestListEntry>(),
            512,
        ),
        (
            "IndexManifestEntry",
            size_of::<normalize::IndexManifestEntry>(),
            512,
        ),
        (
            "MetadataObservation",
            size_of::<ocf::MetadataObservation>(),
            2048,
        ),
        ("Number", size_of::<serde_json::Number>(), 32),
        ("Value", size_of::<Value>(), JSON_VALUE_LAYOUT_MAX),
        ("NeutralSchemaNode", ocf::FRAMING_SCHEMA_NODE_BYTES, 256),
    ] {
        eprintln!("metadata cohort {name}: actual={actual}, quote={maximum}");
        assert!(
            actual <= maximum,
            "{name}: actual={actual} exceeds quote={maximum}"
        );
    }
    let native = working_layout().unwrap();
    eprintln!("native input allowance: {native} bytes");
    assert!(native <= 2 * MIB);
    let neutral = neutral_schema_scratch();
    eprintln!("neutral schema constructor allowance: {neutral} bytes");
    assert!(neutral <= 28 * MIB);
    assert!(neutral < SEMANTIC_SCRATCH);
    let mut source = Memory::empty();
    let mut inspection = inspect(&mut source, Path::new("root")).unwrap();
    let before = inspection.retained_bytes().unwrap();
    let capacity = inspection.schemas[0].schema.fields[0].name.capacity();
    inspection.schemas[0].schema.fields[0]
        .name
        .reserve_exact(8192);
    let growth = inspection.schemas[0].schema.fields[0].name.capacity() - capacity;
    assert!(growth > 0);
    assert_eq!(inspection.retained_bytes().unwrap(), before + growth as u64);
    let bytes = vec![0_u8; 32];
    let quote = datum_quote(&avro::Datum::Bytes(&bytes), 0).unwrap();
    assert!(quote >= bytes.len() * 2);
    assert!(quote + 4 * size_of::<manifest::ManifestEntry>() < SEMANTIC_RETAINED_QUOTE);
}

#[test]
fn repeated_empty_manifest_across_distinct_lists_is_not_hidden_by_empty_entries() {
    let empty = manifest::ManifestListEntry {
        version: 2,
        file_name: "manifest-empty".into(),
        file_size: 100,
        num_added_files: 0,
        num_deleted_files: 0,
        ..Default::default()
    };
    let lists = vec![
        ListCapture {
            role: ListRole::Base,
            member: 1,
            entries: vec![empty.clone()],
        },
        ListCapture {
            role: ListRole::Delta,
            member: 2,
            entries: vec![empty],
        },
    ];
    let error = validate_list_roles(&lists, || Ok(())).unwrap_err();
    assert_eq!(error.code, "paimonUnsupported");
    assert_eq!(error.subject, "manifest-role-alias");
    let aliases = vec![
        ListCapture {
            role: ListRole::Base,
            member: 1,
            entries: vec![],
        },
        ListCapture {
            role: ListRole::Changelog,
            member: 1,
            entries: vec![],
        },
    ];
    assert_eq!(
        validate_list_roles(&aliases, || Ok(()))
            .unwrap_err()
            .subject,
        "manifest-list-role-alias"
    );
}

#[test]
fn number_allowance_is_tied_to_the_original_32_byte_lexeme_gate_in_both_serde_modes() {
    let source = Memory::empty();
    let schema = std::str::from_utf8(&source.files["schema/schema-0"].0).unwrap();
    for (lexeme, accepted) in [
        ("1.000000000000000000000000000001", true),
        ("1.0000000000000000000000000000001", false),
    ] {
        assert_eq!(
            lexeme.len(),
            if accepted {
                JSON_NUMBER_BYTES
            } else {
                JSON_NUMBER_BYTES + 1
            }
        );
        let bytes = format!(
            "{{\"extraNumericEvidence\":{lexeme},{}",
            schema.trim_start().strip_prefix('{').unwrap()
        );
        let parsed = json::parse_schema(bytes.as_bytes(), 0, || Ok::<_, AdapterFailure>(()));
        assert_eq!(parsed.is_ok(), accepted);
    }
    let number: serde_json::Number =
        serde_json::from_str("1.000000000000000000000000000001").unwrap();
    assert!(number_extent(&number).is_ok());
    let mut audit = Audit(0);
    audit.value(&Value::Number(number)).unwrap();
    assert_eq!(audit.0, 128);
}

#[test]
fn index_extents_are_only_checked_against_declared_payload_sizes() {
    let mut entry = normalize::IndexManifestEntry {
        version: 1,
        kind: manifest::FileKind::Add,
        partition: vec![],
        bucket: 0,
        index_type: "DELETION_VECTORS".into(),
        file_name: "index-1".into(),
        file_size: 31,
        row_count: 1,
        deletion_vector_ranges: Some(vec![Some(normalize::DeletionVectorRange {
            data_file_name: "data-1.parquet".into(),
            offset: 1,
            length: 22,
            cardinality: Some(1),
        })]),
        external_path: None,
        global_index: None,
    };
    assert!(validate_index(&entry).is_ok());
    entry.file_size = 22;
    assert!(validate_index(&entry).is_err());
}

#[test]
fn declared_manifest_kind_counts_do_not_substitute_for_observed_records() {
    let mut declared = manifest::ManifestListEntry {
        version: 2,
        num_added_files: 0,
        num_deleted_files: 0,
        ..Default::default()
    };
    assert!(check_manifest_counts(&declared, &[]).is_ok());
    declared.num_added_files = 1;
    assert_eq!(
        check_manifest_counts(&declared, &[]).unwrap_err().subject,
        "manifest-record-counts"
    );
    let entry = manifest::ManifestEntry {
        version: 2,
        kind: manifest::FileKind::Add,
        partition: vec![],
        bucket: 0,
        total_buckets: 1,
        file: manifest::DataFileMeta::default(),
    };
    assert!(check_manifest_counts(&declared, &[entry]).is_ok());
    declared.num_added_files = 0;
    declared.num_deleted_files = 1;
    assert_eq!(
        check_manifest_counts(&declared, &[]).unwrap_err().subject,
        "manifest-record-counts"
    );
}
