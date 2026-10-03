//! What one adapter contributes to the operation catalog it describes and
//! serves: its Functions, operations and Query profiles. The Worker validates
//! a contribution before it is described or served.

use prisena_format_plugin_contract::{
    InspectionTargetKindV1, OperationClassV1, OperationDeclarationV1, Sha256Digest,
};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PrivateProfileKind {
    SettingsSchema,
    Evidence,
    Editor,
}

/// One Query profile an engine-backed operation names.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivateProfileDeclaration {
    pub profile_id: String,
    pub kind: PrivateProfileKind,
    pub sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationProfiles {
    pub settings_profile_id: Option<String>,
    pub evidence_profile_ids: Vec<String>,
    pub editor_profile_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterFunctionDeclaration {
    pub function_id: String,
}

/// The fixed result ceiling an operation declares. A Query's complete Run
/// result is bounded by its Job's frozen `resultPayloadMib`, so its
/// declaration is the contract maximum and that policy governs (ADR-0142).
/// Every other operation keeps its own fixed 2 MiB bound.
pub fn declared_response_bytes(class: OperationClassV1) -> u32 {
    if class == OperationClassV1::EngineExecution {
        prisena_format_plugin_contract::MAX_OPERATION_PRIVATE_PAYLOAD_BYTES
    } else {
        2 * 1024 * 1024
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterOperationDeclaration {
    pub operation: OperationDeclarationV1,
    pub accepted_target_kinds: Vec<InspectionTargetKindV1>,
    pub profiles: OperationProfiles,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterContribution {
    pub adapter_id: String,
    pub format_id: String,
    pub inspection_target_kinds: Vec<InspectionTargetKindV1>,
    pub functions: Vec<AdapterFunctionDeclaration>,
    pub profiles: Vec<PrivateProfileDeclaration>,
    pub operations: Vec<AdapterOperationDeclaration>,
}
