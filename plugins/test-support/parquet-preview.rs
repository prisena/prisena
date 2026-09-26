//! Test-only oracle for the tracked demo's first three rows in the public leaf
//! reader's Preview shape. Drivers opt in; the package harness stays DTO-neutral.
use serde_json::{Value, json};

const COLUMNS: [&str; 13] = [
    "vendor_id",
    "pickup_at",
    "dropoff_at",
    "passenger_count",
    "trip_distance",
    "fare_amount",
    "fare_decimal",
    "payment",
    "pickup_location",
    "route_segments",
    "trip_id",
    "is_airport",
    "note",
];

pub fn verify_demo_preview(value: &Value, expected_total: u64) -> Result<(), String> {
    let columns = value["columns"]
        .as_array()
        .ok_or("Preview columns are missing")?;
    let rows = value["rows"].as_array().ok_or("Preview rows are missing")?;
    if value["kind"] != "rows"
        || value["evidenceOrigin"] != "native"
        || value["semantics"] != "logicalRows"
        || value["total"] != expected_total
        || value["offset"] != 0
        || value["limit"] != 3
        || rows.len() != 3
        || columns.len() != COLUMNS.len()
        || columns.iter().zip(COLUMNS).any(|(column, name)| {
            column["name"] != name || column["type"].as_str().is_none_or(str::is_empty)
        })
        || rows.iter().any(|row| {
            row.as_array().is_none_or(|cells| {
                cells.len() != columns.len()
                    || cells
                        .iter()
                        .any(|cell| !cell.is_null() && !cell.is_string())
            })
        })
    {
        return Err("Preview window/schema/row shape differs from the demo fixture".into());
    }
    for (index, expected_type) in [
        (0, "Int32"),
        (3, "Int16"),
        (4, "Float64"),
        (5, "Float64"),
        (10, "UInt64"),
        (11, "Boolean"),
        (12, "Utf8"),
    ] {
        if columns[index]["type"] != expected_type {
            return Err("Preview scalar type differs from the demo fixture".into());
        }
    }
    // Nulls, integer values, a Boolean and distinct text prove actual readback,
    // including row order, instead of accepting three arbitrary placeholders.
    let expected = [
        json!(["1", null, "10000000", "true", null]),
        json!([
            "2",
            "2",
            "10000001",
            "false",
            "manual review: distance outlier"
        ]),
        json!(["3", "3", "10000002", "false", "driver note: toll included"]),
    ];
    for (row, expected) in rows.iter().zip(expected) {
        if json!([row[0], row[3], row[10], row[11], row[12]]) != expected {
            return Err("Preview values differ from the demo fixture".into());
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn demo_preview_fixture() -> Value {
    let types = [
        "Int32",
        "Timestamp",
        "Timestamp",
        "Int16",
        "Float64",
        "Float64",
        "Decimal128",
        "Struct",
        "Struct",
        "List",
        "UInt64",
        "Boolean",
        "Utf8",
    ];
    let mut rows = vec![vec![Value::Null; COLUMNS.len()]; 3];
    let selected = [
        json!(["1", null, "10000000", "true", null]),
        json!([
            "2",
            "2",
            "10000001",
            "false",
            "manual review: distance outlier"
        ]),
        json!(["3", "3", "10000002", "false", "driver note: toll included"]),
    ];
    for (row, values) in rows.iter_mut().zip(selected) {
        for (index, value) in [0, 3, 10, 11, 12]
            .into_iter()
            .zip(values.as_array().unwrap())
        {
            row[index] = value.clone();
        }
    }
    json!({"kind":"rows", "evidenceOrigin":"native", "semantics":"logicalRows",
        "total":6000,"offset":0,"limit":3,
        "columns":COLUMNS.into_iter().zip(types).map(|(name, kind)| json!({"name":name,"type":kind})).collect::<Vec<_>>(),
        "rows":rows})
}
