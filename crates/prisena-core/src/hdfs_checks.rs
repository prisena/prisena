//! Safe Check projections for the HDFS Connections and Mounts UI.

use prisena_storage_access::{
    AuthenticationMethod, DataNodeCipher, LimitAxis, NegotiatedProtection, Protection,
    StorageFailure,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdfsConnectionCheckRequest {
    #[schemars(regex = "crate::host_api::WIRE_ID_PATTERN")]
    pub check_id: String,
    #[schemars(length(min = 1, max = 128))]
    pub connection_id: String,
    #[schemars(length(min = 1, max = 128))]
    pub connection_revision: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdfsRootCheckRequest {
    #[schemars(regex = "crate::host_api::WIRE_ID_PATTERN")]
    pub check_id: String,
    #[schemars(length(min = 1, max = 128))]
    pub mount_id: String,
    #[schemars(length(min = 1, max = 128))]
    pub connection_id: String,
    #[schemars(length(min = 1, max = 128))]
    pub connection_revision: String,
    #[schemars(length(min = 1, max = 4096))]
    pub absolute_path: String,
    pub expected_document_revision: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenHdfsMountedRootRequest {
    #[schemars(length(min = 1, max = 128))]
    pub mount_id: String,
    pub expected_document_revision: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdfsCheckCancelRequest {
    #[schemars(regex = "crate::host_api::WIRE_ID_PATTERN")]
    pub check_id: String,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdfsCheckCancelResponse {
    pub canceled: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdfsConnectionCheckResponse {
    pub connection_id: String,
    pub connection_revision: String,
    pub outcome: HdfsCheckOutcome,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdfsRootCheckResponse {
    pub mount_id: String,
    pub connection_id: String,
    pub connection_revision: String,
    pub absolute_path: String,
    pub document_revision: u64,
    pub outcome: HdfsCheckOutcome,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum HdfsCheckOutcome {
    Verified {
        protection: HdfsProtectionFacts,
    },
    Refused {
        reason: HdfsCheckFailure,
        #[serde(skip_serializing_if = "Option::is_none")]
        protection: Option<HdfsProtectionFacts>,
    },
}

impl HdfsCheckOutcome {
    pub fn verified(protection: NegotiatedProtection) -> Self {
        Self::Verified {
            protection: protection.into(),
        }
    }

    pub fn refused(reason: HdfsCheckFailure) -> Self {
        Self::Refused {
            reason,
            protection: None,
        }
    }

    pub fn from_storage(error: StorageFailure) -> Self {
        match error {
            StorageFailure::ProtectionInsufficient(protection) => Self::Refused {
                reason: HdfsCheckFailure::ProtectionInsufficient,
                protection: protection.map(HdfsProtectionFacts::from),
            },
            other => Self::refused(match other {
                StorageFailure::Canceled => HdfsCheckFailure::Canceled,
                StorageFailure::Deadline => HdfsCheckFailure::Deadline,
                StorageFailure::EndpointUnavailable => HdfsCheckFailure::EndpointUnavailable,
                StorageFailure::CredentialUnavailable => HdfsCheckFailure::CredentialUnavailable,
                StorageFailure::PermissionDenied => HdfsCheckFailure::PermissionDenied,
                StorageFailure::Unauthorized {
                    method_mismatch: true,
                } => HdfsCheckFailure::AuthenticationMethod,
                StorageFailure::Unauthorized {
                    method_mismatch: false,
                } => HdfsCheckFailure::Unauthorized,
                StorageFailure::NotFound => HdfsCheckFailure::NotFound,
                StorageFailure::NotDirectory => HdfsCheckFailure::NotDirectory,
                StorageFailure::Limit(LimitAxis::SignInAttempts) | StorageFailure::Throttled => {
                    HdfsCheckFailure::CheckRateLimit
                }
                StorageFailure::Limit(_) => HdfsCheckFailure::Limit,
                StorageFailure::UnsupportedConfiguration
                | StorageFailure::UnsupportedDataProtection
                | StorageFailure::UnsupportedSource(_) => HdfsCheckFailure::Unsupported,
                StorageFailure::Revoked
                | StorageFailure::TrustChanged
                | StorageFailure::SourceChanged => HdfsCheckFailure::SettingsChanged,
                StorageFailure::Protocol => HdfsCheckFailure::Protocol,
                _ => HdfsCheckFailure::Unavailable,
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HdfsCheckFailure {
    Canceled,
    Deadline,
    EndpointUnavailable,
    CredentialUnavailable,
    PermissionDenied,
    AuthenticationMethod,
    Unauthorized,
    NotFound,
    NotDirectory,
    CheckRateLimit,
    Limit,
    ProtectionInsufficient,
    Unsupported,
    SettingsChanged,
    Protocol,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdfsProtectionFacts {
    pub authentication: HdfsAuthenticationMethod,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 3, max = 261))]
    pub responding_name_node: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_principal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket_encryption_type: Option<u16>,
    pub name_node: HdfsLinkProtection,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_node: Option<HdfsLinkProtection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_node_cipher: Option<HdfsDataCipher>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HdfsAuthenticationMethod {
    Simple,
    Kerberos,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HdfsLinkProtection {
    None,
    Authentication,
    Integrity,
    Privacy,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HdfsDataCipher {
    TripleDes,
    AesCtr,
}

impl From<NegotiatedProtection> for HdfsProtectionFacts {
    fn from(protection: NegotiatedProtection) -> Self {
        Self {
            authentication: match protection.authentication {
                AuthenticationMethod::Simple => HdfsAuthenticationMethod::Simple,
                AuthenticationMethod::Kerberos => HdfsAuthenticationMethod::Kerberos,
            },
            responding_name_node: protection.responding_name_node,
            service_principal: protection.service_principal,
            ticket_encryption_type: protection.ticket_encryption_type,
            name_node: protection.name_node.into(),
            data_node: protection.data_node.map(HdfsLinkProtection::from),
            data_node_cipher: protection.data_node_cipher.map(|cipher| match cipher {
                DataNodeCipher::TripleDes => HdfsDataCipher::TripleDes,
                DataNodeCipher::AesCtr => HdfsDataCipher::AesCtr,
            }),
        }
    }
}

impl From<Protection> for HdfsLinkProtection {
    fn from(protection: Protection) -> Self {
        match protection {
            Protection::None => Self::None,
            Protection::Authentication => Self::Authentication,
            Protection::Integrity => Self::Integrity,
            Protection::Privacy => Self::Privacy,
        }
    }
}
