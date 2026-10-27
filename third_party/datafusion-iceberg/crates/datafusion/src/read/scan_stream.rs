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

//! Opt-in execution stream within the original Iceberg DataSourceExec.

use std::alloc::Layout;
use std::any::Any;
use std::fmt::Debug;
use std::sync::Arc;

use datafusion::error::Result;
use datafusion::execution::{SendableRecordBatchStream, TaskContext};
use datafusion::physical_plan::metrics::ExecutionPlanMetricsSet;
use iceberg::scan::ScanMetadataReader;

use super::IcebergDataSource;

/// Replaces only the stock stream constructor on each actual physical open.
///
/// The original DataSourceExec, snapshot, projection, predicate, fetch and its
/// metrics remain the executed plan. An implementation may drive an already
/// admitted source stream; it must not execute a hidden second physical plan.
/// Native original P/W admission, source ownership, registration before queueing
/// and final drain/fences remain the caller's responsibility. Refusal never
/// falls back to the stock FileIO, Parquet reader or another execution route.
/// Do not retain the executing TaskContext in an inspection Session.
pub trait QueryScanStreamFactory: Debug + Send + Sync {
    /// Create a distinct source/metrics owner for this one physical scan build.
    /// The caller reserves original P before all owner/metrics constructors.
    /// Repeat plans and self-join scans must not reuse another scan's metrics.
    fn for_scan(&self) -> Result<Arc<dyn QueryScanStream>>;

    /// The actual schema built for this one source. Native owners can register
    /// this exact Arc in a separately prepaid result-only escrow; equality to
    /// another schema does not transfer its original payment. Default callers
    /// preserve their former factory behavior and receive no new authority.
    fn for_scan_schema(
        &self,
        _schema: &datafusion::arrow::datatypes::SchemaRef,
    ) -> Result<Arc<dyn QueryScanStream>> {
        self.for_scan()
    }
}

/// One physical scan's original funded stream and metrics owner.
/// Its lifetime does not grant source/decoder admission or stop/drain authority.
pub trait QueryScanStream: Debug + Send + Sync {
    /// The same current-Query metrics set exposed by the original DataSourceExec.
    /// The caller prepays its construction and updates only real execution work.
    fn metrics(&self) -> ExecutionPlanMetricsSet;

    /// Before this actual open's native fetch/type-erasure and final schema
    /// adapter Boxes. Layouts come from their real stack/concrete types BEFORE
    /// allocation. A native implementation pays its original P and returns an
    /// immutable owner retained after both wrappers are dropped. None keeps
    /// source-only/default opt-ins unchanged and grants no native P authority.
    fn before_open_wrappers(
        &self,
        _limited: Layout,
        _adapter: Layout,
    ) -> Result<Option<Arc<dyn Any + Send + Sync>>> {
        Ok(None)
    }

    /// Open the original scan using its exact executing task and metrics set.
    ///
    /// The source's schema is already projected. A checked metadata factory, if
    /// selected, has bound this task and its original P before this callback.
    /// A native source must obtain its original W through actual funded source
    /// execution, rather than minting it from the task or a matching pool.
    fn open(
        &self,
        source: &IcebergDataSource,
        partition: usize,
        task: Arc<TaskContext>,
        metrics: &ExecutionPlanMetricsSet,
        metadata_reader: Option<Arc<dyn ScanMetadataReader>>,
    ) -> Result<SendableRecordBatchStream>;
}
