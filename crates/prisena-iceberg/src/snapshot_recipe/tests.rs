use super::*;
use serde_json::{Value, json};
use std::convert::Infallible;

fn input(current: Value) -> Value {
    json!({"format-version":1,"schema":{"type":"struct","fields":[{"id":1,"name":"id","required":true,"type":"long"}]},"partition-spec":[],"current-snapshot-id":current,"snapshots":[
        {"snapshot-id":10,"timestamp-ms":1,"manifest-list":"metadata/old.avro"},
        {"snapshot-id":9007199254740993_i64,"parent-snapshot-id":8,"timestamp-ms":2,"manifest-list":"metadata/current 列.avro"}
    ]})
}
fn inspect(value: &Value) -> IcebergInspection {
    crate::inspect(&serde_json::to_vec(value).unwrap(), || {
        Ok::<_, Infallible>(())
    })
    .unwrap()
}
#[test]
fn current_and_historical_ids_borrow_the_exact_declared_reference() {
    let i = inspect(&input(json!(9007199254740993_i64)));
    let current =
        select_snapshot_recipe(&i, SnapshotChoice::Current, || Ok::<_, Infallible>(())).unwrap();
    let SnapshotRecipe::ManifestList {
        snapshot_id,
        parent_snapshot_id,
        declared_schema_id,
        declared_sequence_number,
        location,
    } = current
    else {
        panic!("captured reference required")
    };
    assert_eq!(snapshot_id, 9007199254740993_i64);
    assert_eq!(parent_snapshot_id, Some(8)); // expired parent need not remain
    assert_eq!(declared_schema_id, None); // absence is not invented current schema
    assert_eq!(declared_sequence_number, None); // V1 declaration stays absent
    assert_eq!(
        location.as_ptr(),
        i.array("snapshots")[1]["manifest-list"]
            .as_str()
            .unwrap()
            .as_ptr()
    );
    assert!(matches!(
        select_snapshot_recipe(&i, SnapshotChoice::Id(10), || Ok::<_, Infallible>(())),
        Ok(SnapshotRecipe::ManifestList {
            snapshot_id: 10,
            location: "metadata/old.avro",
            ..
        })
    ));
    assert!(matches!(
        select_snapshot_recipe(&i, SnapshotChoice::Id(11), || Ok::<_, Infallible>(())),
        Err(SnapshotRecipeError::UnknownSnapshot)
    ));
}
#[test]
fn absent_null_and_minus_one_remain_distinct_without_empty_row_evidence() {
    for (current, expected) in [
        (Value::Null, CurrentSnapshotDeclaration::ExplicitNull),
        (json!(-1), CurrentSnapshotDeclaration::ExplicitNone),
    ] {
        let i = inspect(&input(current));
        assert_eq!(
            select_snapshot_recipe(&i, SnapshotChoice::Current, || Ok::<_, Infallible>(())),
            Ok(SnapshotRecipe::DeclaredNone(expected))
        );
        assert!(matches!(
            select_snapshot_recipe(&i, SnapshotChoice::Id(10), || Ok::<_, Infallible>(())),
            Ok(SnapshotRecipe::ManifestList {
                snapshot_id: 10,
                ..
            })
        ));
    }
    let mut value = input(json!(10));
    value.as_object_mut().unwrap().remove("current-snapshot-id");
    let i = inspect(&value);
    assert_eq!(
        select_snapshot_recipe(&i, SnapshotChoice::Current, || Ok::<_, Infallible>(())),
        Ok(SnapshotRecipe::NotDeclared)
    );
}
#[test]
fn v1_legacy_array_is_not_fabricated_as_an_official_manifest_list() {
    let mut value = input(json!(10));
    let own = &mut value["snapshots"][0];
    own.as_object_mut().unwrap().remove("manifest-list");
    own["manifests"] = json!(["metadata/a.avro", "metadata/b.avro"]);
    let i = inspect(&value);
    let recipe =
        select_snapshot_recipe(&i, SnapshotChoice::Current, || Ok::<_, Infallible>(())).unwrap();
    let SnapshotRecipe::LegacyManifestArray {
        snapshot_id,
        locations,
    } = recipe
    else {
        panic!("retain legacy declaration")
    };
    assert_eq!(snapshot_id, 10);
    assert_eq!(
        locations.as_ptr(),
        i.array("snapshots")[0]["manifests"]
            .as_array()
            .unwrap()
            .as_ptr()
    );
}
#[test]
fn ambiguous_and_empty_sources_refuse_without_selecting_an_alternate() {
    let mut value = input(json!(10));
    value["snapshots"][0]["manifests"] = json!(["metadata/alternate.avro"]);
    let i = inspect(&value);
    assert!(matches!(
        select_snapshot_recipe(&i, SnapshotChoice::Current, || Ok::<_, Infallible>(())),
        Err(SnapshotRecipeError::InvalidReference(_))
    ));
    value["snapshots"][0]
        .as_object_mut()
        .unwrap()
        .remove("manifests");
    value["snapshots"][0]["manifest-list"] = json!("");
    let i = inspect(&value);
    assert!(matches!(
        select_snapshot_recipe(&i, SnapshotChoice::Current, || Ok::<_, Infallible>(())),
        Err(SnapshotRecipeError::InvalidReference(_))
    ));
}
#[test]
fn original_interruption_survives_each_borrowed_scan_checkpoint() {
    let i = inspect(&input(json!(9007199254740993_i64)));
    for stop in 0..3 {
        let mut calls = 0;
        let original = ("same stop", stop);
        let result = select_snapshot_recipe(&i, SnapshotChoice::Current, || {
            let ordinal = calls;
            calls += 1;
            if ordinal == stop {
                Err(original)
            } else {
                Ok(())
            }
        });
        assert_eq!(result, Err(SnapshotRecipeError::Interrupted(original)));
    }
}
