//! Exact native credential settings for one FTPS Connection Revision.

use super::*;

pub const FTPS_CREDENTIAL_BINDING_PREFIX: &str = "ftps-static.";

pub(super) fn require_connection(record: &ConnectionRecord) -> Result<(), ConnectionMutationError> {
    if cfg!(feature = "ftps") && matches!(record.access, ConnectionAccess::Ftps(_)) {
        Ok(())
    } else {
        Err(ConnectionMutationError::UnsupportedProtocol)
    }
}

#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FtpsConnectionCheckScope {
    LocalConstructionOnly,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FtpsConnectionCheck {
    #[schemars(regex = "REGISTRY_ID_PATTERN")]
    pub connection_id: String,
    pub connection_revision: String,
    pub scope: FtpsConnectionCheckScope,
    pub credential_readable: bool,
}

pub fn prepare_ftps_credential_mutation(
    settings: &NativeSettings,
    request: ConnectionMutationRequest,
) -> Result<PreparedFtpsCredentialMutation, ConnectionMutationError> {
    use ConnectionMutationError as Error;
    if !cfg!(feature = "ftps") {
        return Err(Error::UnsupportedProtocol);
    }
    let snapshot = settings.snapshot();
    let expected_document_revision = request.expected_document_revision;
    ensure_document_revision(snapshot, expected_document_revision)?;
    let (previous, display_name, config) = match request.mutation {
        ConnectionMutation::CreateFtpsConnection {
            display_name,
            config,
        } => (None, display_name, config),
        ConnectionMutation::UpdateFtpsConnection {
            connection_id,
            expected_connection_revision,
            display_name,
            config,
        } => {
            let saved = snapshot
                .connections()
                .iter()
                .find(|row| row.connection_id == connection_id)
                .ok_or(Error::UnknownConnection)?;
            ensure_connection_revision(saved, &expected_connection_revision)?;
            require_connection(saved)?;
            (Some(saved), display_name, config)
        }
        _ => return Err(Error::UnsupportedProtocol),
    };
    let binding_id = native_identity(FTPS_CREDENTIAL_BINDING_PREFIX.trim_end_matches('.'))?;
    let credential_binding = CredentialBinding {
        binding_id: binding_id.clone(),
        source: CredentialSource::VaultStatic {},
    };
    let access = ConnectionAccess::Ftps(config.clone());
    let (connection_id, mutation) = match previous {
        Some(saved) => (
            saved.connection_id.clone(),
            SettingsMutation::ReplaceConnectionAccess {
                connection_id: saved.connection_id.clone(),
                expected_connection_revision: saved.connection_revision.clone(),
                connection_revision: native_identity("revision")?,
                display_name: Some(display_name),
                access,
                credential_binding,
            },
        ),
        None => create_connection_mutation(snapshot, display_name, access, credential_binding)?,
    };
    let prepared = PreparedFtpsCredentialMutation {
        expected_document_revision,
        connection_id,
        previous: previous.map(|row| {
            (
                row.connection_revision.clone(),
                row.credential_binding.clone(),
            )
        }),
        binding_id,
        input: config,
        mutation,
    };
    prepared.ensure_current(settings)?;
    Ok(prepared)
}

/// The leaf decisions that stop a connection before `USER`/`PASS`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FtpsCertificateObservationKind {
    /// No certificate is trusted for this endpoint yet.
    FirstContact,
    /// The server presented another certificate than the trusted one; a
    /// renewal of the same name is a change too.
    Changed,
}

/// The facts the WebView may show; the reference is opaque and native-minted.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FtpsCertificateObservationProjection {
    #[schemars(regex(pattern = r"^ftps-certificate-observation-[0-9a-f]{32}$"))]
    pub observation_id: String,
    pub kind: FtpsCertificateObservationKind,
    #[schemars(length(min = 1, max = 253))]
    pub host: String,
    #[schemars(range(min = 1, max = 65535))]
    pub port: u16,
    pub mode: FtpsModeV1,
    #[schemars(regex(pattern = r"^([0-9A-F]{2}:){31}[0-9A-F]{2}$"))]
    pub fingerprint: String,
    pub facts: FtpsCertificateFactsV1,
    /// The trust epoch of the Binding that observed it (0: nothing trusted).
    #[schemars(range(min = 0, max = 9007199254740991u64))]
    pub trust_epoch: u64,
    #[schemars(range(min = 0, max = 9007199254740991u64))]
    pub observed_at_unix_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FtpsTrustView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trusted: Option<FtpsCertificateTrustV1>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<FtpsCertificateObservationProjection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_match_unix_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FtpsTrustChanged {}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FtpsCertificateRequest {
    #[schemars(regex = "REGISTRY_ID_PATTERN")]
    pub connection_id: String,
    #[schemars(regex(pattern = r"^ftps-certificate-observation-[0-9a-f]{32}$"))]
    pub observation_id: String,
    pub expected_document_revision: u64,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum FtpsCertificateActionResponse {
    Canceled,
    #[serde(rename_all = "camelCase")]
    Applied {
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        connection_id: String,
        document_revision: u64,
    },
}
