use core::fmt;
use std::net::SocketAddr;
use std::time::{Duration, SystemTime};

use krb5::stock::{self, CheckedTime, Failure as KdcFailure, KdcIo, KeytabKey, Tickets};
use prisena_hdfs_contract::{Endpoint, HdfsAuthenticationV2, HdfsConnectionConfigV2, Principal};
use prisena_hdfs_nn::{Failure as OperationFailure, LimitReason, Operation};
use tokio::sync::Mutex;
use tokio::time;

use crate::{AuthFailure, current_keytab};

#[cfg(test)]
mod tests;

const KDC_ATTEMPT_WINDOW: Duration = Duration::from_secs(5);
// Shared by the saved registry identity and the Vault record key.
const MAX_BINDING_BYTES: usize = 128;

/// The Host's borrowed Vault record, labeled by the Binding used to read it.
pub struct BoundKeytab<'a> {
    pub binding_id: &'a str,
    pub bytes: &'a [u8],
}

/// The original Binding and the tickets acquired for its exact Connection.
pub struct AcquiredTickets {
    binding_id: String,
    tickets: Tickets,
}

impl AcquiredTickets {
    pub fn binding_id(&self) -> &str {
        &self.binding_id
    }

    pub fn tickets(&self) -> &Tickets {
        &self.tickets
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcquisitionFailure {
    Configuration,
    CredentialBinding,
    Keytab(AuthFailure),
    Operation(OperationFailure),
    Kdc(KdcFailure),
}

impl fmt::Display for AcquisitionFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Configuration => {
                formatter.write_str("HDFS login requires one configured Kerberos NameNode")
            }
            Self::CredentialBinding => {
                formatter.write_str("HDFS keytab does not match the original Credential Binding")
            }
            Self::Keytab(error) => error.fmt(formatter),
            Self::Operation(error) => error.fmt(formatter),
            Self::Kdc(error) => error.fmt(formatter),
        }
    }
}

impl core::error::Error for AcquisitionFailure {}

/// Sign in with the configured client, service and KDCs under one original
/// Host operation. The Host supplies the verified Connection and its Vault
/// record. The result owns opaque tickets and the original Binding ID.
pub async fn acquire(
    config: &HdfsConnectionConfigV2,
    binding_id: &str,
    keytab: BoundKeytab<'_>,
    operation: &mut Operation,
    lifetime: Duration,
) -> Result<AcquiredTickets, AcquisitionFailure> {
    if binding_id.is_empty()
        || binding_id.len() > MAX_BINDING_BYTES
        || binding_id != keytab.binding_id
    {
        return Err(AcquisitionFailure::CredentialBinding);
    }
    let (
        HdfsAuthenticationV2::Kerberos {
            client_principal,
            kdc_endpoints,
        },
        [node],
    ) = (config.authentication(), config.name_nodes())
    else {
        return Err(AcquisitionFailure::Configuration);
    };
    let service_principal = node
        .service_principal()
        .ok_or(AcquisitionFailure::Configuration)?;
    operation
        .checkpoint()
        .map_err(AcquisitionFailure::Operation)?;
    let admitted =
        current_keytab(client_principal, keytab.bytes).map_err(AcquisitionFailure::Keytab)?;
    let keys: Vec<_> = admitted
        .keys
        .iter()
        .flatten()
        .map(|key| KeytabKey {
            enctype: key.enctype,
            bytes: key.bytes,
        })
        .collect();
    let provider_client = provider_principal(1, client_principal);
    let provider_service = provider_principal(2, service_principal);
    let io = TcpKdc {
        endpoints: kdc_endpoints,
        state: Mutex::new(KdcOperation {
            operation,
            failure: None,
        }),
    };
    let tickets = stock::acquire(
        &io,
        &provider_client,
        &provider_service,
        admitted.confirmation.current_kvno,
        &keys,
        lifetime,
    )
    .await
    .map_err(|failure| {
        io.state.into_inner().failure.map_or(
            AcquisitionFailure::Kdc(failure),
            AcquisitionFailure::Operation,
        )
    })?;
    Ok(AcquiredTickets {
        binding_id: binding_id.to_owned(),
        tickets,
    })
}

fn provider_principal(name_type: i32, principal: &Principal) -> krb5::Principal {
    krb5::Principal::new(name_type, principal.components(), principal.realm())
}

struct KdcOperation<'a> {
    operation: &'a mut Operation,
    failure: Option<OperationFailure>,
}

impl KdcOperation<'_> {
    fn refuse(&mut self, reason: OperationFailure) -> KdcFailure {
        self.failure = Some(reason);
        match reason {
            OperationFailure::Canceled => KdcFailure::Canceled,
            OperationFailure::Deadline => KdcFailure::Deadline,
            OperationFailure::Limit(_) | OperationFailure::Allocation => KdcFailure::Limit,
            error if error.is_transport_failure() => KdcFailure::Transport,
            _ => KdcFailure::Protocol,
        }
    }
}

struct TcpKdc<'a> {
    endpoints: &'a [Endpoint],
    state: Mutex<KdcOperation<'a>>,
}

impl KdcIo for TcpKdc<'_> {
    fn checkpoint(&self) -> Result<CheckedTime, KdcFailure> {
        let mut state = self.state.try_lock().map_err(|_| KdcFailure::Policy)?;
        state
            .operation
            .checkpoint()
            .map_err(|reason| state.refuse(reason))?;
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(|_| KdcFailure::Clock)?;
        let seconds = i64::try_from(now.as_secs()).map_err(|_| KdcFailure::Clock)?;
        CheckedTime::new(seconds, now.subsec_micros()).map_err(|_| KdcFailure::Clock)
    }

    async fn exchange(
        &self,
        request: &[u8],
        max_reply_bytes: usize,
    ) -> Result<Vec<u8>, KdcFailure> {
        let mut state = self.state.lock().await;
        exchange_ordered(state.operation, self.endpoints, request, max_reply_bytes)
            .await
            .map_err(|reason| state.refuse(reason))
    }
}

async fn exchange_ordered(
    operation: &mut Operation,
    endpoints: &[Endpoint],
    request: &[u8],
    max_reply_bytes: usize,
) -> Result<Vec<u8>, OperationFailure> {
    if request.is_empty() || request.len() > stock::MAX_MESSAGE_BYTES {
        return Err(OperationFailure::Limit(LimitReason::ProtocolInput));
    }
    let prefix = (request.len() as u32).to_be_bytes();
    operation.begin_kdc_exchange()?;
    let mut failure = OperationFailure::Connect;
    for endpoint in endpoints {
        let addresses = match operation.freeze_endpoint(endpoint).await {
            Ok(addresses) => addresses,
            Err(error) if error.is_transport_failure() => {
                failure = error;
                continue;
            }
            Err(error) => return Err(error),
        };
        for address in addresses {
            let exchange = exchange_address(operation, address, &prefix, request, max_reply_bytes);
            match time::timeout(KDC_ATTEMPT_WINDOW, exchange).await {
                Ok(Ok(reply)) => return Ok(reply),
                Ok(Err(error)) if error.is_transport_failure() => failure = error,
                Ok(Err(error)) => return Err(error),
                Err(_) => {
                    operation.checkpoint_request()?;
                    failure = OperationFailure::Io;
                }
            }
        }
    }
    Err(failure)
}

async fn exchange_address(
    operation: &mut Operation,
    address: SocketAddr,
    prefix: &[u8; 4],
    request: &[u8],
    max_reply_bytes: usize,
) -> Result<Vec<u8>, OperationFailure> {
    operation.check_wire_bytes(prefix.len() + request.len())?;
    let stream = operation.connect(address).await?;
    operation.write_all(&stream, prefix).await?;
    operation.write_all(&stream, request).await?;

    let mut reply_prefix = [0u8; 4];
    operation.read_exact(&stream, &mut reply_prefix).await?;
    let length = u32::from_be_bytes(reply_prefix);
    if length == 0 || length & 0x8000_0000 != 0 {
        return Err(OperationFailure::Protocol);
    }
    let length = length as usize;
    if length > max_reply_bytes || length > stock::MAX_MESSAGE_BYTES {
        return Err(OperationFailure::Limit(LimitReason::ProtocolInput));
    }
    operation.check_wire_bytes(length)?;
    let mut reply = Vec::new();
    reply
        .try_reserve_exact(length)
        .map_err(|_| OperationFailure::Allocation)?;
    reply.resize(length, 0);
    operation.read_exact(&stream, &mut reply).await?;
    Ok(reply)
}
