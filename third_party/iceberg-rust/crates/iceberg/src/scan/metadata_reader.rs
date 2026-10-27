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

//! Scan-local metadata injection. The default raw-reader path remains unchanged.

use std::fmt::Debug;
use std::sync::Arc;

use async_trait::async_trait;

use crate::Result;
use crate::spec::{Manifest, ManifestFile, ManifestList, SnapshotRef, TableMetadataRef};

/// An explicitly injected reader for one scan's current execution resources.
///
/// Both methods bypass the Table's raw FileIO/object cache. An unknown or
/// missing member must fail; no default/fallback reader exists on this trait.
/// The implementation owns immutable source/occurrence identity, original prior
/// funding, cancellation and actual task drain. Returned bare manifest/entry
/// clones and errors do not automatically retain that ownership. A native
/// caller must cover their actual last Drop separately and avoid runtime/cache
/// ownership cycles. This interface is a source seam, not native admission.
#[async_trait]
pub trait ScanMetadataReader: Debug + Send + Sync {
    /// Read this exact selected Snapshot's manifest list.
    async fn manifest_list(
        &self,
        snapshot: &SnapshotRef,
        table_metadata: &TableMetadataRef,
    ) -> Result<Arc<ManifestList>>;

    /// Read and normalize under this exact parent occurrence's inheritance.
    async fn manifest(&self, parent: &ManifestFile) -> Result<Arc<Manifest>>;
}

/// Captured metadata access for one inline plan on the caller's existing task.
/// The caller prepays clones/planning/errors and preserves all alias/source
/// owners. This trait performs no runtime scheduling and has no raw fallback.
pub trait InlineScanMetadataReader: Debug + Send + Sync {
    /// Check the same current execution before each borrowed planning unit.
    fn check_live(&self) -> Result<()>;
    /// Return only this exact selected captured Snapshot's list.
    fn manifest_list_now(
        &self,
        snapshot: &SnapshotRef,
        metadata: &TableMetadataRef,
    ) -> Result<Arc<ManifestList>>;
    /// Return normalization under this exact actual parent occurrence.
    fn manifest_now(&self, parent: &ManifestFile) -> Result<Arc<Manifest>>;
}
