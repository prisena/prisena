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

//! Read actual immutable capacities for the exact admitted constructor history.
//!
//! This is not a general mutable-object audit: callers must prove
//! the official serde/checked-record constructor, no removals/shrinks/mutations,
//! and completed original-account StructType cache prewarming. The target cfg
//! only rejects other platforms; it does not prove the compiler/allocator cohort.
//! Raw aliases must
//! retain their covering owner. This creates no payment or source authority.
//!
//! String/Vec capacities and private caches are read without clones, getters
//! that initialize a cache, serialization, allocations or error formatting.
//! Shared Arc pointees can be conservatively counted more than once across
//! separate root schemas/objects; map index aliases into a Schema's field tree
//! are counted only as their map-entry Arc pointer, not new pointee allocations.
use std::alloc::Layout;
use std::collections::{HashMap, HashSet};
use std::mem::size_of;
use std::sync::atomic::AtomicUsize;

use crate::spec::{
    DataFile, Datum, Literal, Manifest, ManifestEntry, ManifestFile, ManifestList,
    ManifestMetadata, NestedField, PartitionSpec, PrimitiveLiteral, PrimitiveType, Schema,
    Snapshot, TableMetadata, Type,
};

/// Typed audit refusal; contains no allocated error/backtrace or hidden owner.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    /// Checked layout/capacity arithmetic exceeded the source profile.
    Arithmetic,
    /// Target/compiler/allocator cohort is not the externally qualified one.
    Cohort,
    /// Capacity cannot come from the required insert-only allocation history.
    MapHistory,
    /// The original paid construction did not freeze both lazy indexes.
    CacheNotWarm,
    /// This different builder owns opaque alias-map capacities.
    AliasMap,
    /// The immutable graph exceeds the separately admitted traversal depth.
    Depth,
}
type Result<T> = std::result::Result<T, Refusal>;
fn add(a: usize, b: usize) -> Result<usize> {
    a.checked_add(b)
        .filter(|&n| n <= isize::MAX as usize)
        .ok_or(Refusal::Arithmetic)
}
fn mul(a: usize, b: usize) -> Result<usize> {
    a.checked_mul(b)
        .filter(|&n| n <= isize::MAX as usize)
        .ok_or(Refusal::Arithmetic)
}
fn up(n: usize, a: usize) -> Result<usize> {
    Ok(add(n, a - 1)? & !(a - 1))
}

pub(crate) struct Audit {
    bytes: usize,
    control_width: usize,
}
impl Audit {
    fn new() -> Result<Self> {
        if !cfg!(all(
            target_os = "macos",
            target_arch = "aarch64",
            target_pointer_width = "64"
        )) {
            return Err(Refusal::Cohort);
        }
        Ok(Self {
            bytes: 0,
            control_width: 8,
        })
    }
    pub(crate) fn add(&mut self, n: usize) -> Result<()> {
        self.bytes = add(self.bytes, n)?;
        Ok(())
    }
    pub(crate) fn string(&mut self, v: &String) -> Result<()> {
        self.add(v.capacity())
    }
    pub(crate) fn vec<T>(&mut self, v: &Vec<T>) -> Result<()> {
        self.add(mul(v.capacity(), size_of::<T>())?)
    }
    pub(crate) fn boxed<T>(&mut self) -> Result<()> {
        self.add(size_of::<T>())
    }
    pub(crate) fn arc<T>(&mut self) -> Result<()> {
        self.add(
            Layout::new::<[AtomicUsize; 2]>()
                .extend(Layout::new::<T>())
                .map_err(|_| Refusal::Arithmetic)?
                .0
                .pad_to_align()
                .size(),
        )
    }
    pub(crate) fn map<K, V>(&mut self, v: &HashMap<K, V>) -> Result<()> {
        self.table::<(K, V)>(v.capacity())
    }
    pub(crate) fn set<K>(&mut self, v: &HashSet<K>) -> Result<()> {
        self.table::<(K, ())>(v.capacity())
    }
    fn table<T>(&mut self, capacity: usize) -> Result<()> {
        if capacity == 0 {
            return Ok(());
        }
        // Source-qualified insert-only maps on the pinned aarch64 std/hashbrown
        // cohort. Public capacity alone is insufficient with tombstones. This
        // API's mandatory constructor/no-mutation proof is separate from this
        // representability check. No std layout cast is used.
        let buckets = capacity
            .checked_next_power_of_two()
            .ok_or(Refusal::Arithmetic)?;
        let supported = if buckets <= 8 {
            buckets - 1
        } else {
            mul(buckets, 7)? / 8
        };
        if buckets < 4 || supported != capacity {
            return Err(Refusal::MapHistory);
        }
        let element = Layout::new::<T>();
        self.add(add(
            add(
                up(
                    mul(buckets, element.size())?,
                    element.align().max(self.control_width),
                )?,
                buckets,
            )?,
            self.control_width,
        )?)
    }
    pub(crate) fn strings(&mut self, v: &HashMap<String, String>) -> Result<()> {
        self.map(v)?;
        for (k, v) in v {
            self.string(k)?;
            self.string(v)?;
        }
        Ok(())
    }
}
fn depth(n: usize) -> Result<()> {
    if n > 64 { Err(Refusal::Depth) } else { Ok(()) }
}
pub(crate) fn field(value: &NestedField, a: &mut Audit, d: usize) -> Result<()> {
    depth(d)?;
    a.arc::<NestedField>()?;
    a.string(&value.name)?;
    if let Some(v) = &value.doc {
        a.string(v)?;
    }
    a.boxed::<Type>()?;
    kind(&value.field_type, a, d + 1)?;
    for v in [&value.initial_default, &value.write_default]
        .into_iter()
        .flatten()
    {
        literal(v, a, d + 1)?;
    }
    Ok(())
}
pub(crate) fn kind(value: &Type, a: &mut Audit, d: usize) -> Result<()> {
    depth(d)?;
    match value {
        Type::Struct(v) => v.checked_retained_storage(a, d + 1),
        Type::List(v) => field(&v.element_field, a, d + 1),
        Type::Map(v) => {
            field(&v.key_field, a, d + 1)?;
            field(&v.value_field, a, d + 1)
        }
        Type::Primitive(v) => primitive_type(v, a),
        Type::Variant(_) => Ok(()),
    }
}
// Geospatial types retain their CRS String; every other primitive type is inline.
fn primitive_type(value: &PrimitiveType, a: &mut Audit) -> Result<()> {
    match value {
        PrimitiveType::Geometry(v) => a.add(v.checked_crs_capacity()),
        PrimitiveType::Geography(v) => a.add(v.checked_crs_capacity()),
        _ => Ok(()),
    }
}
fn primitive(value: &PrimitiveLiteral, a: &mut Audit) -> Result<()> {
    match value {
        PrimitiveLiteral::String(v) => a.string(v),
        PrimitiveLiteral::Binary(v) => a.vec(v),
        _ => Ok(()),
    }
}
pub(crate) fn literal(value: &Literal, a: &mut Audit, d: usize) -> Result<()> {
    depth(d)?;
    match value {
        Literal::Primitive(v) => primitive(v, a),
        Literal::Struct(v) => v.checked_retained_storage(a, d + 1),
        Literal::List(v) => {
            a.vec(v)?;
            for v in v.iter().flatten() {
                literal(v, a, d + 1)?;
            }
            Ok(())
        }
        Literal::Map(v) => v.checked_retained_storage(a, d + 1),
    }
}
fn datum(value: &Datum, a: &mut Audit) -> Result<()> {
    primitive_type(value.data_type(), a)?;
    primitive(value.literal(), a)
}
fn spec(value: &PartitionSpec, a: &mut Audit) -> Result<()> {
    value.checked_retained_storage(a)
}
fn schema_deep(value: &Schema, a: &mut Audit) -> Result<()> {
    value.checked_retained_storage(a, 0)
}
fn metadata(value: &ManifestMetadata, a: &mut Audit) -> Result<()> {
    a.arc::<Schema>()?;
    schema_deep(&value.schema, a)?;
    spec(&value.partition_spec, a)
}
fn data_file(value: &DataFile, a: &mut Audit) -> Result<()> {
    a.string(&value.file_path)?;
    value.partition.checked_retained_storage(a, 0)?;
    a.map(&value.column_sizes)?;
    a.map(&value.value_counts)?;
    a.map(&value.null_value_counts)?;
    a.map(&value.nan_value_counts)?;
    for map in [&value.lower_bounds, &value.upper_bounds] {
        a.map(map)?;
        for v in map.values() {
            datum(v, a)?;
        }
    }
    if let Some(v) = &value.key_metadata {
        a.vec(v)?;
    }
    if let Some(v) = &value.split_offsets {
        a.vec(v)?;
    }
    if let Some(v) = &value.equality_ids {
        a.vec(v)?;
    }
    if let Some(v) = &value.referenced_data_file {
        a.string(v)?;
    }
    Ok(())
}
fn snapshot(value: &Snapshot, a: &mut Audit) -> Result<()> {
    a.string(&value.manifest_list)?;
    a.strings(&value.summary.additional_properties)?;
    if let Some(v) = &value.encryption_key_id {
        a.string(v)?;
    }
    Ok(())
}
fn manifest_file(value: &ManifestFile, a: &mut Audit) -> Result<()> {
    a.string(&value.manifest_path)?;
    if let Some(v) = &value.key_metadata {
        a.vec(v)?;
    }
    if let Some(v) = &value.partitions {
        a.vec(v)?;
        for v in v {
            for v in [&v.lower_bound, &v.upper_bound].into_iter().flatten() {
                a.add(v.capacity())?;
            }
        }
    }
    Ok(())
}
/// Immutable original serde schema after original-account cache prewarming.
/// Includes root inline storage; arbitrary alias builders explicitly refuse.
pub fn schema(value: &Schema) -> Result<usize> {
    let mut a = Audit::new()?;
    a.add(size_of::<Schema>())?;
    schema_deep(value, &mut a)?;
    Ok(a.bytes)
}
/// Includes the root inline object and independently measured actual capacities.
/// Only the exact immutable original serde path/no-removal history is admitted.
pub fn table_metadata(value: &TableMetadata) -> Result<usize> {
    table_metadata_with_audit(value, Audit::new()?)
}
/// Requested storage projection for `TableMetadata::clone` on the same frozen
/// direct-serde/checked-record history. String/Vec clones cannot request more
/// than the original capacities; fresh HashMap/HashSet clones use the selected
/// std/hashbrown Group width, conservatively at most 16. Shared Arc pointees
/// are counted again rather than granting credit for their aliasing. This is
/// only arithmetic: the caller must reserve the original account BEFORE clone
/// and keep its covering owner through every resulting alias and error.
/// Original retained audits keep their separate 8-byte cohort contract.
pub fn table_metadata_clone(value: &TableMetadata) -> Result<usize> {
    let mut a = Audit::new()?;
    a.control_width = 16;
    table_metadata_with_audit(value, a)
}
fn table_metadata_with_audit(value: &TableMetadata, mut a: Audit) -> Result<usize> {
    a.add(size_of::<TableMetadata>())?;
    a.string(&value.location)?;
    a.map(&value.schemas)?;
    for v in value.schemas.values() {
        a.arc::<Schema>()?;
        schema_deep(v, &mut a)?;
    }
    a.map(&value.partition_specs)?;
    for v in value.partition_specs.values() {
        a.arc::<PartitionSpec>()?;
        spec(v, &mut a)?;
    }
    a.arc::<PartitionSpec>()?;
    spec(&value.default_spec, &mut a)?;
    value
        .default_partition_type
        .checked_retained_storage(&mut a, 0)?;
    a.strings(&value.properties)?;
    a.map(&value.snapshots)?;
    for v in value.snapshots.values() {
        a.arc::<Snapshot>()?;
        snapshot(v, &mut a)?;
    }
    a.vec(&value.snapshot_log)?;
    a.vec(&value.metadata_log)?;
    for v in &value.metadata_log {
        a.string(&v.metadata_file)?;
    }
    a.map(&value.sort_orders)?;
    for v in value.sort_orders.values() {
        a.arc::<crate::spec::SortOrder>()?;
        a.vec(&v.fields)?;
    }
    a.map(&value.refs)?;
    for k in value.refs.keys() {
        a.string(k)?;
    }
    a.map(&value.statistics)?;
    for v in value.statistics.values() {
        a.string(&v.statistics_path)?;
        if let Some(v) = &v.key_metadata {
            a.string(v)?;
        }
        a.vec(&v.blob_metadata)?;
        for v in &v.blob_metadata {
            a.string(&v.r#type)?;
            a.vec(&v.fields)?;
            a.strings(&v.properties)?;
        }
    }
    a.map(&value.partition_statistics)?;
    for v in value.partition_statistics.values() {
        a.string(&v.statistics_path)?;
    }
    a.map(&value.encryption_keys)?;
    for (k, v) in &value.encryption_keys {
        a.string(k)?;
        a.string(&v.key_id)?;
        a.vec(&v.encrypted_key_metadata)?;
        if let Some(v) = &v.encrypted_by_id {
            a.string(v)?;
        }
        a.strings(&v.properties)?;
    }
    Ok(a.bytes)
}
/// Actual immutable checked-record list, including every retained summary buffer.
pub fn manifest_list(value: &ManifestList) -> Result<usize> {
    let mut a = Audit::new()?;
    a.add(size_of::<ManifestList>())?;
    value.checked_retained_storage(&mut a)?;
    Ok(a.bytes)
}
/// Actual checked-record manifest under its frozen actual parent occurrence.
pub fn manifest(value: &Manifest) -> Result<usize> {
    let mut a = Audit::new()?;
    a.add(size_of::<Manifest>())?;
    value.checked_retained_storage(&mut a)?;
    Ok(a.bytes)
}
pub(crate) fn manifest_deep(
    value: &ManifestMetadata,
    entries: &Vec<std::sync::Arc<ManifestEntry>>,
    a: &mut Audit,
) -> Result<()> {
    metadata(value, a)?;
    a.vec(entries)?;
    for v in entries {
        a.arc::<ManifestEntry>()?;
        data_file(v.data_file(), a)?;
    }
    Ok(())
}
pub(crate) fn list_deep(entries: &Vec<ManifestFile>, a: &mut Audit) -> Result<()> {
    a.vec(entries)?;
    for v in entries {
        manifest_file(v, a)?;
    }
    Ok(())
}

// The audit refuses every target but the qualified one.
#[cfg(all(
    test,
    target_os = "macos",
    target_arch = "aarch64",
    target_pointer_width = "64"
))]
mod tests {
    use super::*;
    use crate::spec::GeometryType;

    fn warmed_geometry_schema(geometry: GeometryType) -> Schema {
        let schema = Schema::builder()
            .with_fields(vec![
                NestedField::optional(1, "g", Type::Primitive(PrimitiveType::Geometry(geometry)))
                    .into(),
            ])
            .build()
            .unwrap();
        // The audit requires both lazy StructType lookups to be initialized already.
        assert!(schema.as_struct().field_by_id(1).is_some());
        assert!(schema.as_struct().field_by_name("g").is_some());
        schema
    }

    #[test]
    fn schema_audit_counts_the_retained_geometry_crs() {
        let short = GeometryType::new(Some("EPSG:3857".to_string())).unwrap();
        let long = GeometryType::new(Some("EPSG:3857 with a longer name".to_string())).unwrap();
        let short_bytes = schema(&warmed_geometry_schema(short.clone())).unwrap();
        let long_bytes = schema(&warmed_geometry_schema(long.clone())).unwrap();
        assert_eq!(
            long_bytes - short_bytes,
            long.checked_crs_capacity() - short.checked_crs_capacity()
        );
    }
}
