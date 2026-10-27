//! Conversion-only units over real leaf replay; no native source/row authority.
use super::*;
use prisena_delta::{
    DeltaInput, DeltaListingLimits, DeltaLogEntry, DeltaLogEntryKind, DeltaOpenBudget,
};
use serde_json::{Value, json};
use std::sync::Arc;

struct MemoryLog(Arc<[u8]>);
impl DeltaInput for MemoryLog {
    type Error = std::convert::Infallible;
    fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
        Ok(vec![DeltaLogEntry {
            name: "00000000000000000000.json".into(),
            kind: DeltaLogEntryKind::File,
            bytes: self.0.len() as u64,
        }])
    }
    fn capture(&mut self, _: &str, max: usize) -> Result<Arc<[u8]>, Self::Error> {
        assert!(self.0.len() <= max);
        Ok(self.0.clone())
    }
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}
fn replay(
    v2: bool,
    partition: Option<&str>,
    tags: Option<Value>,
    config: Value,
) -> (DeltaInspection, Vec<u8>) {
    let protocol = if v2 {
        json!({"protocol":{"minReaderVersion":3,"minWriterVersion":7,"readerFeatures":["v2Checkpoint"],"writerFeatures":["v2Checkpoint","domainMetadata"]}})
    } else {
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}})
    };
    let schema=json!({"type":"struct","fields":[{"name":"region","type":"string","nullable":true,"metadata":{}}]}).to_string();
    let metadata = json!({"metaData":{"id":"original-id","name":"original name","description":"original description","createdTime":1234,"format":{"provider":"parquet","options":{}},"schemaString":schema,"partitionColumns":["region"],"configuration":config}});
    let mut add = json!({"add":{"path":"part%20one.parquet","size":12,"modificationTime":4321,"dataChange":false,"partitionValues":{"region":partition},"stats":"{\"numRecords\":0}"}});
    if let Some(tags) = tags {
        add["add"]["tags"] = tags;
    }
    let bytes = [
        protocol,
        metadata,
        add,
        json!({"commitInfo":{"original":{"ignoredTree":[[1,2],[3,4]]}}}),
    ]
    .into_iter()
    .map(|v| v.to_string() + "\n")
    .collect::<String>()
    .into_bytes();
    let i = prisena_delta::inspect(
        &mut MemoryLog(Arc::from(bytes.as_slice())),
        &DeltaOpenBudget::default(),
    )
    .unwrap();
    (i, bytes)
}
#[test]
fn official_borrowed_visitors_preserve_original_values_and_optional_feature_policy() {
    for v2 in [false, true] {
        for value in [None, Some(""), Some("null"), Some("east")] {
            let (i, bytes) = replay(
                v2,
                value,
                Some(json!({"real":"tag","nullable":null})),
                json!({"custom.property":"kept"}),
            );
            borrowed_profile(&i).unwrap();
            let inputs = original_inputs(&i, &bytes).unwrap();
            assert_eq!(inputs.protocol.min_reader_version(), if v2 { 3 } else { 1 });
            assert_eq!(inputs.protocol.min_writer_version(), if v2 { 7 } else { 2 });
            assert_eq!(inputs.protocol.reader_features().is_some(), v2);
            assert_eq!(inputs.protocol.writer_features().is_some(), v2);
            assert_eq!(inputs.metadata.id(), i.metadata.id);
            assert_eq!(inputs.metadata.name(), i.metadata.name.as_deref());
            assert_eq!(
                inputs.metadata.description(),
                i.metadata.description.as_deref()
            );
            assert_eq!(inputs.metadata.created_time(), i.metadata.created_time);
            assert_eq!(inputs.metadata.schema_string(), &i.metadata.schema.raw);
            assert_eq!(
                inputs.metadata.partition_columns(),
                &i.metadata.partition_columns
            );
            assert_eq!(
                inputs
                    .metadata
                    .configuration()
                    .get("custom.property")
                    .map(String::as_str),
                Some("kept")
            );
            // Action is an independent test oracle only; production constructor
            // source has no Action decoder or CommitInfo Value materialization.
            let old = serde_json::Deserializer::from_slice(&bytes)
                .into_iter::<deltalake_core::kernel::Action>()
                .map(Result::unwrap)
                .find_map(|v| {
                    if let deltalake_core::kernel::Action::Add(a) = v {
                        Some(a)
                    } else {
                        None
                    }
                })
                .unwrap();
            let actual = &inputs.adds[0];
            assert_eq!(actual.path, old.path);
            assert_eq!(actual.size, old.size);
            assert_eq!(actual.modification_time, old.modification_time);
            assert_eq!(actual.data_change, old.data_change);
            assert_eq!(actual.partition_values, old.partition_values);
            assert_eq!(actual.stats, old.stats);
            assert_eq!(actual.tags, old.tags);
            assert!(actual.deletion_vector.is_none());
        }
    }
}
#[test]
fn original_tag_presence_and_values_match_official_action_exactly() {
    for tags in [
        None,
        Some(Value::Null),
        Some(json!({})),
        Some(json!({"real":"value"})),
        Some(json!({"nullable":null})),
    ] {
        let (i, bytes) = replay(false, None, tags, json!({}));
        borrowed_profile(&i).unwrap();
        let original = serde_json::Deserializer::from_slice(&bytes)
            .into_iter::<deltalake_core::kernel::Action>()
            .map(Result::unwrap)
            .find_map(|v| {
                if let deltalake_core::kernel::Action::Add(a) = v {
                    Some(a)
                } else {
                    None
                }
            })
            .unwrap();
        let actual = original_inputs(&i, &bytes).unwrap();
        assert_eq!(
            actual.adds[0].tags, original.tags,
            "None/Some(empty)/Some(values) must be exact"
        );
    }
}
#[test]
fn closed_domains_and_unsupported_input_representations_refuse_before_conversion() {
    assert!(byte_domain(32768, 8192));
    assert!(!byte_domain(32769, 8192));
    assert!(!byte_domain(32768, 8193));
    let (mut i, _) = replay(false, None, Some(json!({})), json!({}));
    // The leaf already rejects null configuration in genuine source JSON.
    // Exercise this conversion guard with an explicit unit-only mutation.
    i.metadata.configuration.insert("custom.null".into(), None);
    assert!(borrowed_profile(&i).is_err());
    i.metadata.configuration.clear();
    i.active_files[0].size = u64::MAX;
    assert!(borrowed_profile(&i).is_err());
    i.active_files[0].size = 12;
    i.history[0].counts.remove = 1;
    assert!(borrowed_profile(&i).is_err());
}
#[test]
fn canonical_root_geometry_round_trips_raw_segments_without_filesystem_access() {
    for path in [
        "/",
        "/not-created-constructor-path/plain",
        "/not-created-constructor-path/a b#?%2F/列",
    ] {
        let raw = canonical_root_text(Path::new(path)).unwrap();
        let url = canonical_root_url(raw).unwrap();
        assert_eq!(url.get_url().to_file_path().unwrap(), Path::new(path));
        assert!(url.get_url().path().ends_with('/'));
        assert!(url.get_url().query().is_none() && url.get_url().fragment().is_none());
    }
    let url = canonical_root_url("/tmp/a b#?%2F/列").unwrap();
    assert_eq!(url.as_str(), "file:///tmp/a%20b%23%3F%252F/%E5%88%97/");
    for bad in [
        ".",
        "relative",
        "~/x",
        "/a/../b",
        "/a/./b",
        "/a//b",
        "/a/",
        "//host/x",
        "/a\0b",
        "/a\tb",
        "/a\u{7f}b",
    ] {
        assert!(canonical_root_text(Path::new(bad)).is_none(), "{bad:?}");
    }
}

// Rewrite real source JSON, then use the unchanged bounded leaf admission.
// These cases reach the constructor guard with genuine leaf-produced state.
fn original_log_with_schema_change(change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let (_, bytes) = replay(false, None, Some(json!({})), json!({}));
    let mut actions = serde_json::Deserializer::from_slice(&bytes)
        .into_iter::<Value>()
        .map(Result::unwrap)
        .collect::<Vec<_>>();
    let mut schema: Value =
        serde_json::from_str(actions[1]["metaData"]["schemaString"].as_str().unwrap()).unwrap();
    change(&mut schema);
    actions[1]["metaData"]["schemaString"] = Value::String(schema.to_string());
    actions
        .into_iter()
        .map(|v| v.to_string() + "\n")
        .collect::<String>()
        .into_bytes()
}

#[test]
fn genuine_leaf_missing_metadata_is_refused_before_official_conversion() {
    let (valid, _) = replay(false, None, Some(json!({})), json!({}));
    borrowed_profile(&valid).unwrap();
    let bytes = original_log_with_schema_change(|s| {
        s["fields"][0].as_object_mut().unwrap().remove("metadata");
    });
    let admitted = prisena_delta::inspect(
        &mut MemoryLog(Arc::from(bytes)),
        &DeltaOpenBudget::default(),
    )
    .unwrap();
    assert!(matches!(
        prisena_delta::classify_no_dv_source_candidate(&admitted, || Ok::<
            (),
            std::convert::Infallible,
        >(())),
        Ok(DeltaSourceCandidate::FlatScalarStringPartitionNoDvV1)
    ));
    assert_eq!(
        borrowed_profile(&admitted),
        Err("flat unique logical/physical field and original CM metadata profile")
    );
    // Missing nullable is already rejected by the leaf; it is not a newly
    // discovered gap in the held-source chain or constructor guard authority.
    let bytes = original_log_with_schema_change(|s| {
        s["fields"][0].as_object_mut().unwrap().remove("nullable");
    });
    assert!(
        prisena_delta::inspect(
            &mut MemoryLog(Arc::from(bytes)),
            &DeltaOpenBudget::default()
        )
        .is_err()
    );
}

#[test]
fn genuine_leaf_case_distinct_names_are_checked_for_constructor_case_collisions() {
    for (second_name, allowed) in [("other", true), ("Region", false), ("REGION", false)] {
        let bytes = original_log_with_schema_change(|s| {
            let mut second = s["fields"][0].clone();
            second["name"] = Value::String(second_name.into());
            s["fields"].as_array_mut().unwrap().push(second);
        });
        let admitted = prisena_delta::inspect(
            &mut MemoryLog(Arc::from(bytes)),
            &DeltaOpenBudget::default(),
        )
        .unwrap();
        assert!(matches!(
            prisena_delta::classify_no_dv_source_candidate(&admitted, || Ok::<
                (),
                std::convert::Infallible,
            >(())),
            Ok(DeltaSourceCandidate::FlatScalarStringPartitionNoDvV1)
        ));
        assert_eq!(
            borrowed_profile(&admitted).is_ok(),
            allowed,
            "{second_name}"
        );
    }
}

#[test]
fn genuine_empty_original_log_has_no_typed_add_or_tags_placeholder() {
    let (_, original) = replay(false, None, None, json!({}));
    let bytes = std::str::from_utf8(&original)
        .unwrap()
        .lines()
        .filter(|line| {
            serde_json::from_str::<Value>(line)
                .unwrap()
                .get("add")
                .is_none()
        })
        .map(|line| line.to_owned() + "\n")
        .collect::<String>()
        .into_bytes();
    let inspection = prisena_delta::inspect(
        &mut MemoryLog(Arc::from(bytes.as_slice())),
        &DeltaOpenBudget::default(),
    )
    .unwrap();
    assert!(inspection.active_files.is_empty());
    borrowed_profile(&inspection).unwrap();
    let typed = original_inputs(&inspection, &bytes).unwrap();
    assert!(typed.adds.is_empty());
    assert_eq!(
        typed.metadata.schema_string(),
        &inspection.metadata.schema.raw
    );
    assert_eq!(
        typed.metadata.partition_columns(),
        &inspection.metadata.partition_columns
    );
    assert_eq!(typed.protocol.min_reader_version(), 1);
    assert_eq!(typed.protocol.min_writer_version(), 2);
    // The shallow raw census cannot be replaced with a caller's empty Vec.
    assert!(original_inputs(&inspection, &original).is_err());
}

#[test]
fn zero_add_source_components_skip_every_row_builder_and_keep_metadata_terms() {
    use deltalake_core::delta_datafusion::native_layout::ReconciledInputLayout;
    // Arithmetic-only domain fixture, no source/admission/Rows authority.
    let empty = ReconciledInputLayout {
        fields: 6,
        field_name_bytes: 31,
        active_adds: 0,
        recipe_members: 1,
        schema_json_bytes: 1024,
        source_string_bytes: 1100,
        map_entries: 0,
        partition_entries: 0,
        tag_entries: 0,
        path_bytes: 0,
        stats_bytes: 0,
        partition_key_bytes: 0,
        partition_value_bytes: 0,
        tag_key_bytes: 0,
        tag_value_bytes: 0,
        partition_columns: 1,
        root_url_bytes: 104,
        recipe_path_bytes: 36,
    };
    let old = empty.constructor_components().unwrap();
    assert!(
        old.seed_controls > 0,
        "the historical public calculator remains unchanged"
    );
    let parts = empty.direct_constructor_components().unwrap();
    assert_eq!(
        (
            parts.canonical_scalars,
            parts.seed_payload,
            parts.seed_controls
        ),
        (0, 0, 0)
    );
    assert_eq!(parts.controls, old.controls);
    assert_eq!(parts.metadata_scalar, old.metadata_scalar);
    assert_eq!(parts.schema, old.schema);
    assert_eq!(parts.typed_inputs, old.typed_inputs);
    let extra = empty.direct_constructor_additions(32, 2048).unwrap();
    for row_term in [
        extra.encoded_path_scalar,
        extra.canonical_field_vectors,
        extra.canonical_validation_types,
        extra.constants_scalar_vector,
        extra.seed_field_references,
        extra.nested_array_references,
        extra.map_finish_field_arcs,
        extra.map_finish_name_strings,
        extra.map_finish_fields_slices,
        extra.map_finish_vectors,
        extra.row_value_references,
    ] {
        assert_eq!(row_term, 0);
    }
    assert!(extra.recipe_and_url > 0 && extra.provider_schema > 0 && extra.provider_arc > 0);
    assert!(extra.metadata_partition_vectors > 0 && extra.configuration_partition_sets > 0);
    assert!(empty.native_metadata_kernel_components().is_ok());
    assert!(empty.native_metadata_datafusion_components().is_ok());
    assert!(
        empty.preview_limit_source_components(0).is_err(),
        "no fake inner FSC for zero files"
    );
    let mut over = empty;
    over.active_adds = 17;
    assert!(over.direct_constructor_components().is_err());
    assert!(over.direct_constructor_additions(32, 2048).is_err());
}

#[test]
fn multi_add_tags_are_bound_to_original_decoded_paths_not_replay_order() {
    for count in [2, 3, 16] {
        let (_, old) = replay(false, None, None, json!({}));
        let mut actions = old
            .split(|b| *b == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice::<Value>(line).unwrap())
            .filter(|action| action.get("add").is_none())
            .collect::<Vec<_>>();
        // Deliberately reverse original log order relative to leaf path order.
        for ordinal in (0..count).rev() {
            let mut add = json!({"add":{
                "path":format!("part%20{ordinal:02}.parquet"),"size":12,
                "modificationTime":4321,"dataChange":true,
                "partitionValues":{"region":format!("r{ordinal}")}
            }});
            match ordinal % 5 {
                0 => {}
                1 => add["add"]["tags"] = Value::Null,
                2 => add["add"]["tags"] = json!({}),
                3 => add["add"]["tags"] = json!({"real":format!("v{ordinal}")}),
                _ => add["add"]["tags"] = json!({"nullable":null}),
            }
            actions.push(add);
        }
        let raw = actions
            .iter()
            .map(|action| action.to_string() + "\n")
            .collect::<String>()
            .into_bytes();
        let inspection = prisena_delta::inspect(
            &mut MemoryLog(Arc::from(raw.as_slice())),
            &DeltaOpenBudget::default(),
        )
        .unwrap();
        borrowed_profile(&inspection).unwrap();
        let actual = original_inputs(&inspection, &raw).unwrap();
        let official = serde_json::Deserializer::from_slice(&raw)
            .into_iter::<deltalake_core::kernel::Action>()
            .map(Result::unwrap)
            .filter_map(|action| {
                if let deltalake_core::kernel::Action::Add(add) = action {
                    Some(add)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(actual.adds.len(), count);
        for add in &actual.adds {
            let oracle = official.iter().find(|old| old.path == add.path).unwrap();
            assert_eq!(
                serde_json::to_value(add).unwrap(),
                serde_json::to_value(oracle).unwrap()
            );
        }
        let mut repeated = raw.clone();
        repeated.extend_from_slice((actions.last().unwrap().to_string() + "\n").as_bytes());
        assert!(original_inputs(&inspection, &repeated).is_err());
        let foreign = raw
            .iter()
            .copied()
            .chain(
                b"{\"add\":{\"path\":\"not-held.parquet\"}}\n"
                    .iter()
                    .copied(),
            )
            .collect::<Vec<_>>();
        assert!(original_inputs(&inspection, &foreign).is_err());
    }
    assert!(original_path_matches(
        "a%20b/%e5%88%97.parquet",
        "a b/列.parquet"
    ));
    assert!(!original_path_matches("a%20b", "a%20b"));
    assert!(!original_path_matches("a%", "a"));
}

#[test]
fn multi_add_constructor_families_separate_rows_from_one_arrow_builder_batch() {
    use deltalake_core::delta_datafusion::native_layout::ReconciledInputLayout;
    let one = ReconciledInputLayout {
        fields: 2,
        field_name_bytes: 11,
        active_adds: 1,
        recipe_members: 1,
        schema_json_bytes: 512,
        source_string_bytes: 640,
        map_entries: 1,
        partition_entries: 1,
        tag_entries: 0,
        path_bytes: 20,
        stats_bytes: 0,
        partition_key_bytes: 6,
        partition_value_bytes: 4,
        tag_key_bytes: 0,
        tag_value_bytes: 0,
        partition_columns: 1,
        root_url_bytes: 100,
        recipe_path_bytes: 36,
    };
    let single = one.direct_constructor_additions(32, 2048).unwrap();
    for count in [2, 3, 16] {
        let mut multi = one;
        multi.active_adds = count;
        multi.source_string_bytes = 640 + 128 * (count - 1);
        multi.map_entries = count;
        multi.partition_entries = count;
        multi.path_bytes = 20 * count;
        multi.partition_key_bytes = 6 * count;
        multi.partition_value_bytes = 4 * count;
        let parts = multi.direct_constructor_additions(32, 2048).unwrap();
        assert_eq!(
            parts.constants_scalar_vector,
            single.constants_scalar_vector * count
        );
        assert_eq!(
            parts.canonical_validation_types,
            single.canonical_validation_types * count
        );
        assert_eq!(
            parts.row_value_references,
            single.row_value_references * count
        );
        // One complete create_many/StructBuilder/MapBuilder finish, not A
        // independent batches; row payload capacities are priced separately.
        assert_eq!(parts.seed_field_references, single.seed_field_references);
        assert_eq!(
            parts.nested_array_references,
            single.nested_array_references
        );
        assert_eq!(parts.map_finish_vectors, single.map_finish_vectors);
        assert_eq!(parts.map_finish_field_arcs, single.map_finish_field_arcs);
        assert_eq!(
            parts.encoded_path_scalar,
            16 * count + 12 * multi.path_bytes
        );
        let old = multi.constructor_components().unwrap();
        let direct = multi.direct_constructor_components().unwrap();
        assert_eq!(direct.seed_payload, old.seed_payload);
        assert_eq!(direct.seed_controls, old.seed_controls);
        assert!(multi.native_metadata_kernel_components().is_ok());
        assert!(multi.native_metadata_datafusion_components().is_ok());
    }
}

#[path = "logical_json_tail_tests.rs"]
mod json_tail;

#[path = "logical_checkpoint_tests.rs"]
mod checkpoint_recipe_layouts;

#[test]
fn ordinary_open_eligibility_borrows_the_same_finite_source_and_rejects_unknown_configuration() {
    let (mut inspection, _) = replay(false, None, None, json!({}));
    assert!(
        crate::checked_rows::ordinary_source_profile(
            &inspection,
            std::path::Path::new("/selected/original-table")
        )
        .is_ok()
    );
    inspection
        .metadata
        .configuration
        .insert("unadmitted.property".into(), Some("retained".into()));
    assert!(
        crate::checked_rows::ordinary_source_profile(
            &inspection,
            std::path::Path::new("/selected/original-table")
        )
        .is_err()
    );
    assert!(
        crate::checked_rows::ordinary_source_profile(
            &inspection,
            std::path::Path::new("relative/table")
        )
        .is_err()
    );
}
