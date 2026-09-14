//! Deterministic Format Build Plans, receipts, and selected staging.
//!
//! Callers submit one complete [`BuildRequest`] to [`FormatBuildWorkspace`].
//! The module owns selection parsing, dependency closure, source identities,
//! cache roles, staging, and verification. It never mutates tracked resources
//! or treats a runtime inventory as a build selector.

mod catalog;
mod model;
mod plan;
mod source_manifest;
mod staging;

pub mod cli;

pub use model::{
    BuildArtifactV1, BuildCacheLayoutV1, BuildCacheObservationV1, BuildCacheStateV1,
    BuildCommandReportV1, BuildEnvironmentEntryV1, BuildExecutionReportV1, BuildFailure,
    BuildFailureCode, BuildHelperV1, BuildInputIdentitiesV1, BuildModeV1, BuildPlanV1,
    BuildProfileV1, BuildReceiptV1, BuildRequest, BuildResourceUsageV1, BuildSelection,
    BuildWorkReasonV1, BuildWorkReportV1, BuildWorkStateV1, CargoTimingUnitReportV1,
    CargoUnitReportV1, FormatBuildSourceManifestV1, FormatSourceEntryV1, PlannedWorkerGroupV1,
    RequestedFormatSelection, ResolutionReasonV1, ResolvedBuildGroupV1,
};
pub use staging::FormatBuildWorkspace;
