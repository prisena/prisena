//! Fixed policy and reported measurements for an opted-in Worker epoch.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkerMemoryCeilingV1 {
    DeltaDevelopment,
}

impl WorkerMemoryCeilingV1 {
    pub const fn rust_request_limit_bytes(self) -> u64 {
        match self {
            Self::DeltaDevelopment => 64 * 1024 * 1024,
        }
    }

    pub const fn footprint_trigger_bytes(self) -> u64 {
        match self {
            Self::DeltaDevelopment => 96 * 1024 * 1024,
        }
    }

    pub const fn rust_request_soft_limit_bytes(self) -> u64 {
        self.rust_request_limit_bytes() * 3 / 4
    }

    pub const fn sampling_interval_millis(self) -> u64 {
        match self {
            Self::DeltaDevelopment => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkerMemoryLimitSource {
    RustRequests,
    PhysicalFootprint,
}

impl WorkerMemoryLimitSource {
    pub const fn subject(self) -> &'static str {
        match self {
            Self::RustRequests => "rust-requests",
            Self::PhysicalFootprint => "physical-footprint",
        }
    }
}

/// The last memory stop, bound to the exact epoch even after Retry.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerMemoryLimitV1 {
    #[schemars(regex = "crate::SAFE_REFERENCE_PATTERN")]
    pub epoch_reference: String,
    pub source: WorkerMemoryLimitSource,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerMemoryReadingV1 {
    pub rust_request_limit_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rust_request_peak_bytes: Option<u64>,
    pub footprint_trigger_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footprint_peak_bytes: Option<u64>,
}
