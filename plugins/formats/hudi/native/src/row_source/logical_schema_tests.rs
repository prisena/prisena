//! Pure compatibility and checked-helper units, not a native source/Query acceptance.
use super::*;
use arrow_schema::{Field, Schema};
use datafusion::execution::TaskContext;
use prisena_hudi::{PropertiesLimits, inspect_properties};
use prisena_parquet_admission::physical::{PhysicalLimits, PhysicalOptions, prepare_with_options};
use prisena_plugin_sdk::query_funding::{PlanningLease, QueryPlanningOwner};
use std::sync::Arc;
include!(
    "../../../../../../crates/prisena-parquet-admission/src/physical/hudi_v6_fixture_sources.rs"
);

type Case = (
    &'static str,
    &'static [u8],
    &'static [u8],
    &'static [&'static str],
);
const CASES: &[Case] = &[
    (
        "v6_complexkeygen_hivestyle",
        include_bytes!(
            "../../../../../../crates/prisena-hudi/checks/commit/testdata/v6_complexkeygen_hivestyle/.hoodie/20240418173235694.commit"
        ),
        include_bytes!(
            "../../../../../../crates/prisena-hudi/checks/cow_selection/testdata/v6_complexkeygen_hivestyle/.hoodie/hoodie.properties"
        ),
        &[
            "v6_complexkeygen_hivestyle-1-0.parquet",
            "v6_complexkeygen_hivestyle-2-0.parquet",
            "v6_complexkeygen_hivestyle-3-0.parquet",
        ],
    ),
    (
        "v6_nonpartitioned",
        include_bytes!(
            "../../../../../../crates/prisena-hudi/checks/commit/testdata/v6_nonpartitioned/.hoodie/20240418173551906.commit"
        ),
        include_bytes!(
            "../../../../../../crates/prisena-hudi/checks/cow_selection/testdata/v6_nonpartitioned/.hoodie/hoodie.properties"
        ),
        &["v6_nonpartitioned-1-0.parquet"],
    ),
    (
        "v6_simplekeygen_hivestyle_no_metafields",
        include_bytes!(
            "../../../../../../crates/prisena-hudi/checks/commit/testdata/v6_simplekeygen_hivestyle_no_metafields/.hoodie/20240426205419518.commit"
        ),
        include_bytes!(
            "../../../../../../crates/prisena-hudi/checks/cow_selection/testdata/v6_simplekeygen_hivestyle_no_metafields/.hoodie/hoodie.properties"
        ),
        &[
            "v6_simplekeygen_hivestyle_no_metafields-0-0.parquet",
            "v6_simplekeygen_hivestyle_no_metafields-1-0.parquet",
            "v6_simplekeygen_hivestyle_no_metafields-2-0.parquet",
        ],
    ),
    (
        "v6_simplekeygen_nonhivestyle",
        include_bytes!(
            "../../../../../../crates/prisena-hudi/checks/commit/testdata/v6_simplekeygen_nonhivestyle/.hoodie/20240418172804498.commit"
        ),
        include_bytes!(
            "../../../../../../crates/prisena-hudi/checks/cow_selection/testdata/v6_simplekeygen_nonhivestyle/.hoodie/hoodie.properties"
        ),
        &[
            "v6_simplekeygen_nonhivestyle-0-0.parquet",
            "v6_simplekeygen_nonhivestyle-1-0.parquet",
            "v6_simplekeygen_nonhivestyle-3-0.parquet",
        ],
    ),
    (
        "v6_simplekeygen_nonhivestyle_overwritetable",
        include_bytes!(
            "../../../../../../crates/prisena-hudi/checks/commit/testdata/v6_simplekeygen_nonhivestyle_overwritetable/.hoodie/20240707001303088.replacecommit"
        ),
        include_bytes!(
            "../../../../../../crates/prisena-hudi/checks/cow_selection/testdata/v6_simplekeygen_nonhivestyle_overwritetable/.hoodie/hoodie.properties"
        ),
        &["v6_simplekeygen_nonhivestyle_overwritetable-3-0.parquet"],
    ),
    (
        "v6_timebasedkeygen_nonhivestyle",
        include_bytes!(
            "../../../../../../crates/prisena-hudi/checks/commit/testdata/v6_timebasedkeygen_nonhivestyle/.hoodie/20240418181357522.commit"
        ),
        include_bytes!(
            "../../../../../../crates/prisena-hudi/checks/cow_selection/testdata/v6_timebasedkeygen_nonhivestyle/.hoodie/hoodie.properties"
        ),
        &[
            "v6_timebasedkeygen_nonhivestyle-0-0.parquet",
            "v6_timebasedkeygen_nonhivestyle-1-0.parquet",
            "v6_timebasedkeygen_nonhivestyle-2-0.parquet",
            "v6_timebasedkeygen_nonhivestyle-4-0.parquet",
        ],
    ),
];
struct Control {
    planning: QueryPlanningOwner,
    checks: usize,
    cancel_at: Option<usize>,
}
impl PhysicalControl for Control {
    type Error = ReadError;
    type Permit = PlanningLease;
    fn checkpoint(&mut self) -> Result<(), ReadError> {
        let at = self.checks;
        self.checks += 1;
        if self.cancel_at == Some(at) {
            Err(ReadError::Canceled)
        } else {
            Ok(())
        }
    }
    fn reserve(&mut self, bytes: u64) -> Result<PlanningLease, ReadError> {
        self.planning
            .reserve(usize::try_from(bytes).map_err(|_| ReadError::Scratch)?)
            .map_err(ReadError::Funding)
    }
}
fn control() -> Control {
    let task = TaskContext::default();
    let bytes = 2 * PhysicalLimits::hudi_v6_cow().max_working_bytes as usize
        + cow_schema::MAX_STORAGE_BYTES
        + 64 * 1024;
    Control {
        planning: QueryPlanningOwner::admit(&task, bytes).unwrap(),
        checks: 0,
        cancel_at: None,
    }
}
fn parsed(source: &str) -> OwnedSchema {
    // Trusted test encoder only. Production consumes the actual captured token.
    let outer = serde_json::to_vec(source).unwrap();
    let indexed = json::index(&outer, &outer_limits(), || Ok::<_, ReadError>(())).unwrap();
    cow_schema::inspect(
        indexed.text(0).unwrap(),
        &cow_schema::Limits::default(),
        || Ok::<_, ReadError>(()),
    )
    .unwrap()
}
fn flat(source: &str) -> OwnedSchema {
    parsed(source)
}
fn schema(fields: Vec<Field>) -> SchemaRef {
    Arc::new(Schema::new(fields))
}
fn assert_mismatch(error: Error) {
    assert!(
        matches!(
            error,
            Error::Refused {
                code: "hudiSchemaMismatch",
                ..
            }
        ),
        "{error:?}"
    );
}

#[test]
fn six_latest_declarations_match_all15_original_selected_physical_schemas() {
    let mut current = control();
    let mut selected = 0;
    for &(table, commit, properties, copies) in CASES {
        // These immutable repository fixtures are trusted independent oracles;
        // malformed/user schema input never goes to this test-only DOM.
        let original: serde_json::Value = serde_json::from_slice(commit).unwrap();
        let declared = parsed(original["extraMetadata"]["schema"].as_str().unwrap());
        let properties = inspect_properties(properties, &PropertiesLimits::default(), || {
            Ok::<_, ReadError>(())
        })
        .unwrap();
        let populated = populated_meta(properties.get("hoodie.populate.meta.fields")).unwrap();
        for &name in copies {
            let (_, bytes) = OFFICIAL_V6_MEMBERS
                .iter()
                .find(|(copy, _)| *copy == name)
                .unwrap();
            let physical = prepare_with_options(
                bytes,
                PhysicalLimits::hudi_v6_cow(),
                PhysicalOptions::hudi_v6_cow(),
                &mut current,
            )
            .unwrap();
            let owner = physical.owned_arrow_schema(&mut current).unwrap();
            compare(&declared, owner.schema(), populated, &mut current)
                .unwrap_or_else(|e| panic!("{table}/{name}: {e:?}"));
            selected += 1;
        }
    }
    assert_eq!(CASES.len(), 6);
    assert_eq!(selected, 15);
}

#[test]
fn latest_added_reordered_or_changed_fields_refuse_even_when_all_physical_schemas_equal() {
    let physical = schema(vec![Field::new("id", DataType::Int32, true)]);
    let same_physical = physical.clone();
    assert_eq!(physical, same_physical);
    let mut current = control();
    for source in [
        r#"{"type":"record","name":"r","fields":[{"name":"id","type":["null","int"]},{"name":"added","type":["null","string"],"default":null}]}"#,
        r#"{"type":"record","name":"r","fields":[{"name":"changed","type":["null","int"]}]}"#,
        r#"{"type":"record","name":"r","fields":[{"name":"id","type":["null","long"]}]}"#,
    ] {
        assert_mismatch(compare(&flat(source), &physical, false, &mut current).unwrap_err());
    }
    let ordered = flat(
        r#"{"type":"record","name":"r","fields":[{"name":"a","type":"int"},{"name":"b","type":"int"}]}"#,
    );
    let reversed = schema(vec![
        Field::new("b", DataType::Int32, false),
        Field::new("a", DataType::Int32, false),
    ]);
    assert_mismatch(compare(&ordered, &reversed, false, &mut current).unwrap_err());
}

#[test]
fn nullable_declaration_contains_required_physical_but_required_never_admits_nullable() {
    let nullable =
        flat(r#"{"type":"record","name":"r","fields":[{"name":"id","type":["null","int"]}]}"#);
    let required = flat(r#"{"type":"record","name":"r","fields":[{"name":"id","type":"int"}]}"#);
    let mut current = control();
    let nullable_physical = schema(vec![Field::new("id", DataType::Int32, true)]);
    let required_physical = schema(vec![Field::new("id", DataType::Int32, false)]);
    compare(&nullable, &required_physical, false, &mut current).unwrap();
    compare(&nullable, &nullable_physical, false, &mut current).unwrap();
    compare(&required, &required_physical, false, &mut current).unwrap();
    assert_mismatch(compare(&required, &nullable_physical, false, &mut current).unwrap_err());
}

#[test]
fn collection_wrapper_labels_do_not_rename_ordered_user_fields_or_relax_map_keys() {
    let array = flat(
        r#"{"type":"record","name":"r","fields":[{"name":"a","type":["null",{"type":"array","items":["null",{"type":"record","name":"item","fields":[{"name":"k","type":["null","int"]}]}]}]}]}"#,
    );
    let mut current = control();
    let element = |name: &str, typ| {
        DataType::List(Arc::new(Field::new(
            "array",
            DataType::Struct(vec![Field::new(name, typ, true)].into()),
            false,
        )))
    };
    compare(
        &array,
        &schema(vec![Field::new("a", element("k", DataType::Int32), true)]),
        false,
        &mut current,
    )
    .unwrap();
    assert_mismatch(
        compare(
            &array,
            &schema(vec![Field::new(
                "a",
                element("renamed", DataType::Int32),
                true,
            )]),
            false,
            &mut current,
        )
        .unwrap_err(),
    );
    let map = flat(
        r#"{"type":"record","name":"r","fields":[{"name":"m","type":["null",{"type":"map","values":["null","double"]}]}]}"#,
    );
    for key_nullable in [false, true] {
        let datatype = DataType::Map(
            Arc::new(Field::new(
                "key_value",
                DataType::Struct(
                    vec![
                        Field::new("key", DataType::Utf8, key_nullable),
                        Field::new("value", DataType::Float64, true),
                    ]
                    .into(),
                ),
                false,
            )),
            false,
        );
        let result = compare(
            &map,
            &schema(vec![Field::new("m", datatype, true)]),
            false,
            &mut current,
        );
        assert_eq!(result.is_ok(), !key_nullable);
    }
}

#[test]
fn metadata_prefix_is_physical_and_property_bound_with_no_virtual_column_fill() {
    let declared = flat(r#"{"type":"record","name":"r","fields":[{"name":"id","type":"int"}]}"#);
    let mut current = control();
    let data = schema(vec![Field::new("id", DataType::Int32, false)]);
    compare(&declared, &data, false, &mut current).unwrap();
    assert_mismatch(compare(&declared, &data, true, &mut current).unwrap_err());
    let mut fields = META
        .iter()
        .map(|name| Field::new(*name, DataType::Utf8, true))
        .collect::<Vec<_>>();
    fields.push(Field::new("id", DataType::Int32, false));
    let physical = schema(fields);
    compare(&declared, &physical, true, &mut current).unwrap();
    // The property disables population, not the observed writer's fixed prefix.
    compare(&declared, &physical, false, &mut current).unwrap();
    for wrong in [
        schema(
            physical.fields()[..4]
                .iter()
                .map(|f| f.as_ref().clone())
                .collect(),
        ),
        schema({
            let mut fields = physical
                .fields()
                .iter()
                .map(|f| f.as_ref().clone())
                .collect::<Vec<_>>();
            fields.swap(0, 1);
            fields
        }),
        schema({
            let mut fields = physical
                .fields()
                .iter()
                .map(|f| f.as_ref().clone())
                .collect::<Vec<_>>();
            fields[2] = Field::new(META[2], DataType::Int32, true);
            fields
        }),
        schema({
            let mut fields = physical
                .fields()
                .iter()
                .map(|f| f.as_ref().clone())
                .collect::<Vec<_>>();
            fields.insert(5, Field::new("_hoodie_operation", DataType::Utf8, true));
            fields
        }),
    ] {
        assert!(compare(&declared, &wrong, false, &mut current).is_err());
    }
    // Disabling population never suppresses actual declared user-field checks.
    let changed = flat(r#"{"type":"record","name":"r","fields":[{"name":"id","type":"long"}]}"#);
    assert_mismatch(compare(&changed, &physical, false, &mut current).unwrap_err());
    assert!(populated_meta(Some("TRUE")).is_err());
    assert!(populated_meta(Some("not-a-boolean")).is_err());
    assert!(populated_meta(None).unwrap());
}

#[test]
fn every_comparison_callback_preserves_cancellation_and_comparison_allocates_nothing() {
    let declared =
        flat(r#"{"type":"record","name":"r","fields":[{"name":"id","type":["null","int"]}]}"#);
    let physical = schema(vec![Field::new("id", DataType::Int32, true)]);
    let mut current = control();
    let (result, peak, growth) =
        crate::test_alloc::measure(|| compare(&declared, &physical, false, &mut current));
    result.unwrap();
    assert_eq!((peak, growth), (0, 0));
    let checks = current.checks;
    assert!(checks > 2);
    for stop in 0..checks {
        current.checks = 0;
        current.cancel_at = Some(stop);
        assert!(matches!(
            compare(&declared, &physical, false, &mut current),
            Err(Error::Read(ReadError::Canceled))
        ));
    }
}

#[test]
fn full_original_writer_header_matches_real_log_footer_through_the_same_walker() {
    let header = include_bytes!("../../checks/mor_identity/testdata/log-writer-schema.json");
    let bytes = include_bytes!("../../checks/mor_identity/testdata/log-10-content.parquet");
    let mut current = control();
    let physical = prepare_with_options(
        bytes,
        PhysicalLimits::hudi_v6_cow(),
        PhysicalOptions::hudi_v6_cow(),
        &mut current,
    )
    .unwrap();
    let actual = physical.owned_arrow_schema(&mut current).unwrap();
    let limits = cow_schema::Limits::default();
    let quote = cow_schema::inner_storage_quote(header.len(), &limits).unwrap();
    let _original = current.reserve(quote.peak_requested_bytes as u64).unwrap();
    let writer = cow_schema::inspect_inner(
        header,
        cow_schema::InnerSchemaForm::FullStoredMetadata,
        &limits,
        || current.checkpoint(),
    )
    .unwrap();
    let mut used = 0;
    compare_root(
        &writer,
        actual.schema(),
        true,
        true,
        &mut current,
        &mut used,
    )
    .unwrap();
    assert!(used > 0);
    // A full stored declaration cannot masquerade as a stripped user schema.
    assert!(compare(&writer, actual.schema(), true, &mut current).is_err());
}
#[test]
fn original_cow_outer_parse_error_precedes_unadmitted_meta_setting() {
    let mut current = control();
    let called = std::cell::Cell::new(false);
    let physical = schema(vec![Field::new("id", DataType::Int32, true)]);
    let error = admit_outer(
        br#""not-json-avro""#,
        13,
        &physical,
        || {
            called.set(true);
            Err(refused("hudiUnsupportedSchema", "populate-meta-fields"))
        },
        &mut current,
        None,
    )
    .unwrap_err();
    assert!(
        !called.get(),
        "preserve original COW parse-before-meta-setting order"
    );
    assert!(!matches!(
        error,
        Error::Refused {
            subject: "populate-meta-fields",
            ..
        }
    ));
}
#[test]
fn mor_schema_budget_is_input_wide_and_never_restarts_at_another_field_tree() {
    let logical =
        flat(r#"{"type":"record","name":"r","fields":[{"name":"id","type":["null","int"]}]}"#);
    let physical = schema(vec![Field::new("id", DataType::Int32, true)]);
    let mut current = control();
    let mut work = MorWork::new();
    compare_root(
        &logical,
        &physical,
        false,
        false,
        &mut current,
        &mut work.used,
    )
    .unwrap();
    let first = work.used;
    assert!(first > 0);
    compare_root(
        &logical,
        &physical,
        false,
        false,
        &mut current,
        &mut work.used,
    )
    .unwrap();
    assert_eq!(work.used, 2 * first);
    work.used = cow_schema::MAX_WORK_STEPS;
    assert!(
        compare_root(
            &logical,
            &physical,
            false,
            false,
            &mut current,
            &mut work.used
        )
        .is_err()
    );
}
