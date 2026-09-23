//! The selected Application Build Plan, phase-complete receipts and atomic
//! staging for the one default Format Worker package (ADR-0144).
//!
//! Callers submit one [`BuildRequest`] (profile, current supported
//! macOS target and one checked repository-local selection file)
//! to [`FormatBuildWorkspace`]. The module owns the deterministic
//! plan, the closed source manifest, worktree-local cache cohorts, Worker
//! package rendering, atomic active-tree replacement,
//! application assembly, receipts and reports. It mutates no
//! tracked resource and never treats a runtime inventory as a build selector.

mod application;
mod executor;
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
    NativeExecutor,
};
pub use host_graph::{
    ForbiddenDependencyKind, HOST_GRAPH_ROOTS, HOST_GRAPH_TARGETS, HostGraphReport,
    HostGraphResolutionV2, HostGraphViolation, check_host_graph, classify_dependency,
    classify_host_graph,
};
pub use model::{
    APPLICATION_BUILD_PLAN_SCHEMA_V4, APPLICATION_BUILD_RECEIPT_SCHEMA_V4,
    APPLICATION_BUILD_REPORT_SCHEMA_V4, APPLICATION_BUILD_SOURCE_SCHEMA_V2, ApplicationBuildPlanV4,
    ApplicationBuildReceiptV4, ArtifactSizeReportV2, BUILD_SELECTION_SCHEMA_V1,
    BUILD_SELECTION_SCHEMA_V2, BuildArtifactRoleV2, BuildArtifactV2, BuildCacheLayoutV2,
    BuildCacheObservationV2, BuildCacheStateV2, BuildCommandReportV2, BuildExecutionReportV4,
    BuildFailure, BuildFailureCode, BuildInputIdentitiesV4, BuildPhaseV2, BuildProfileV2,
    BuildRequest, BuildResourceUsageV2, BuildSelection, BuildWorkReportV2, BuildWorkStateV2,
    CargoTimingUnitReportV2, CargoUnitReportV2, DEFAULT_BUILD_CONFIG, HOST_GRAPH_REPORT_SCHEMA_V2,
    PlannedApplicationV2, PlannedFrontendContractV2, PlannedFrontendV2, PlannedHostV2,
    PlannedWorkerV2, ReceiptIdentitiesV4, SourceEntryV2, SourceManifestV2,
};
pub use staging::{DevelopmentLaunch, FormatBuildWorkspace};
