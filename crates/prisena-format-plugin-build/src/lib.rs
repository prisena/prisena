//! The fixed Application Build Plan, phase-complete receipts and atomic
//! staging for the one default Format Worker package (ADR-0144).
//!
//! Callers submit one [`BuildRequest`] (profile plus the current supported
//! macOS target) to [`FormatBuildWorkspace`]. The module owns the deterministic
//! plan, the closed source manifest, worktree-local cache cohorts, Worker
//! package rendering, helper preparation, atomic active-tree replacement,
//! application assembly, receipts and reports. It selects nothing, mutates no
//! tracked resource and never treats a runtime inventory as a build selector.

mod application;
mod executor;
mod helpers;
mod host_graph;
mod identity;
mod model;
mod plan;
mod recognizers;
mod source_manifest;
mod staging;
mod tree;
mod worker;

pub mod cli;

pub use executor::{
    AdmissionRequest, BuildExecutor, BuildTrace, BunScriptRequest, CargoBuildRequest, DevServer,
    HelperRequest, NativeExecutor,
};
pub use host_graph::{
    ForbiddenDependencyKind, HOST_GRAPH_ROOTS, HOST_GRAPH_TARGETS, HostGraphReport,
    HostGraphResolutionV2, HostGraphViolation, check_host_graph, classify_dependency,
    classify_host_graph,
};
pub use model::{
    APPLICATION_BUILD_PLAN_SCHEMA_V2, APPLICATION_BUILD_RECEIPT_SCHEMA_V2,
    APPLICATION_BUILD_REPORT_SCHEMA_V2, APPLICATION_BUILD_SOURCE_SCHEMA_V2, ApplicationBuildPlanV2,
    ApplicationBuildReceiptV2, ArtifactSizeReportV2, BuildArtifactRoleV2, BuildArtifactV2,
    BuildCacheLayoutV2, BuildCacheObservationV2, BuildCacheStateV2, BuildCommandReportV2,
    BuildExecutionReportV2, BuildFailure, BuildFailureCode, BuildInputIdentitiesV2, BuildPhaseV2,
    BuildProfileV2, BuildRequest, BuildResourceUsageV2, BuildWorkReportV2, BuildWorkStateV2,
    CargoTimingUnitReportV2, CargoUnitReportV2, HOST_GRAPH_REPORT_SCHEMA_V2, PlannedApplicationV2,
    PlannedFrontendContractV2, PlannedFrontendV2, PlannedHelperV2, PlannedHostV2, PlannedWorkerV2,
    ReceiptIdentitiesV2, SourceEntryV2, SourceManifestV2,
};
pub use staging::{DevelopmentLaunch, FormatBuildWorkspace};
