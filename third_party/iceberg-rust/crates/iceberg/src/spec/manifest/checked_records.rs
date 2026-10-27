// Licensed to the Apache Software Foundation (ASF) under one
// or more contributor license agreements.  See the NOTICE file
// distributed with this work for additional information
// regarding copyright ownership.  The ASF licenses this file
// to you under the Apache License, Version 2.0 (the
// "License"); you may not use this file except in compliance
// with the License.  You may obtain a copy of the License at
//
//   http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing,
// software distributed under the License is distributed on an
// "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
// KIND, either express or implied.  See the License for the
// specific language governing permissions and limitations
// under the License.

//! The restricted `PrimitiveValuesV1` input profile.
//!
//! Inputs are complete, already checked Avro values together with their exact
//! frozen writer schema. No OCF reader, codec, FileIO or Arrow-to-Avro encoding
//! runs here. This is deliberately not a bridge from logical Arrow values:
//! decimal, UUID, logical types, fixed/enum/reference schemas and multi-value
//! unions refuse. In particular, canonicalizing decimal bytes would change the
//! upstream raw-width acceptance and is not allowed.
//!
//! The caller must admit all overlapping input, resolver, DTO, projection, metric,
//! output Arc and error allocations before this call, on its original account.
//! These bare outputs and their nested clones do not carry a funding owner.
//! Keep an independent covering owner through every final derived alias and
//! error. This seam supplies neither that proof nor native source/row authority.

/// Pure compiled-Layout reflection; no constructor budget or source authority.
pub mod requested_layouts;

/// Pure read-only capacity audit for separately qualified immutable constructors.
pub mod retained_storage;

use apache_avro::from_value;
use apache_avro::schema::Schema as AvroSchema;
use apache_avro::types::Value;

use super::{_serde, Manifest, ManifestEntry, ManifestMetadata};
use crate::avro::Resolved;
use crate::error::invalid_data;
use crate::spec::{Datum, FormatVersion, ManifestFile, ManifestList, Schema, Type};
use crate::{Error, ErrorKind, Result};

/// Validate the finite, representation-preserving checked-record input profile.
///
/// Both nullable-union orders are accepted. All other unions and every logical
/// annotation represented by a distinct Apache schema variant are unsupported.
/// The writer record's field names, order, absence and defaults are preserved;
/// a caller must not reconstruct them from an Arrow logical schema.
pub fn validate_writer_profile(schema: &AvroSchema) -> Result<()> {
    validate_schema(schema, 0)
}

fn unsupported(message: &'static str) -> Error {
    Error::new(ErrorKind::FeatureUnsupported, message)
}

fn validate_schema(schema: &AvroSchema, depth: usize) -> Result<()> {
    if depth > 64 {
        return Err(unsupported(
            "checked record schema depth exceeds PrimitiveValuesV1",
        ));
    }
    match schema {
        AvroSchema::Null
        | AvroSchema::Boolean
        | AvroSchema::Int
        | AvroSchema::Long
        | AvroSchema::Float
        | AvroSchema::Double
        | AvroSchema::Bytes
        | AvroSchema::String => Ok(()),
        AvroSchema::Array(array) => validate_schema(&array.items, depth + 1),
        AvroSchema::Record(record) => {
            for (index, field) in record.fields.iter().enumerate() {
                if record.fields[..index]
                    .iter()
                    .any(|prior| prior.name == field.name)
                {
                    return Err(invalid_data!(
                        "duplicate checked writer field: {}",
                        field.name
                    ));
                }
                validate_schema(&field.schema, depth + 1)?;
            }
            Ok(())
        }
        AvroSchema::Union(union) => {
            let variants = union.variants();
            if variants.len() != 2
                || variants
                    .iter()
                    .filter(|v| matches!(v, AvroSchema::Null))
                    .count()
                    != 1
            {
                return Err(unsupported(
                    "checked record union is not nullable single-value",
                ));
            }
            for variant in variants {
                validate_schema(variant, depth + 1)?;
            }
            Ok(())
        }
        _ => Err(unsupported(
            "checked record writer representation is outside PrimitiveValuesV1",
        )),
    }
}

/// Borrow only an already initialized original canonical V1 schema. No parser,
/// lazy, cache, allocation or source authority is created by this getter.
pub fn manifest_list_v1_schema_if_initialized() -> Option<&'static AvroSchema> {
    ManifestList::v1_reader_schema_if_initialized()
}

/// Force the ORIGINAL canonical schema. An admitting caller must publish its
/// fixed permanent process payment before this call and serialize it with all
/// Apache constructors/default regex users. This hook supplies no such payment,
/// source authority, Complete provenance or row capability by itself.
pub fn initialize_manifest_list_v1_schema() -> &'static AvroSchema {
    ManifestList::v1_reader_schema()
}

/// Normalize an already checked Manifest List with the exact upstream converters.
///
/// V1 applies Apache's canonical reader-schema resolution exactly when its raw
/// reader does (writer schema differs); defaults/projection/promotion therefore
/// stay upstream semantics. The complete owned Values overlap that resolution.
pub fn manifest_list(
    writer_schema: &AvroSchema,
    mut values: Vec<Value>,
    version: FormatVersion,
) -> Result<ManifestList> {
    reject_v3(version)?;
    validate_writer_profile(writer_schema)?;
    for value in &values {
        validate_record(value, writer_schema)?;
    }
    if version == FormatVersion::V1 && writer_schema != ManifestList::v1_reader_schema() {
        values = values
            .into_iter()
            .map(|value| {
                value
                    .resolve(ManifestList::v1_reader_schema())
                    .map_err(Error::from)
            })
            .collect::<Result<Vec<_>>>()?;
    }
    ManifestList::from_checked_values(values, version)
}

/// Normalize one physical manifest under one immutable parent occurrence.
///
/// Raw metric checks precede all upstream map conversion. Unknown schema field
/// IDs remain legal evolution: their bounds have a checked byte representation
/// and are then ignored by the original converter. Known bounds use the same
/// official typed conversion, and duplicate IDs/negative counts explicitly
/// refuse under this stricter checked profile.
pub fn manifest(
    writer_schema: &AvroSchema,
    metadata: ManifestMetadata,
    values: Vec<Value>,
    parent: &ManifestFile,
) -> Result<Manifest> {
    reject_v3(metadata.format_version)?;
    if parent.first_row_id.is_some() {
        return Err(unsupported(
            "checked v1/v2 manifest occurrence has v3 row lineage",
        ));
    }
    validate_writer_profile(writer_schema)?;
    let partition_type = Type::Struct(metadata.partition_spec.partition_type(&metadata.schema)?);
    let mut entries = Vec::<ManifestEntry>::with_capacity(values.len());
    for value in &values {
        validate_record(value, writer_schema)?;
        validate_raw_metrics(value, &metadata.schema)?;
        let entry = match metadata.format_version {
            FormatVersion::V1 => from_value::<Resolved<_serde::ManifestEntryV1>>(value)?
                .0
                .try_into(
                    metadata.partition_spec.spec_id(),
                    &partition_type,
                    &metadata.schema,
                )?,
            FormatVersion::V2 => from_value::<Resolved<_serde::ManifestEntryV2>>(value)?
                .0
                .try_into(
                    metadata.partition_spec.spec_id(),
                    &partition_type,
                    &metadata.schema,
                )?,
            FormatVersion::V3 => {
                return Err(unsupported(
                    "checked record profile supports Iceberg v1/v2 only",
                ));
            }
        };
        if entry.data_file.first_row_id.is_some() {
            return Err(unsupported("checked v1/v2 entry has v3 row lineage"));
        }
        entries.push(entry);
    }
    super::reader::inherit_manifest_entries(parent, &mut entries)?;
    Ok(Manifest::new(metadata, entries))
}

fn reject_v3(version: FormatVersion) -> Result<()> {
    if version == FormatVersion::V3 {
        return Err(unsupported(
            "checked record profile supports Iceberg v1/v2 only",
        ));
    }
    Ok(())
}

fn validate_record(value: &Value, schema: &AvroSchema) -> Result<()> {
    if !matches!((value, schema), (Value::Record(_), AvroSchema::Record(_))) {
        return Err(invalid_data!("checked input is not a writer record"));
    }
    validate_value_shape(value, schema, 0)
}

// Apache Value::validate permits omitted nullable fields and naked union
// branches. Complete writer records need the stronger exact shape below: no
// absent field/default invention, reordered fields or lost union discriminator.
// This walks decoded values; it is neither another binary reader nor Iceberg
// normalization. All semantic conversion remains in the upstream DTOs.
fn validate_value_shape(value: &Value, schema: &AvroSchema, depth: usize) -> Result<()> {
    if depth > 64 {
        return Err(unsupported(
            "checked record value depth exceeds PrimitiveValuesV1",
        ));
    }
    match (value, schema) {
        (Value::Null, AvroSchema::Null)
        | (Value::Boolean(_), AvroSchema::Boolean)
        | (Value::Int(_), AvroSchema::Int)
        | (Value::Long(_), AvroSchema::Long)
        | (Value::Float(_), AvroSchema::Float)
        | (Value::Double(_), AvroSchema::Double)
        | (Value::Bytes(_), AvroSchema::Bytes)
        | (Value::String(_), AvroSchema::String) => Ok(()),
        (Value::Record(values), AvroSchema::Record(record)) => {
            if values.len() != record.fields.len() {
                return Err(invalid_data!("checked record omits or adds a writer field"));
            }
            for ((name, value), field) in values.iter().zip(&record.fields) {
                if name != &field.name {
                    return Err(invalid_data!(
                        "checked record field order/name differs from writer"
                    ));
                }
                validate_value_shape(value, &field.schema, depth + 1)?;
            }
            Ok(())
        }
        (Value::Array(values), AvroSchema::Array(array)) => {
            for value in values {
                validate_value_shape(value, &array.items, depth + 1)?;
            }
            Ok(())
        }
        (Value::Union(index, value), AvroSchema::Union(union)) => {
            let variant = union.variants().get(*index as usize).ok_or_else(|| {
                invalid_data!("checked union discriminator exceeds writer variants")
            })?;
            validate_value_shape(value, variant, depth + 1)
        }
        _ => Err(invalid_data!(
            "checked value representation differs from frozen writer schema"
        )),
    }
}

fn unwrapped(mut value: &Value) -> &Value {
    while let Value::Union(_, inner) = value {
        value = inner;
    }
    value
}

fn field<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Record(fields) = unwrapped(value) else {
        return None;
    };
    fields
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| unwrapped(value))
}

fn integer(value: &Value) -> Option<i64> {
    match unwrapped(value) {
        Value::Int(v) => Some(i64::from(*v)),
        Value::Long(v) => Some(*v),
        _ => None,
    }
}

fn validate_raw_metrics(value: &Value, schema: &Schema) -> Result<()> {
    let data_file = field(value, "data_file").ok_or_else(|| invalid_data!("missing data_file"))?;
    for name in [
        "column_sizes",
        "value_counts",
        "null_value_counts",
        "nan_value_counts",
        "lower_bounds",
        "upper_bounds",
    ] {
        let Some(values) = field(data_file, name) else {
            continue;
        };
        if matches!(values, Value::Null) {
            continue;
        }
        let Value::Array(values) = values else {
            return Err(invalid_data!("metric {name} is not an array"));
        };
        for (index, item) in values.iter().enumerate() {
            let key = field(item, "key")
                .and_then(integer)
                .and_then(|key| i32::try_from(key).ok())
                .ok_or_else(|| invalid_data!("metric {name} has invalid field id"))?;
            if values[..index]
                .iter()
                .any(|prior| field(prior, "key").and_then(integer) == Some(i64::from(key)))
            {
                return Err(invalid_data!("metric {name} has duplicate field id {key}"));
            }
            let metric =
                field(item, "value").ok_or_else(|| invalid_data!("metric {name} has no value"))?;
            if matches!(name, "lower_bounds" | "upper_bounds") {
                let Value::Bytes(bytes) = metric else {
                    return Err(invalid_data!("bound {name} is not bytes"));
                };
                let field = schema
                    .field_by_id(key)
                    .or_else(|| crate::metadata_columns::get_metadata_field(key).ok());
                if let Some(field) = field {
                    let primitive = field
                        .field_type
                        .as_primitive_type()
                        .ok_or_else(|| invalid_data!("bound for nonprimitive field {key}"))?;
                    Datum::try_from_bytes(bytes, primitive.clone())?;
                }
            } else if integer(metric).is_none_or(|count| count < 0) {
                return Err(invalid_data!(
                    "metric {name} has a negative or noninteger count"
                ));
            }
        }
    }
    Ok(())
}
