use core::fmt;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

pub use krb5::stock::Failure as KdcFailure;
use krb5::stock::{self, CheckedTime, KdcIo, KeytabKey, Tickets};
use prisena_hdfs_contract::{Endpoint, HdfsAuthenticationV2, HdfsConnectionConfigV2, Principal};
use prisena_hdfs_nn::{Failure as OperationFailure, LimitReason, Operation};
use tokio::net::TcpStream;
use tokio::sync::Mutex;

use crate::{AuthFailure, current_keytab};

#[cfg(test)]
mod tests;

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
    tickets: Arc<Tickets>,
    kdc: KdcPeer,
}

impl AcquiredTickets {
    pub fn binding_id(&self) -> &str {
        &self.binding_id
    }

    pub fn tickets(&self) -> &Tickets {
        &self.tickets
    }

    /// Share the opaque native tickets with the Connection's NameNode client.
    pub fn share_tickets(&self) -> Arc<Tickets> {
        Arc::clone(&self.tickets)
    }

    pub fn answering_kdc(&self) -> KdcPeer {
        self.kdc
    }
}

/// The configured KDC and the frozen TCP address that answered this login.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KdcPeer {
    /// One-based position in the configured list.
    pub endpoint_ordinal: usize,
    pub address: SocketAddr,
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
                formatter.write_str("HDFS login requires configured Kerberos NameNodes")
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
    if config.name_nodes().len() != 1 {
        return Err(AcquisitionFailure::Configuration);
    }
    acquire_nameservice(config, binding_id, keytab, operation, lifetime)
        .await?
        .pop()
        .ok_or(AcquisitionFailure::Configuration)
}

/// Resolve a single original Binding into one ticket group in configured
/// NameNode order. Peers with the same exact service share the opaque tickets.
pub async fn acquire_nameservice(
    config: &HdfsConnectionConfigV2,
    binding_id: &str,
    keytab: BoundKeytab<'_>,
    operation: &mut Operation,
    lifetime: Duration,
) -> Result<Vec<AcquiredTickets>, AcquisitionFailure> {
    if binding_id.is_empty()
        || binding_id.len() > MAX_BINDING_BYTES
        || binding_id != keytab.binding_id
    {
        return Err(AcquisitionFailure::CredentialBinding);
    }
    let HdfsAuthenticationV2::Kerberos {
        client_principal,
        kdc_endpoints,
    } = config.authentication()
    else {
        return Err(AcquisitionFailure::Configuration);
    };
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
    let io = TcpKdc {
        endpoints: kdc_endpoints,
        state: Mutex::new(KdcOperation {
            operation,
            failure: None,
            answering_kdc: None,
        }),
    };
    let mut services = Vec::with_capacity(config.name_nodes().len());
    let mut service_by_node = Vec::with_capacity(config.name_nodes().len());
    for node in config.name_nodes() {
        let service = node
            .service_principal()
            .ok_or(AcquisitionFailure::Configuration)?;
        let principal = provider_principal(2, service);
        let index = services
            .iter()
            .position(|previous| previous == &principal)
            .unwrap_or_else(|| {
                let index = services.len();
                services.push(principal);
                index
            });
        service_by_node.push(index);
    }
    let result = stock::acquire_services(
        &io,
        &provider_client,
        &services,
        admitted.confirmation.current_kvno,
        &keys,
        lifetime,
    )
    .await;
    let state = io.state.into_inner();
    let tickets: Vec<_> = result
        .map_err(|failure| {
            state.failure.map_or(
                AcquisitionFailure::Kdc(failure),
                AcquisitionFailure::Operation,
            )
        })?
        .into_iter()
        .map(Arc::new)
        .collect();
    let kdc = state
        .answering_kdc
        .ok_or(AcquisitionFailure::Kdc(KdcFailure::Protocol))?;
    Ok(service_by_node
        .into_iter()
        .map(|index| AcquiredTickets {
            binding_id: binding_id.to_owned(),
            tickets: Arc::clone(&tickets[index]),
            kdc,
        })
        .collect())
}

fn provider_principal(name_type: i32, principal: &Principal) -> krb5::Principal {
    krb5::Principal::new(name_type, principal.components(), principal.realm())
}

struct KdcOperation<'a> {
    operation: &'a mut Operation,
    failure: Option<OperationFailure>,
    answering_kdc: Option<KdcPeer>,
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
        let KdcOperation {
            operation,
            answering_kdc,
            ..
        } = &mut *state;
        let result = exchange_ordered(
            operation,
            self.endpoints,
            answering_kdc,
            request,
            max_reply_bytes,
        )
        .await;
        result.map_err(|reason| state.refuse(reason))
    }
}

async fn exchange_ordered(
    operation: &mut Operation,
    endpoints: &[Endpoint],
    answering_kdc: &mut Option<KdcPeer>,
    request: &[u8],
    max_reply_bytes: usize,
) -> Result<Vec<u8>, OperationFailure> {
    if request.is_empty() || request.len() > stock::MAX_MESSAGE_BYTES {
        return Err(OperationFailure::Limit(LimitReason::ProtocolInput));
    }
    let prefix = (request.len() as u32).to_be_bytes();
    operation.begin_kdc_exchange()?;
    let frame_bytes = prefix.len() + request.len();
    if let Some(peer) = *answering_kdc {
        operation.check_wire_bytes(frame_bytes)?;
        let stream = operation.connect(peer.address).await?;
        return exchange_connected(operation, stream, &prefix, request, max_reply_bytes)
            .await?
            .ok_or(OperationFailure::Eof);
    }

    let mut failure = OperationFailure::Connect;
    for (index, endpoint) in endpoints.iter().enumerate() {
        let addresses = match operation.freeze_endpoint(endpoint).await {
            Ok(addresses) => addresses,
            Err(error) if error.is_transport_failure() => {
                failure = error;
                continue;
            }
            Err(error) => return Err(error),
        };
        for address in addresses {
            operation.check_wire_bytes(frame_bytes)?;
            let stream = match operation.connect(address).await {
                Ok(stream) => stream,
                Err(error) if error.is_transport_failure() => {
                    failure = error;
                    continue;
                }
                Err(error) => return Err(error),
            };
            match exchange_connected(operation, stream, &prefix, request, max_reply_bytes).await? {
                Some(reply) => {
                    *answering_kdc = Some(KdcPeer {
                        endpoint_ordinal: index + 1,
                        address,
                    });
                    return Ok(reply);
                }
                None => {
                    failure = OperationFailure::Eof;
                    break;
                }
            }
        }
    }
    Err(failure)
}

async fn exchange_connected(
    operation: &mut Operation,
    stream: TcpStream,
    prefix: &[u8; 4],
    request: &[u8],
    max_reply_bytes: usize,
) -> Result<Option<Vec<u8>>, OperationFailure> {
    operation.write_all(&stream, prefix).await?;
    operation.write_all(&stream, request).await?;

    let received_before = operation.usage().wire_bytes_received;
    let mut reply_prefix = [0u8; 4];
    match operation.read_exact(&stream, &mut reply_prefix).await {
        Ok(()) => {}
        Err(OperationFailure::Eof) if operation.usage().wire_bytes_received == received_before => {
            return Ok(None);
        }
        Err(error) => return Err(error),
    }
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
    Ok(Some(reply))
}
