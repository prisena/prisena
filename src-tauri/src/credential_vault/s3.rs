//! Load the archive's PSKC records for the exact native S3 operation Binding.

use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use prisena_core::application_settings::{
    CredentialSource, NativeSettings, SettingsSnapshot, SettingsStartup,
};
use prisena_core::connection_registry::{
    ConnectionMutationResponse, PreparedS3CredentialMutation, S3_CREDENTIAL_BINDING_PREFIX,
    parse_s3_credential_expiry,
};
use prisena_core::workspace_root::{
    S3ConnectionBinding, S3CredentialSource, S3StaticCredential, StorageFailure, StorageSessionKey,
};
use prisena_credential_vault::{MAX_PAYLOAD_BYTES, VaultOwner};
use tauri::{AppHandle, Runtime};
use tokio::sync::Mutex as AsyncMutex;
use zeroize::Zeroizing;

use crate::application_settings_runtime::{connections::mutation_error, ready_settings};

use super::binding::{complete_cleanup, managed_binding, sweep_staged, try_remove_unreferenced};
use super::{CredentialVaultState, VaultAccess, safe_error};

pub(crate) const ACCESS_KEY_BYTES: usize = 8 * 1024;
pub(crate) const SECRET_KEY_BYTES: usize = 16 * 1024;
pub(crate) const SESSION_TOKEN_BYTES: usize = 32 * 1024;
pub(crate) const EXPIRY_TEXT_BYTES: usize = 128;
const HEADER_V1: usize = 17;
const HEADER_V2: usize = 29;
const ABSENT_TOKEN: u32 = u32::MAX;
const ABSENT_EXPIRY: u64 = u64::MAX;

struct VaultS3Credentials {
    settings: Weak<AsyncMutex<Option<SettingsStartup>>>,
    vault: Weak<Mutex<VaultAccess>>,
}

impl CredentialVaultState {
    pub(crate) fn s3_credential_source(&self) -> Arc<dyn S3CredentialSource> {
        Arc::new(VaultS3Credentials {
            settings: Arc::downgrade(&self.settings),
            vault: Arc::downgrade(&self.access),
        })
    }

    pub(crate) async fn commit_s3_credential<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        prepared: PreparedS3CredentialMutation,
        credential: NativeS3Credential,
        owner_is_live: impl Fn() -> bool + Send + 'static,
    ) -> Result<(ConnectionMutationResponse, u64), String> {
        self.with_binding_mutation(app, move |access, startup| {
            let settings = ready_settings(startup)?;
            let previous = settings.snapshot().clone();
            let host = access.host.clone();
            let response = save(
                settings,
                access.open()?,
                prepared,
                credential,
                owner_is_live,
                |current| host.reconcile_s3_settings(&previous, current),
            )?;
            Ok((response, settings.snapshot().document_revision()))
        })
        .await?
        .ok_or_else(|| "vaultUnavailable".to_owned())
    }
}

fn save(
    settings: &mut NativeSettings,
    vault: &mut VaultOwner,
    prepared: PreparedS3CredentialMutation,
    credential: NativeS3Credential,
    owner_is_live: impl Fn() -> bool,
    committed: impl FnOnce(&SettingsSnapshot),
) -> Result<ConnectionMutationResponse, String> {
    prepared.ensure_current(settings).map_err(mutation_error)?;
    let binding = prepared.binding_id().to_owned();
    let previous = prepared.previous_vault_binding().map(str::to_owned);
    let _ = sweep_staged(settings, vault, S3_CREDENTIAL_BINDING_PREFIX);
    if !owner_is_live() {
        return Err("connectionOwnerUnavailable".to_owned());
    }
    vault
        .insert(&binding, &credential.encode())
        .map_err(safe_error)?;
    drop(credential);
    if !owner_is_live() {
        try_remove_unreferenced(settings, vault, &binding);
        return Err("connectionOwnerUnavailable".to_owned());
    }
    let outcome = match prepared.commit(settings) {
        Ok(outcome) => outcome,
        Err(error) => {
            try_remove_unreferenced(settings, vault, &binding);
            return Err(mutation_error(error));
        }
    };
    committed(settings.snapshot());
    if let Some(previous) = previous {
        let _ = complete_cleanup(settings, vault, &outcome.connection_id, &previous);
    }
    Ok(outcome)
}

pub(super) fn retry_pending(settings: &mut NativeSettings, vault: &mut VaultOwner) {
    let _ = sweep_staged(settings, vault, S3_CREDENTIAL_BINDING_PREFIX);
    let obligations: Vec<_> = settings
        .snapshot()
        .credential_cleanup_obligations()
        .filter(|(connection, binding)| {
            cleanup_candidate(settings.snapshot(), vault, connection, binding)
        })
        .map(|(connection, binding)| (connection.to_owned(), binding.to_owned()))
        .collect();
    for (connection, binding) in obligations {
        let _ = complete_cleanup(settings, vault, &connection, &binding);
    }
}

fn cleanup_candidate(
    snapshot: &SettingsSnapshot,
    vault: &VaultOwner,
    connection: &str,
    binding: &str,
) -> bool {
    managed_binding(binding, S3_CREDENTIAL_BINDING_PREFIX)
        || snapshot
            .connections()
            .iter()
            .any(|record| record.connection_id == connection && record.access.s3().is_some())
        || vault
            .read(binding)
            .is_ok_and(|payload| payload.is_some_and(|payload| payload.starts_with(b"PSKC")))
}

impl VaultS3Credentials {
    fn with_saved_binding<T>(
        &self,
        key: &StorageSessionKey,
        expected_source: CredentialSource,
        revision: RevisionAccess,
        use_binding: impl FnOnce() -> Result<T, StorageFailure>,
    ) -> Result<T, StorageFailure> {
        let settings = self
            .settings
            .upgrade()
            .ok_or(StorageFailure::CredentialUnavailable)?;
        let mut startup = settings.blocking_lock();
        let settings =
            ready_settings(&mut startup).map_err(|_| StorageFailure::CredentialUnavailable)?;
        if settings.is_commit_indeterminate() {
            return Err(StorageFailure::Revoked);
        }
        let current = S3ConnectionBinding::select(settings.snapshot(), &key.connection_id)
            .map_err(|_| StorageFailure::Revoked)?;
        if current.key.credential_binding != key.credential_binding
            || current.key.trust_epoch != key.trust_epoch
            || current.credential != expected_source
            || (revision == RevisionAccess::Current
                && current.key.connection_revision != key.connection_revision)
        {
            return Err(StorageFailure::Revoked);
        }
        use_binding()
    }
    fn read_static(
        &self,
        key: &StorageSessionKey,
        revision: RevisionAccess,
    ) -> Result<S3StaticCredential, StorageFailure> {
        self.with_saved_binding(key, CredentialSource::VaultStatic {}, revision, || {
            let vault = self
                .vault
                .upgrade()
                .ok_or(StorageFailure::CredentialUnavailable)?;
            let mut access = vault
                .lock()
                .map_err(|_| StorageFailure::CredentialUnavailable)?;
            if access.host.process().remote_settings_authority_revoked() {
                return Err(StorageFailure::Revoked);
            }
            let owner = access
                .open()
                .map_err(|_| StorageFailure::CredentialUnavailable)?;
            let payload = owner
                .read(&key.credential_binding)
                .map_err(|_| StorageFailure::CredentialUnavailable)?
                .ok_or(StorageFailure::CredentialUnavailable)?;
            NativeS3Credential::decode(&payload)?.for_binding(key.credential_binding.clone())
        })
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum RevisionAccess {
    Current,
    OpenedSource,
}

impl S3CredentialSource for VaultS3Credentials {
    fn authorize_anonymous_s3(&self, key: &StorageSessionKey) -> Result<(), StorageFailure> {
        self.with_saved_binding(
            key,
            CredentialSource::Anonymous {},
            RevisionAccess::Current,
            || Ok(()),
        )
    }

    fn read_s3_credentials(
        &self,
        key: &StorageSessionKey,
    ) -> Result<S3StaticCredential, StorageFailure> {
        self.read_static(key, RevisionAccess::Current)
    }

    fn authorize_opened_anonymous_s3(&self, key: &StorageSessionKey) -> Result<(), StorageFailure> {
        self.with_saved_binding(
            key,
            CredentialSource::Anonymous {},
            RevisionAccess::OpenedSource,
            || Ok(()),
        )
    }

    fn read_opened_s3_credentials(
        &self,
        key: &StorageSessionKey,
    ) -> Result<S3StaticCredential, StorageFailure> {
        self.read_static(key, RevisionAccess::OpenedSource)
    }
}

pub(crate) struct NativeS3Credential {
    access_key: Zeroizing<String>,
    secret_key: Zeroizing<String>,
    session_token: Option<Zeroizing<String>>,
    expires_at: Option<Duration>,
}

impl NativeS3Credential {
    pub(crate) fn from_fields(fields: Vec<Zeroizing<String>>) -> Result<Self, String> {
        let [access_key, secret_key, session_token, expiry] =
            <[Zeroizing<String>; 4]>::try_from(fields).map_err(|_| invalid())?;
        let expires_at = if expiry.is_empty() {
            None
        } else {
            let time = parse_s3_credential_expiry(&expiry).ok_or_else(invalid)?;
            let duration = time.duration_since(UNIX_EPOCH).map_err(|_| invalid())?;
            if duration.as_secs() == ABSENT_EXPIRY {
                return Err(invalid());
            }
            Some(duration)
        };
        let result = Self {
            access_key,
            secret_key,
            session_token: (!session_token.is_empty()).then_some(session_token),
            expires_at,
        };
        result.validate().map_err(|_| invalid())?;
        Ok(result)
    }

    fn validate(&self) -> Result<(), StorageFailure> {
        let access = &self.access_key;
        if !(1..=ACCESS_KEY_BYTES).contains(&access.len())
            || !access
                .bytes()
                .all(|byte| byte.is_ascii_graphic() && !matches!(byte, b'/' | b','))
            || !visible(&self.secret_key, SECRET_KEY_BYTES)
            || self.session_token.as_ref().is_some_and(|token| {
                !visible(token, SESSION_TOKEN_BYTES)
                    || !token.bytes().all(|byte| byte.is_ascii_graphic())
            })
        {
            return Err(StorageFailure::CredentialUnavailable);
        }
        Ok(())
    }

    pub(super) fn encode(&self) -> Zeroizing<Vec<u8>> {
        let access = self.access_key.as_bytes();
        let secret = self.secret_key.as_bytes();
        let token = self.session_token.as_ref().map(|token| token.as_bytes());
        let mut payload = Zeroizing::new(Vec::with_capacity(
            HEADER_V2 + access.len() + secret.len() + token.map_or(0, <[u8]>::len),
        ));
        payload.extend_from_slice(b"PSKC\x02");
        payload.extend_from_slice(&(access.len() as u32).to_be_bytes());
        payload.extend_from_slice(&(secret.len() as u32).to_be_bytes());
        payload.extend_from_slice(
            &token
                .map_or(ABSENT_TOKEN, |value| value.len() as u32)
                .to_be_bytes(),
        );
        payload.extend_from_slice(
            &self
                .expires_at
                .map_or(ABSENT_EXPIRY, |value| value.as_secs())
                .to_be_bytes(),
        );
        payload.extend_from_slice(
            &self
                .expires_at
                .map_or(0, |value| value.subsec_nanos())
                .to_be_bytes(),
        );
        payload.extend_from_slice(access);
        payload.extend_from_slice(secret);
        if let Some(token) = token {
            payload.extend_from_slice(token);
        }
        payload
    }

    fn decode(bytes: &[u8]) -> Result<Self, StorageFailure> {
        let invalid = StorageFailure::CredentialUnavailable;
        if bytes.len() > MAX_PAYLOAD_BYTES {
            return Err(invalid);
        }
        let header_size = match bytes.get(..5) {
            Some(b"PSKC\x01") => HEADER_V1,
            Some(b"PSKC\x02") => HEADER_V2,
            _ => return Err(invalid),
        };
        let (header, body) = bytes
            .split_at_checked(header_size)
            .ok_or_else(|| invalid.clone())?;
        let access_len = u32::from_be_bytes(numeric(header, 5)?) as usize;
        let secret_len = u32::from_be_bytes(numeric(header, 9)?) as usize;
        let token_len = match u32::from_be_bytes(numeric(header, 13)?) {
            ABSENT_TOKEN => None,
            len => Some(len as usize),
        };
        let expires_at = if header_size == HEADER_V2 {
            let seconds = u64::from_be_bytes(numeric(header, 17)?);
            let nanos = u32::from_be_bytes(numeric(header, 25)?);
            match (seconds, nanos) {
                (ABSENT_EXPIRY, 0) => None,
                (ABSENT_EXPIRY, _) | (_, 1_000_000_000..) => return Err(invalid),
                _ => Some(Duration::new(seconds, nanos)),
            }
        } else {
            None
        };
        let (access, body) = body
            .split_at_checked(access_len)
            .ok_or_else(|| invalid.clone())?;
        let (secret, token) = body
            .split_at_checked(secret_len)
            .ok_or_else(|| invalid.clone())?;
        if token.len() != token_len.unwrap_or_default() {
            return Err(invalid);
        }
        let fields = Self {
            access_key: text(access)?,
            secret_key: text(secret)?,
            session_token: token_len.map(|_| text(token)).transpose()?,
            expires_at,
        };
        fields.validate()?;
        Ok(fields)
    }

    fn for_binding(self, binding: String) -> Result<S3StaticCredential, StorageFailure> {
        let expiry = self
            .expires_at
            .map(|duration| {
                UNIX_EPOCH
                    .checked_add(duration)
                    .ok_or(StorageFailure::CredentialUnavailable)
            })
            .transpose()?;
        if expiry.is_some_and(|time| SystemTime::now() >= time) {
            return Err(StorageFailure::CredentialExpired);
        }
        S3StaticCredential::new(
            binding,
            self.access_key,
            self.secret_key,
            self.session_token,
        )
        .map(|credential| credential.with_expiry(expiry))
    }
}

fn numeric<const N: usize>(bytes: &[u8], offset: usize) -> Result<[u8; N], StorageFailure> {
    bytes
        .get(offset..offset + N)
        .and_then(|slice| slice.try_into().ok())
        .ok_or(StorageFailure::CredentialUnavailable)
}

fn text(bytes: &[u8]) -> Result<Zeroizing<String>, StorageFailure> {
    std::str::from_utf8(bytes)
        .map(|value| Zeroizing::new(value.to_owned()))
        .map_err(|_| StorageFailure::CredentialUnavailable)
}

fn visible(value: &str, max: usize) -> bool {
    (1..=max).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii() && !byte.is_ascii_control())
}

fn invalid() -> String {
    "s3CredentialInvalid".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_core::application_settings::{
        Addressing, ConnectionEndpoint, S3ConnectionAccess, TransportSecurity,
    };
    use prisena_core::connection_registry::{
        ConnectionMutation, ConnectionMutationRequest, S3CredentialChange,
        apply_connection_mutation,
    };

    fn native_fields(values: [&str; 4]) -> Vec<Zeroizing<String>> {
        values
            .into_iter()
            .map(|value| Zeroizing::new(value.to_owned()))
            .collect()
    }

    #[test]
    fn anonymous_preparation_revalidates_the_exact_committed_revision() {
        let directory = tempfile::tempdir().unwrap();
        let mut startup = Some(NativeSettings::open(directory.path()).unwrap());
        let settings = ready_settings(&mut startup).unwrap();
        let config = S3ConnectionAccess {
            endpoint: ConnectionEndpoint::AwsRegional {
                region: "us-east-1".into(),
            },
            transport: TransportSecurity::HttpsSystemTrust,
            addressing: Addressing::VirtualHostedStyle,
        };
        let saved = apply_connection_mutation(
            settings,
            ConnectionMutationRequest {
                expected_document_revision: 0,
                mutation: ConnectionMutation::CreateS3Connection {
                    display_name: "Unsigned fixture".into(),
                    config: config.clone(),
                    credential: S3CredentialChange::Anonymous,
                },
            },
        )
        .unwrap();
        let key = S3ConnectionBinding::select(settings.snapshot(), &saved.connection_id)
            .unwrap()
            .key;
        let vault = CredentialVaultState::new(
            Some(directory.path()),
            Arc::new(AsyncMutex::new(startup)),
            Default::default(),
        );
        let source = vault.s3_credential_source();
        assert!(source.authorize_anonymous_s3(&key).is_ok());
        let new = {
            let mut startup = vault.settings.blocking_lock();
            let settings = ready_settings(&mut startup).unwrap();
            apply_connection_mutation(
                settings,
                ConnectionMutationRequest {
                    expected_document_revision: saved.registry.document_revision,
                    mutation: ConnectionMutation::UpdateS3Connection {
                        connection_id: saved.connection_id.clone(),
                        expected_connection_revision: key.connection_revision.clone(),
                        display_name: "Changed unsigned fixture".into(),
                        config: S3ConnectionAccess {
                            addressing: Addressing::PathStyle,
                            ..config
                        },
                        credential: S3CredentialChange::KeepCurrent,
                    },
                },
            )
            .unwrap();
            S3ConnectionBinding::select(settings.snapshot(), &saved.connection_id)
                .unwrap()
                .key
        };
        assert_eq!(new.credential_binding, key.credential_binding);
        assert_eq!(
            source.authorize_anonymous_s3(&key),
            Err(StorageFailure::Revoked)
        );
        assert!(source.authorize_opened_anonymous_s3(&key).is_ok());
        assert!(source.authorize_anonymous_s3(&new).is_ok());
        {
            let mut startup = vault.settings.blocking_lock();
            let settings = ready_settings(&mut startup).unwrap();
            apply_connection_mutation(
                settings,
                ConnectionMutationRequest {
                    expected_document_revision: settings.snapshot().document_revision(),
                    mutation: ConnectionMutation::DeleteConnection {
                        connection_id: new.connection_id,
                        expected_connection_revision: new.connection_revision,
                    },
                },
            )
            .unwrap();
        }
        assert_eq!(
            source.authorize_opened_anonymous_s3(&key),
            Err(StorageFailure::Revoked)
        );
    }

    #[test]
    fn resolves_legacy_pskc_and_preserves_the_current_payload_with_expiry() {
        let old = b"PSKC\x01\x00\x00\x00\x03\x00\x00\x00\x06\xff\xff\xff\xffKEYsecret";
        let legacy = NativeS3Credential::decode(old).unwrap();
        assert_eq!(legacy.access_key.len(), 3);
        assert!(legacy.session_token.is_none() && legacy.expires_at.is_none());
        assert!(legacy.for_binding("bound-s3".into()).is_ok());

        let current = NativeS3Credential::from_fields(native_fields([
            "KEY",
            "secret",
            "synthetic-token",
            "2038-01-19T03:14:08.123Z",
        ]))
        .unwrap();
        let payload = current.encode();
        assert!(payload.starts_with(b"PSKC\x02"));
        let read = NativeS3Credential::decode(&payload).unwrap();
        assert_eq!(read.expires_at.unwrap().subsec_nanos(), 123_000_000);
        assert_eq!(read.encode().as_slice(), payload.as_slice());
    }

    #[test]
    fn refuses_expired_or_incomplete_static_credentials() {
        let expired = NativeS3Credential::from_fields(native_fields([
            "KEY",
            "secret",
            "",
            "2020-01-01T00:00:00Z",
        ]))
        .unwrap();
        let payload = expired.encode();
        assert!(matches!(
            expired.for_binding("bound-s3".into()),
            Err(StorageFailure::CredentialExpired)
        ));
        for length in 0..payload.len() {
            assert!(matches!(
                NativeS3Credential::decode(&payload[..length]),
                Err(StorageFailure::CredentialUnavailable)
            ));
        }
        assert!(NativeS3Credential::decode(b"PSHK\x01").is_err());
    }
}
