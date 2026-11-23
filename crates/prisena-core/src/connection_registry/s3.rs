//! Prepare saved S3 settings and their exact native Vault Binding.

use super::{
    ConnectionAccess, ConnectionMutation, ConnectionMutationError, ConnectionMutationRequest,
    ConnectionRecord, CredentialBinding, CredentialSource, NativeSettings,
    PreparedS3CredentialMutation, S3CredentialChange, SettingsMutation, SettingsSnapshot,
    anonymous_binding, create_connection_mutation, ensure_connection_revision,
    ensure_document_revision, native_identity,
};

/// Newly written S3 credential rows use a namespace for staged cleanup.
pub const S3_CREDENTIAL_BINDING_PREFIX: &str = "s3-static.";

/// Parse the optional absolute expiry returned by the native credential sheet.
pub fn parse_s3_credential_expiry(text: &str) -> Option<std::time::SystemTime> {
    let parsed = chrono::DateTime::parse_from_rfc3339(text).ok()?;
    if parsed.timestamp_subsec_nanos() >= 1_000_000_000 {
        return None;
    }
    Some(std::time::SystemTime::from(parsed.to_utc()))
}

pub fn prepare_s3_credential_mutation(
    settings: &NativeSettings,
    request: ConnectionMutationRequest,
) -> Result<PreparedS3CredentialMutation, ConnectionMutationError> {
    let prepared = plan_connection(
        settings.snapshot(),
        request.expected_document_revision,
        request.mutation,
        true,
    )?;
    prepared.ensure_current(settings)?;
    Ok(prepared)
}

pub(super) fn require_connection(record: &ConnectionRecord) -> Result<(), ConnectionMutationError> {
    if cfg!(feature = "s3") && matches!(&record.access, ConnectionAccess::S3(_)) {
        Ok(())
    } else {
        Err(ConnectionMutationError::UnsupportedProtocol)
    }
}

pub(super) fn plan_connection(
    snapshot: &SettingsSnapshot,
    expected_document_revision: u64,
    mutation: ConnectionMutation,
    native_entry: bool,
) -> Result<PreparedS3CredentialMutation, ConnectionMutationError> {
    use ConnectionMutationError as Error;
    if !cfg!(feature = "s3") {
        return Err(Error::UnsupportedProtocol);
    }
    ensure_document_revision(snapshot, expected_document_revision)?;
    let (previous, display_name, config, credential) = match mutation {
        ConnectionMutation::CreateS3Connection {
            display_name,
            config,
            credential,
        } => (None, display_name, config, credential),
        ConnectionMutation::UpdateS3Connection {
            connection_id,
            expected_connection_revision,
            display_name,
            config,
            credential,
        } => {
            let current = snapshot
                .connections()
                .iter()
                .find(|record| record.connection_id == connection_id)
                .ok_or(Error::UnknownConnection)?;
            ensure_connection_revision(current, &expected_connection_revision)?;
            require_connection(current)?;
            (Some(current), display_name, config, credential)
        }
        _ => return Err(Error::UnsupportedProtocol),
    };
    if native_entry != (credential == S3CredentialChange::VaultStatic) {
        return Err(Error::UnsupportedProtocol);
    }
    let binding = match (credential, previous) {
        (S3CredentialChange::KeepCurrent, Some(current)) => current.credential_binding.clone(),
        (S3CredentialChange::KeepCurrent, None) => return Err(Error::UnsupportedProtocol),
        (S3CredentialChange::Anonymous, Some(current))
            if matches!(
                current.credential_binding.source,
                CredentialSource::Anonymous {}
            ) =>
        {
            current.credential_binding.clone()
        }
        (S3CredentialChange::Anonymous, _) => anonymous_binding()?,
        (S3CredentialChange::VaultStatic, _) => CredentialBinding {
            binding_id: native_identity(S3_CREDENTIAL_BINDING_PREFIX.trim_end_matches('.'))?,
            source: CredentialSource::VaultStatic {},
        },
    };
    let binding_id = binding.binding_id.clone();
    let access = ConnectionAccess::S3(config);
    let (connection_id, mutation) = if let Some(current) = previous {
        let id = current.connection_id.clone();
        let mutation = if current.access == access && current.credential_binding == binding {
            SettingsMutation::UpdateConnectionPresentation {
                connection_id: id.clone(),
                display_name,
                presentation_order: current.presentation_order,
            }
        } else {
            SettingsMutation::ReplaceConnectionAccess {
                connection_id: id.clone(),
                expected_connection_revision: current.connection_revision.clone(),
                connection_revision: native_identity("revision")?,
                display_name: Some(display_name),
                access,
                credential_binding: binding,
            }
        };
        (id, mutation)
    } else {
        create_connection_mutation(snapshot, display_name, access, binding)?
    };
    Ok(PreparedS3CredentialMutation {
        expected_document_revision,
        connection_id,
        previous: previous.map(|record| {
            (
                record.connection_revision.clone(),
                record.credential_binding.clone(),
            )
        }),
        input: (),
        binding_id,
        mutation,
    })
}
