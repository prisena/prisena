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

//! Layout-only facts needed by a separately source-derived original-account
//! constructor quote. This returns no budget, source, row or alias authority.
//! It does not traverse inputs, construct a Schema, initialize a lazy, read a
//! cache, format an error, or allocate a container. Every deep backing store,
//! growth overlap, clone, bootstrap and typed failure needs separate terms.

use std::alloc::Layout;

/// One inline element layout, measured in the actual compiled feature cohort.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NamedLayout {
    /// Constant type label from the exact inventoried source.
    pub name: &'static str,
    /// Actual compiled inline layout; deep backing stores are separate.
    pub layout: Layout,
}
impl NamedLayout {
    pub(crate) const fn of<T>(name: &'static str) -> Self {
        Self {
            name,
            layout: Layout::new::<T>(),
        }
    }
}

/// Private DTO/accessor layouts that cannot safely be mirrored in native code.
/// None of these arrays count the deep heap of an existing object.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConstructorLayouts {
    /// Private manifest-entry and data-file converter DTO layouts.
    pub manifest_dtos: [NamedLayout; 5],
    /// Private V1/V2 manifest-list and manifest-file DTO layouts.
    pub manifest_list_dtos: [NamedLayout; 4],
    /// Private schema serde/builder, accessor and accessor-map entry layouts.
    pub schema: [NamedLayout; 6],
    /// Private versioned table-metadata and V1/V2/V3 snapshot serde DTO layouts.
    pub table_metadata_dtos: [NamedLayout; 8],
    /// Private raw-literal enum and collection-element layouts.
    pub raw_literal: [NamedLayout; 6],
    /// Private nested-field and type serde layouts.
    pub datatypes: [NamedLayout; 2],
    /// Actual public Either element used by canonical V1 Avro visitor Vecs.
    pub v1_process: [NamedLayout; 1],
}

/// Read only type layouts. No input is accepted or normalized by this helper.
pub fn constructor_layouts() -> ConstructorLayouts {
    ConstructorLayouts {
        manifest_dtos: super::super::_serde::requested_constructor_layouts(),
        manifest_list_dtos: crate::spec::manifest_list::_serde::requested_constructor_layouts(),
        schema: crate::spec::schema::requested_constructor_layouts(),
        table_metadata_dtos: crate::spec::table_metadata::requested_constructor_layouts(),
        raw_literal: crate::spec::RawLiteral::requested_constructor_layouts(),
        datatypes: crate::spec::datatypes::requested_constructor_layouts(),
        v1_process: [NamedLayout::of::<itertools::Either<apache_avro::Schema, apache_avro::schema::RecordField>>("CanonicalV1AvroVisitor")],
    }
}
