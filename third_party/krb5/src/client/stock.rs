//! Checked, caller-transported Kerberos acquisition for stock HDFS.

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::acceptor::{EncType, Keytab, ServiceKey};
use crate::checked::principal_shape;
use crate::net::Net;
use crate::profile::Enctype;
use crate::token::{ContextKey, PerMessageTokens};

use super::{
    ClientError, Credentials, KDC_ERR_C_PRINCIPAL_UNKNOWN, KDC_ERR_ETYPE_NOSUPP,
    KDC_ERR_PREAUTH_FAILED, KDC_ERR_PREAUTH_REQUIRED, KDC_ERR_S_PRINCIPAL_UNKNOWN, KRB_AP_ERR_SKEW,
    KdcClient, Principal, PrivateCredential, Secret, kdc_wire, same_principal,
};

pub use crate::checked::CheckedTime;

pub(crate) const ENCTYPES: [i32; 4] = [20, 19, 18, 17];
const MICROS_PER_SECOND: u64 = 1_000_000;
const MAX_SERVICES: usize = 8;

/// The largest complete KDC body on this route, excluding the TCP prefix.
pub const MAX_MESSAGE_BYTES: usize = kdc_wire::MAX_MESSAGE;

/// Fixed acquisition failures with no KDC text, principal or secret data.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Failure {
    /// The supplied principals, keys or lifetime are outside the admitted profile.
    #[error("invalid HDFS Kerberos acquisition request")]
    Policy,
    /// The KDC rejected the client or could not verify the client key.
    #[error("HDFS Kerberos client credentials refused")]
    ClientRejected,
    /// The configured service was not found by the KDC.
    #[error("HDFS Kerberos service principal unavailable")]
    ServiceUnknown,
    /// No offered AES enctype could be used.
    #[error("HDFS Kerberos has no supported encryption type")]
    Encryption,
    /// The clock or ticket times prevent the acquisition.
    #[error("HDFS Kerberos clock or ticket validity refused")]
    Clock,
    /// The KDC returned an error outside the more specific categories.
    #[error("HDFS Kerberos KDC refused the request")]
    KdcRejected,
    /// The Host canceled or revoked the operation.
    #[error("HDFS Kerberos acquisition canceled")]
    Canceled,
    /// The original operation deadline elapsed.
    #[error("HDFS Kerberos acquisition deadline exceeded")]
    Deadline,
    /// A transport budget or message-size check was exhausted.
    #[error("HDFS Kerberos acquisition limit exceeded")]
    Limit,
    /// The Host could not complete the exchange with a configured KDC.
    #[error("HDFS Kerberos KDC transport failed")]
    Transport,
    /// The reply violated the checked KDC protocol or exact identities.
    #[error("HDFS Kerberos protocol validation failed")]
    Protocol,
}

/// The Host owns and bounds the configured KDC TCP exchanges. The provider
/// uses one AS sequence of at most eight exchanges and an exact TGS exchange
/// for each admitted service.
pub trait KdcIo: Sync {
    /// Check the original operation's lifetime and return the trusted wall clock.
    fn checkpoint(&self) -> Result<CheckedTime, Failure>;

    /// Exchange one checked request body for one complete response body.
    /// The Host owns endpoint selection, the absolute deadline, the TCP prefix,
    /// and the reply allocation limit. The provider starts no network tasks.
    fn exchange<'a>(
        &'a self,
        request: &'a [u8],
        max_reply_bytes: usize,
    ) -> impl Future<Output = Result<Vec<u8>, Failure>> + Send + 'a;
}

/// One key borrowed from the Host's admitted current keytab version.
pub struct KeytabKey<'a> {
    /// Exact AES enctype from the admitted keytab entry.
    pub enctype: i32,
    /// Exact-width borrowed key octets.
    pub bytes: &'a [u8],
}

/// Opaque Host-owned tickets for one service and its same-realm TGT.
pub struct Tickets {
    tgt: Arc<PrivateCredential>,
    service: PrivateCredential,
    last_authenticator_micros: AtomicU64,
}

impl Tickets {
    /// The first expiry across both tickets, in Unix seconds.
    pub fn expires_at(&self) -> i64 {
        self.tgt.0.endtime.min(self.service.0.endtime)
    }

    /// The actual TGT session key's type.
    pub fn tgt_session_enctype(&self) -> i32 {
        self.tgt.0.session_key.enctype()
    }

    /// The actual NameNode ticket's visible encryption type.
    pub fn service_enctype(&self) -> i32 {
        self.service.0.ticket_enctype
    }

    /// The actual NameNode session key's type.
    pub fn service_session_enctype(&self) -> i32 {
        self.service.0.session_key.enctype()
    }

    /// Build an initial GSSAPI token for the exact NameNode service and client.
    /// Both tickets must remain live at the caller's wall clock. The context
    /// can verify the acceptor reply and derive the message keys.
    pub fn start_name_node_gss(
        &self,
        client: &Principal,
        service: &Principal,
        now: CheckedTime,
    ) -> Result<(NameNodeGssExchange, Vec<u8>), Failure> {
        let expires_at = self.expires_at();
        if now.seconds() >= expires_at {
            return Err(Failure::Clock);
        }
        admit(&self.service.0, client, service, now)?;
        let observed = now.seconds() as u64 * MICROS_PER_SECOND + u64::from(now.microseconds());
        // AP-REQs sharing a service ticket need distinct timestamps, even when
        // concurrent callers read the same microsecond from the wall clock.
        let previous = self
            .last_authenticator_micros
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |latest| {
                latest
                    .checked_add(1)
                    .map(|next| observed.max(next))
                    .filter(|next| next / MICROS_PER_SECOND < expires_at as u64)
            })
            .map_err(|_| Failure::Clock)?;
        let micros = observed.max(previous + 1);
        let authenticator = CheckedTime::new(
            (micros / MICROS_PER_SECOND) as i64,
            (micros % MICROS_PER_SECOND) as u32,
        )
        .map_err(|_| Failure::Clock)?;
        let (initiator, message) =
            crate::InitiatorContext::new_stock(&self.service.0, authenticator)
                .map_err(|_| Failure::Protocol)?;
        Ok((
            NameNodeGssExchange {
                initiator,
                expires_at,
            },
            message,
        ))
    }
}

/// An outstanding NameNode AP-REQ, bound to the originating ticket expiry.
pub struct NameNodeGssExchange {
    initiator: crate::InitiatorContext,
    expires_at: i64,
}

impl NameNodeGssExchange {
    /// Verify the AP-REP once, using the caller's current wall clock.
    pub fn accept(mut self, token: &[u8], now: CheckedTime) -> Result<NameNodeGssContext, Failure> {
        if now.seconds() >= self.expires_at {
            return Err(Failure::Clock);
        }
        self.initiator.step(token).map_err(|_| Failure::Protocol)?;
        let tokens = self
            .initiator
            .per_message_tokens()
            .map_err(|_| Failure::Protocol)?;
        let receive_sequence = self.initiator.recv_seq().ok_or(Failure::Protocol)?;
        Ok(NameNodeGssContext {
            tokens,
            send_sequence: self.initiator.send_seq(),
            receive_sequence,
            expires_at: self.expires_at,
        })
    }
}

/// Mutually authenticated NameNode message protection and initial sequences.
pub struct NameNodeGssContext {
    tokens: PerMessageTokens<ContextKey>,
    send_sequence: u64,
    receive_sequence: u64,
    expires_at: i64,
}

impl NameNodeGssContext {
    /// Initial initiator sequence for protected messages.
    pub fn send_sequence(&self) -> u64 {
        self.send_sequence
    }

    /// Initial acceptor sequence for protected messages.
    pub fn receive_sequence(&self) -> u64 {
        self.receive_sequence
    }

    /// Borrow the message protection for one action while the tickets are live.
    pub fn tokens_at(&self, now: CheckedTime) -> Result<&PerMessageTokens<ContextKey>, Failure> {
        if now.seconds() >= self.expires_at {
            return Err(Failure::Clock);
        }
        Ok(&self.tokens)
    }
}

/// Obtain the explicit client's TGT and one exact same-realm service ticket.
/// The Host checks the original Credential Binding before supplying the keys
/// and owns the endpoint authority.
pub async fn acquire<I: KdcIo>(
    io: &I,
    client: &Principal,
    service: &Principal,
    kvno: u32,
    keys: &[KeytabKey<'_>],
    lifetime: Duration,
) -> Result<Tickets, Failure> {
    acquire_services(
        io,
        client,
        std::slice::from_ref(service),
        kvno,
        keys,
        lifetime,
    )
    .await?
    .pop()
    .ok_or(Failure::Protocol)
}

/// Obtain one TGT and the exact same-realm tickets for the ordered services.
/// The Host owns the original Binding, KDC peer and operation for the group.
/// Each opaque ticket retains the same original TGT without exposing it.
pub async fn acquire_services<I: KdcIo>(
    io: &I,
    client: &Principal,
    services: &[Principal],
    kvno: u32,
    keys: &[KeytabKey<'_>],
    lifetime: Duration,
) -> Result<Vec<Tickets>, Failure> {
    principal_shape(client).map_err(|_| Failure::Policy)?;
    if client.name_type != 1
        || matches!(client.components[0].as_str(), "krbtgt" | "WELLKNOWN")
        || !(1..=MAX_SERVICES).contains(&services.len())
        || kvno == 0
        || !(1..=ENCTYPES.len()).contains(&keys.len())
        || lifetime.subsec_nanos() != 0
        || !(1..=86400).contains(&lifetime.as_secs())
    {
        return Err(Failure::Policy);
    }
    for (index, service) in services.iter().enumerate() {
        principal_shape(service).map_err(|_| Failure::Policy)?;
        if !(1..=3).contains(&service.name_type)
            || service.realm != client.realm
            || service.components.len() != 2
            || matches!(service.components[0].as_str(), "krbtgt" | "WELLKNOWN")
            || services[..index]
                .iter()
                .any(|previous| same_principal(previous, service))
        {
            return Err(Failure::Policy);
        }
    }
    for (index, entry) in keys.iter().enumerate() {
        let profile = Enctype::from_i32(entry.enctype).map_err(|_| Failure::Policy)?;
        if profile.ke_len() != entry.bytes.len()
            || keys[..index].iter().any(|old| old.enctype == entry.enctype)
        {
            return Err(Failure::Policy);
        }
    }
    io.checkpoint()?;
    let tgt_principal = Principal::krbtgt(&client.realm);
    // Only the exact admitted identity is present in this temporary keytab.
    let client_name = client.name();
    let mut owned_keys = Vec::with_capacity(keys.len());
    for entry in keys {
        let kind = EncType::from_i32(entry.enctype).ok_or(Failure::Policy)?;
        owned_keys.push(ServiceKey::new(
            client_name.clone(),
            client.realm.clone(),
            kvno,
            kind,
            entry.bytes.to_vec(),
        ));
    }
    let keytab = Keytab::from_keys(owned_keys);
    let key_enctypes: Vec<i32> = ENCTYPES
        .into_iter()
        .filter(|enctype| keys.iter().any(|entry| entry.enctype == *enctype))
        .collect();
    let kdc = KdcClient::new(client.realm.clone(), core::iter::empty::<String>())
        .with_enctypes(&ENCTYPES)
        .with_udp(false)
        .with_spake_groups(&[])
        .with_lifetime(lifetime);
    let as_net = CheckedKdc {
        io,
        client,
        service: &tgt_principal,
        tgt: &tgt_principal,
        is_as: true,
        exchange_keys: &key_enctypes,
    };
    let tgt = Arc::new(PrivateCredential(
        kdc.as_exchange(&as_net, client, Secret::Keytab(&keytab), ENCTYPES.to_vec())
            .await
            .map_err(classify)?
            .0,
    ));
    drop(keytab);

    let mut tickets = Vec::with_capacity(services.len());
    for service in services {
        admit(&tgt.0, client, &tgt_principal, io.checkpoint()?)?;
        let tgs_net = CheckedKdc {
            io,
            client,
            service,
            tgt: &tgt_principal,
            is_as: false,
            exchange_keys: &[tgt.0.session_key.enctype()],
        };
        // Use the one-realm exchange with canonicalization and referral paths off.
        let service_ticket = PrivateCredential(
            kdc.tgs_to(&tgs_net, &client.realm, &tgt.0, service, 0)
                .await
                .map_err(classify)?,
        );
        tickets.push(Tickets {
            tgt: Arc::clone(&tgt),
            service: service_ticket,
            last_authenticator_micros: AtomicU64::new(0),
        });
    }
    let now = io.checkpoint()?;
    admit(&tgt.0, client, &tgt_principal, now)?;
    for (ticket, service) in tickets.iter().zip(services) {
        admit(&ticket.service.0, client, service, now)?;
    }
    Ok(tickets)
}

fn admit(
    credential: &Credentials,
    client: &Principal,
    service: &Principal,
    now: CheckedTime,
) -> Result<(), Failure> {
    if !same_principal(&credential.client, client) || !same_principal(&credential.server, service) {
        return Err(Failure::Protocol);
    }
    let start = credential.starttime.unwrap_or(credential.authtime);
    if credential.authtime < 0
        || start < credential.authtime
        || start > now.seconds()
        || credential.endtime <= now.seconds()
    {
        return Err(Failure::Clock);
    }
    Ok(())
}

fn classify(error: ClientError) -> Failure {
    match error {
        ClientError::StockHdfs(failure) => failure,
        ClientError::NoKey(_) => Failure::Encryption,
        _ => Failure::Protocol,
    }
}

pub(super) fn check_service_expiry(
    endtime: i64,
    requested_till: i64,
    tgt_endtime: i64,
) -> Result<(), Failure> {
    if endtime > requested_till.min(tgt_endtime) {
        return Err(Failure::Protocol);
    }
    Ok(())
}

struct CheckedKdc<'a, I> {
    io: &'a I,
    client: &'a Principal,
    service: &'a Principal,
    tgt: &'a Principal,
    is_as: bool,
    exchange_keys: &'a [i32],
}

impl<I: KdcIo> Net for CheckedKdc<'_, I> {
    type Udp = ();
    type Tcp = ();

    fn is_stock_hdfs(&self) -> bool {
        true
    }

    fn as_key_enctypes(&self) -> Option<&[i32]> {
        self.is_as.then_some(self.exchange_keys)
    }

    fn client_time(&self) -> super::Result<(i64, u32)> {
        let now = self.io.checkpoint()?;
        Ok((now.seconds(), now.microseconds()))
    }

    async fn checked_direct(&self, request: &[u8]) -> super::Result<Option<Vec<u8>>> {
        self.io.checkpoint()?;
        kdc_wire::request(
            request,
            self.client,
            self.service,
            self.tgt,
            self.is_as,
            &ENCTYPES,
            self.exchange_keys,
        )
        .map_err(|_| Failure::Protocol)?;
        let reply = self.io.exchange(request, MAX_MESSAGE_BYTES).await?;
        self.io.checkpoint()?;
        if reply.len() > MAX_MESSAGE_BYTES {
            return Err(Failure::Limit.into());
        }
        let error = kdc_wire::reply(
            &reply,
            self.client,
            self.service,
            self.is_as,
            &ENCTYPES,
            self.exchange_keys,
            true,
        )
        .map_err(|_| Failure::Protocol)?;
        if let Some(code) = error {
            let failure = match code {
                KDC_ERR_PREAUTH_REQUIRED if self.is_as => return Ok(Some(reply)),
                KDC_ERR_S_PRINCIPAL_UNKNOWN => Failure::ServiceUnknown,
                KDC_ERR_ETYPE_NOSUPP => Failure::Encryption,
                KRB_AP_ERR_SKEW => Failure::Clock,
                KDC_ERR_C_PRINCIPAL_UNKNOWN | KDC_ERR_PREAUTH_FAILED | 18 | 23 => {
                    Failure::ClientRejected
                }
                _ => Failure::KdcRejected,
            };
            return Err(failure.into());
        }
        Ok(Some(reply))
    }

    fn checked_plain_reply(&self, reply: &[u8]) -> super::Result<()> {
        self.io.checkpoint()?;
        kdc_wire::plain(reply, self.service, &ENCTYPES).map_err(|_| Failure::Protocol)?;
        Ok(())
    }

    async fn resolve(&self, _: &str) -> io::Result<Vec<SocketAddr>> {
        no_socket()
    }
    async fn udp(&self, _: SocketAddr) -> io::Result<()> {
        no_socket()
    }
    async fn send(&self, _: &(), _: &[u8]) -> io::Result<()> {
        no_socket()
    }
    async fn recv(&self, _: &(), _: &mut [u8], _: Duration) -> io::Result<usize> {
        no_socket()
    }
    fn udp_local(&self, _: &()) -> io::Result<SocketAddr> {
        no_socket()
    }
    async fn connect(&self, _: SocketAddr, _: Duration) -> io::Result<()> {
        no_socket()
    }
    async fn write_all(&self, _: &mut (), _: &[u8], _: Duration) -> io::Result<()> {
        no_socket()
    }
    async fn read_exact(&self, _: &mut (), _: &mut [u8], _: Duration) -> io::Result<()> {
        no_socket()
    }
    fn tcp_local(&self, _: &()) -> io::Result<SocketAddr> {
        no_socket()
    }
}

fn no_socket<T>() -> io::Result<T> {
    Err(io::Error::from(io::ErrorKind::PermissionDenied))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_service_ticket_expiry_is_bounded_by_request_and_tgt() {
        assert_eq!(check_service_expiry(200, 200, 201), Ok(()));
        assert_eq!(check_service_expiry(200, 201, 200), Ok(()));
        assert_eq!(check_service_expiry(201, 200, 201), Err(Failure::Protocol));
        assert_eq!(check_service_expiry(201, 201, 200), Err(Failure::Protocol));
    }
}
