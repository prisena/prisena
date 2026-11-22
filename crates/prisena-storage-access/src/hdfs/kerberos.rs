use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use prisena_hdfs_auth::{
    AcquiredTickets, AcquisitionFailure, BoundKeytab, KdcFailure, acquire_nameservice,
    borrow_vault_keytab,
};
use prisena_hdfs_contract::{HdfsAuthenticationV2, HdfsConnectionConfigV2};
use prisena_hdfs_nn::{NameNodeClient, Operation};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use crate::{IoContext, LimitAxis, SignInPermit, StorageFailure, StorageSessionKey, lock};

use super::storage_failure;

const TICKET_LIFETIME: Duration = Duration::from_secs(600);

/// A native Vault read retains the label used to look up the admitted payload.
pub struct HdfsVaultKeytab {
    pub binding_id: String,
    pub payload: Zeroizing<Vec<u8>>,
}

/// Resolve the original Binding through its native Settings and Vault owners.
/// The layer invokes this on its blocking pool and retains no keytab in the session.
pub trait HdfsKeytabSource: Send + Sync + 'static {
    fn read_keytab(
        &self,
        key: &StorageSessionKey,
        configuration: &HdfsConnectionConfigV2,
    ) -> Result<HdfsVaultKeytab, StorageFailure>;
}

pub(super) struct KerberosSession {
    key: StorageSessionKey,
    configuration: Arc<HdfsConnectionConfigV2>,
    credentials: Arc<dyn HdfsKeytabSource>,
    login: tokio::sync::Mutex<()>,
    cached: Mutex<Option<CachedNameNode>>,
    drained: CancellationToken,
}

struct CachedNameNode {
    client: Arc<NameNodeClient>,
    expires_at: i64,
}

impl KerberosSession {
    pub(super) fn new(
        key: StorageSessionKey,
        configuration: &HdfsConnectionConfigV2,
        credentials: Arc<dyn HdfsKeytabSource>,
    ) -> Result<Self, StorageFailure> {
        if !matches!(
            configuration.authentication(),
            HdfsAuthenticationV2::Kerberos { .. }
        ) {
            return Err(StorageFailure::UnsupportedConfiguration);
        }
        Ok(Self {
            key,
            configuration: Arc::new(configuration.clone()),
            credentials,
            login: tokio::sync::Mutex::new(()),
            cached: Mutex::new(None),
            drained: CancellationToken::new(),
        })
    }

    pub(super) async fn client(
        &self,
        io: &IoContext,
        operation: &mut Operation,
        check_permit: Option<&SignInPermit>,
    ) -> Result<Arc<NameNodeClient>, StorageFailure> {
        if io.session_key() != &self.key {
            return Err(StorageFailure::PermissionDenied);
        }
        let mut pinned = io.hdfs_state().kerberos_client.lock().await;
        io.checkpoint()?;
        if let Some(client) = pinned.as_ref() {
            // The NameNode enforces this generation's original expiry even
            // when subsequent operations have acquired newer tickets.
            return Ok(Arc::clone(client));
        }
        let client = self.reusable(io, operation, check_permit).await?;
        *pinned = Some(Arc::clone(&client));
        Ok(client)
    }

    async fn reusable(
        &self,
        io: &IoContext,
        operation: &mut Operation,
        check_permit: Option<&SignInPermit>,
    ) -> Result<Arc<NameNodeClient>, StorageFailure> {
        let _login = self.login.lock().await;
        io.checkpoint()?;
        let expired = {
            let mut cached = lock(&self.cached);
            if self.drained.is_cancelled() {
                return Err(StorageFailure::CredentialUnavailable);
            }
            if let Some(current) = cached.as_ref()
                && now()? < current.expires_at
            {
                return Ok(Arc::clone(&current.client));
            }
            cached.take()
        };
        if let Some(expired) = expired {
            expired.client.drain();
        }
        let sign_in = match check_permit {
            Some(permit) => permit.clone(),
            None => io.sign_in().await?,
        };
        let result = tokio::select! {
            biased;
            _ = self.drained.cancelled() => return Err(StorageFailure::CredentialUnavailable),
            result = self.sign_in(io, operation, &sign_in) => result,
        };
        if matches!(
            result,
            Err(StorageFailure::Unauthorized {
                method_mismatch: false
            })
        ) {
            io.pause_rejected_hdfs_authentication(&sign_in)?;
        }
        let fresh = result?;
        let mut cached = lock(&self.cached);
        if self.drained.is_cancelled() {
            return Err(StorageFailure::CredentialUnavailable);
        }
        let client = Arc::clone(&fresh.client);
        *cached = Some(fresh);
        Ok(client)
    }

    async fn sign_in(
        &self,
        io: &IoContext,
        operation: &mut Operation,
        sign_in: &SignInPermit,
    ) -> Result<CachedNameNode, StorageFailure> {
        let configuration = Arc::clone(&self.configuration);
        let key = self.key.clone();
        let credentials = Arc::clone(&self.credentials);
        let drained = self.drained.clone();
        let lookup_permit = sign_in.clone();
        let record = io
            .run_blocking(move |_| {
                let _lookup_permit = lookup_permit;
                if drained.is_cancelled() {
                    return Err(StorageFailure::CredentialUnavailable);
                }
                credentials.read_keytab(&key, &configuration)
            })
            .await?;
        if self.drained.is_cancelled() {
            return Err(StorageFailure::CredentialUnavailable);
        }
        if record.binding_id != self.key.credential_binding {
            return Err(authentication_failed());
        }
        let HdfsAuthenticationV2::Kerberos {
            client_principal, ..
        } = self.configuration.authentication()
        else {
            return Err(StorageFailure::UnsupportedConfiguration);
        };
        let keytab = borrow_vault_keytab(client_principal, &record.payload)
            .map_err(|_| authentication_failed())?;
        let group = acquire_nameservice(
            &self.configuration,
            &self.key.credential_binding,
            BoundKeytab {
                binding_id: &record.binding_id,
                bytes: keytab.keytab(),
            },
            operation,
            TICKET_LIFETIME,
        )
        .await
        .map_err(acquisition_failure)?;
        io.checkpoint()?;
        let expires_at = group
            .iter()
            .map(|entry| entry.tickets().expires_at())
            .min()
            .ok_or(StorageFailure::UnsupportedConfiguration)?;
        let tickets = group.iter().map(AcquiredTickets::share_tickets).collect();
        let client = NameNodeClient::for_kerberos_nameservice(&self.configuration, tickets)
            .map_err(storage_failure)?;
        Ok(CachedNameNode {
            client: Arc::new(client),
            expires_at,
        })
    }

    pub(super) fn drain(&self) {
        let mut cached = lock(&self.cached);
        self.drained.cancel();
        if let Some(current) = cached.take() {
            current.client.drain();
        }
    }
}

fn now() -> Result<i64, StorageFailure> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| StorageFailure::CredentialExpired)?;
    i64::try_from(elapsed.as_secs()).map_err(|_| StorageFailure::CredentialExpired)
}

fn authentication_failed() -> StorageFailure {
    StorageFailure::Unauthorized {
        method_mismatch: false,
    }
}

fn acquisition_failure(error: AcquisitionFailure) -> StorageFailure {
    match error {
        AcquisitionFailure::Configuration
        | AcquisitionFailure::Kdc(
            KdcFailure::Policy | KdcFailure::ServiceUnknown | KdcFailure::Encryption,
        ) => StorageFailure::UnsupportedConfiguration,
        AcquisitionFailure::CredentialBinding
        | AcquisitionFailure::Keytab(_)
        | AcquisitionFailure::Kdc(KdcFailure::ClientRejected) => authentication_failed(),
        AcquisitionFailure::Operation(reason) => storage_failure(reason),
        AcquisitionFailure::Kdc(KdcFailure::Clock) => StorageFailure::CredentialExpired,
        AcquisitionFailure::Kdc(KdcFailure::Canceled) => StorageFailure::Canceled,
        AcquisitionFailure::Kdc(KdcFailure::Deadline) => StorageFailure::Deadline,
        AcquisitionFailure::Kdc(KdcFailure::Limit) => {
            StorageFailure::Limit(LimitAxis::ProtocolInput)
        }
        AcquisitionFailure::Kdc(KdcFailure::Transport) => StorageFailure::EndpointUnavailable,
        AcquisitionFailure::Kdc(KdcFailure::KdcRejected | KdcFailure::Protocol) => {
            StorageFailure::Protocol
        }
    }
}
