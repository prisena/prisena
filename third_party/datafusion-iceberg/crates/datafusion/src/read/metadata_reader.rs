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

//! A current-execution factory for the opt-in checked metadata route.

use std::fmt::Debug;
use std::sync::Arc;

use datafusion::error::Result;
use datafusion::execution::TaskContext;
use iceberg::scan::ScanMetadataReader;

/// Mints a scan reader on the actual DataSource execution TaskContext.
///
/// A native implementation must check its original current Query pool/runtime/
/// frozen settings, prepay construction, and retain original source/alias/error
/// owners. This callback adds no native resource or source authority by itself.
/// It runs on every physical open, including repeat scans, before metadata work;
/// refusal has no stock FileIO/Apache-reader fallback. Avoid strong cycles back
/// to the runtime/provider. The caller still joins actual queued/running work.
pub trait QueryMetadataReaderFactory: Debug + Send + Sync {
    /// Bind a reader to this exact executing task and its original funding.
    fn for_task(&self, task: &Arc<TaskContext>) -> Result<Arc<dyn ScanMetadataReader>>;
}
