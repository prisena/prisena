//! The Data Type family a Format Adapter reports beside a rendered type label.
//!
//! The Semantic Mark Registry's `storage.data-type` namespace binds exactly
//! seven source identities — `design/icon-system/bindings/storage.json` — and
//! they are the families themselves rather than any format's type names,
//! because the family is the fact an Adapter can state and a presentation
//! seam cannot recover. ADR-0098 puts classification on this side of the
//! bridge: "Format Adapters classify typed native facts into Semantic Mark IDs
//! before presentation; the mark module never regex-classifies arbitrary
//! evidence strings." Until this existed the frontend matched
//! `/TIMESTAMP|DATE|TIME|INTERVAL/` against whatever label was on screen, so a
//! column called `interval_notes` picked the temporal mark.
//!
//! Each crate maps its own typed vocabulary — Parquet's physical `Type` and
//! `LogicalType`, ORC's proto type `Kind`, Avro's writer-schema type keyword,
//! Paimon's `DataType`, Arrow's `DataType` for previews — to one of these seven
//! and serialises it next to the exact label, which stays authoritative and is
//! never abbreviated. `Other` is a real family with a real drawing, not an
//! absence: a type the vocabulary does not place lands there and says so.

use serde::Serialize;

/// One of the seven Data Type families of the Semantic Mark Registry.
///
/// Serialises to the registry's source identity (`number`, `text`, …), which
/// is what `storageMarkFor("data-type", family)` resolves on the other side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DataTypeFamily {
    /// Integers, floats and decimals of any width or precision.
    Number,
    /// Character strings, enumerations, UUIDs and JSON text.
    Text,
    /// Dates, times, timestamps, intervals and durations.
    Temporal,
    /// Two-valued or three-valued logic.
    Boolean,
    /// Structs, lists, maps, unions and other containers of other types.
    Nested,
    /// Byte strings, fixed-length or not, and BSON.
    Binary,
    /// A type the vocabulary does not place, including null.
    Other,
}

impl DataTypeFamily {
    /// Every family, in the order the registry lists its sub-namespace.
    pub const ALL: [DataTypeFamily; 7] = [
        DataTypeFamily::Binary,
        DataTypeFamily::Boolean,
        DataTypeFamily::Nested,
        DataTypeFamily::Number,
        DataTypeFamily::Other,
        DataTypeFamily::Temporal,
        DataTypeFamily::Text,
    ];

    /// The registry's source identity for this family.
    pub fn as_str(self) -> &'static str {
        match self {
            DataTypeFamily::Number => "number",
            DataTypeFamily::Text => "text",
            DataTypeFamily::Temporal => "temporal",
            DataTypeFamily::Boolean => "boolean",
            DataTypeFamily::Nested => "nested",
            DataTypeFamily::Binary => "binary",
            DataTypeFamily::Other => "other",
        }
    }

    /// The family of an Arrow type, for the data previews every format
    /// produces through DataFusion.
    ///
    /// A dictionary or run-end encoding is a storage arrangement of its value
    /// type, so it takes the value type's family; the Preview label still
    /// prints the whole Arrow type.
    #[cfg(feature = "arrow")]
    pub fn of_arrow(data_type: &arrow_schema::DataType) -> DataTypeFamily {
        use arrow_schema::DataType as T;
        match data_type {
            T::Null => DataTypeFamily::Other,
            T::Boolean => DataTypeFamily::Boolean,
            T::Int8
            | T::Int16
            | T::Int32
            | T::Int64
            | T::UInt8
            | T::UInt16
            | T::UInt32
            | T::UInt64
            | T::Float16
            | T::Float32
            | T::Float64
            | T::Decimal32(_, _)
            | T::Decimal64(_, _)
            | T::Decimal128(_, _)
            | T::Decimal256(_, _) => DataTypeFamily::Number,
            T::Timestamp(_, _)
            | T::Date32
            | T::Date64
            | T::Time32(_)
            | T::Time64(_)
            | T::Duration(_)
            | T::Interval(_) => DataTypeFamily::Temporal,
            T::Binary | T::FixedSizeBinary(_) | T::LargeBinary | T::BinaryView => {
                DataTypeFamily::Binary
            }
            T::Utf8 | T::LargeUtf8 | T::Utf8View => DataTypeFamily::Text,
            T::List(_)
            | T::ListView(_)
            | T::FixedSizeList(_, _)
            | T::LargeList(_)
            | T::LargeListView(_)
            | T::Struct(_)
            | T::Union(_, _)
            | T::Map(_, _) => DataTypeFamily::Nested,
            T::Dictionary(_, value) => DataTypeFamily::of_arrow(value),
            T::RunEndEncoded(_, values) => DataTypeFamily::of_arrow(values.data_type()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DataTypeFamily;

    #[test]
    fn serialises_to_the_registry_identity() {
        for family in DataTypeFamily::ALL {
            let json = serde_json::to_string(&family).expect("serialise");
            assert_eq!(json, format!("\"{}\"", family.as_str()));
        }
    }

    /// The seven identities the registry binds are exactly these seven, so a
    /// family added on one side without the other is caught here rather than
    /// as a mark that silently resolves to `other` at runtime.
    #[test]
    fn matches_the_registry_bindings() {
        let bindings = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../design/icon-system/bindings/storage.json"
        ))
        .expect("the storage bindings are tracked beside this crate");
        let bindings: serde_json::Value = serde_json::from_str(&bindings).expect("valid JSON");
        let mut bound: Vec<&str> = bindings["bindings"]
            .as_array()
            .expect("bindings array")
            .iter()
            .filter(|binding| binding["namespace"] == "data-type")
            .map(|binding| binding["sourceIdentity"].as_str().expect("identity"))
            .collect();
        bound.sort_unstable();
        let mut families: Vec<&str> = DataTypeFamily::ALL.iter().map(|f| f.as_str()).collect();
        families.sort_unstable();
        assert_eq!(bound, families);
    }

    #[cfg(feature = "arrow")]
    #[test]
    fn classifies_arrow_types_by_their_value() {
        use arrow_schema::{DataType, Field, TimeUnit};
        assert_eq!(
            DataTypeFamily::of_arrow(&DataType::Int32),
            DataTypeFamily::Number
        );
        assert_eq!(
            DataTypeFamily::of_arrow(&DataType::Decimal128(12, 2)),
            DataTypeFamily::Number
        );
        assert_eq!(
            DataTypeFamily::of_arrow(&DataType::Timestamp(TimeUnit::Microsecond, None)),
            DataTypeFamily::Temporal
        );
        assert_eq!(
            DataTypeFamily::of_arrow(&DataType::Utf8View),
            DataTypeFamily::Text
        );
        assert_eq!(
            DataTypeFamily::of_arrow(&DataType::FixedSizeBinary(16)),
            DataTypeFamily::Binary
        );
        assert_eq!(
            DataTypeFamily::of_arrow(&DataType::Boolean),
            DataTypeFamily::Boolean
        );
        assert_eq!(
            DataTypeFamily::of_arrow(&DataType::Null),
            DataTypeFamily::Other
        );
        let element = std::sync::Arc::new(Field::new("item", DataType::Int64, true));
        assert_eq!(
            DataTypeFamily::of_arrow(&DataType::List(element)),
            DataTypeFamily::Nested
        );
        assert_eq!(
            DataTypeFamily::of_arrow(&DataType::Dictionary(
                Box::new(DataType::Int8),
                Box::new(DataType::Utf8)
            )),
            DataTypeFamily::Text
        );
    }
}
