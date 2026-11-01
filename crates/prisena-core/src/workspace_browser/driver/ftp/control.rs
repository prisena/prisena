//! FTPS control connection: TLS establishment, login, commands and the
//! passive data address.
//!
//! Type-state is the policy. A `ControlSession` exists only after a verified
//! TLS control connection plus `PBSZ 0`/`PROT P`, and credentials are written
//! only by `ControlSession::establish`, after that point. There is no
//! plaintext login, no `AUTH SSL`/`CCC`/`PROT C` path and no fallback from a
//! refused `AUTH TLS`. The data address always uses the authenticated control
//! peer's IP: a PASV host is recorded, never dialled.

use super::network::{MeteredTcp, Network};

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use rustls::ClientConfig;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;
use tokio_rustls::{Connect, TlsConnector};
use zeroize::Zeroizing;

use super::failure::{FtpDetail, FtpError, FtpStep, tls_failure};
use super::limits::FtpProtocolLimits;
use super::reply::{Reply, ReplyError, ReplyReader};
use super::stop::Guard;
use super::tls::TlsFacts;
use super::{FtpCredentials, FtpsEndpoint, FtpsMode, PassivePolicy};
use crate::workspace_browser::wire::{BrowserErrorCode, BrowserLimitReason};

/// What one cleanup ticket may still spend: protocol messages and bidirectional
/// socket bytes (TLS records and automatic traffic included) (the lesser of the Slice's remaining cleanup allowance and the
/// ticket's own).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CleanupBudget {
    pub calls: u64,
    pub bytes: u64,
}

impl CleanupBudget {
    pub(crate) fn spend_call(&mut self) -> bool {
        if self.calls == 0 {
            return false;
        }
        self.calls -= 1;
        true
    }
}

/// What establishing a control connection actually did, kept on failure
/// too, so cost and the "no credentials before TLS" evidence stay exact.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct EstablishRecord {
    pub connected: bool,
    pub tls_established: bool,
    pub data_protection_accepted: bool,
    pub user_sent: bool,
    pub password_sent: bool,
    pub commands: u64,
    pub source_bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ControlFacts {
    pub greeting: Option<u16>,
    pub auth_tls: Option<u16>,
    pub control_tls: TlsFacts,
    pub login: Option<u16>,
    pub feat: Option<Feat>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Feat {
    /// The server answered FEAT (211).
    pub implemented: bool,
    /// FEAT advertised MLST, which implies MLSD (RFC 3659 §7.8).
    pub mlst: bool,
    pub size: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PassiveMode {
    Epsv,
    Pasv,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct PassiveFacts {
    pub mode: Option<PassiveMode>,
    pub epsv_reply: Option<u16>,
    /// The address a PASV reply advertised; recorded, never connected to.
    pub pasv_advertised: Option<Ipv4Addr>,
    pub advertised_differs_from_peer: bool,
    pub data_address: Option<SocketAddr>,
}

pub(crate) struct ControlSession {
    io: TlsStream<MeteredTcp>,
    reader: ReplyReader,
    peer: SocketAddr,
    connector: TlsConnector,
    tls_name: ServerName<'static>,
    limits: FtpProtocolLimits,
    pub(crate) facts: ControlFacts,
    reported_bytes: u64,
    reported_traffic: u64,
    network: Network,
    cleanup: bool,
    handshake_limit: u64,
    /// Bytes later reads may still take: the Slice's remaining source bytes
    /// while the operation runs, then the cleanup allowance.
    read_budget: u64,
    /// Commands after establishment, with no command arguments retained.
    commands: u64,
}

fn check_argument(bytes: &[u8]) -> bool {
    !bytes.iter().any(|byte| matches!(byte, b'\r' | b'\n' | 0))
}

async fn write_line<W: AsyncWrite + Unpin>(
    io: &mut W,
    line: &[u8],
    limits: &FtpProtocolLimits,
    guard: &Guard<'_>,
    step: FtpStep,
) -> Result<(), FtpError> {
    let mut buffer = Zeroizing::new(Vec::with_capacity(line.len() + 2));
    buffer.extend_from_slice(line);
    buffer.extend_from_slice(b"\r\n");
    let written = guard
        .run(step, limits.reply_timeout, async {
            io.write_all(&buffer).await?;
            io.flush().await
        })
        .await?;
    written.map_err(|error| tls_failure(step, &error))
}

fn reply_failure(step: FtpStep, error: ReplyError) -> FtpError {
    match error {
        ReplyError::Io(error) => tls_failure(step, &error),
        ReplyError::Eof => FtpError::new(
            BrowserErrorCode::EndpointUnavailable,
            FtpDetail::ControlClosed(step),
        ),
        ReplyError::Bound(bound) => FtpError::protocol(FtpDetail::ReplyBound { step, bound }),
        ReplyError::Budget => FtpError::limit(BrowserLimitReason::Bytes),
    }
}

async fn read_reply<R: AsyncRead + Unpin>(
    reader: &mut ReplyReader,
    io: &mut R,
    limits: &FtpProtocolLimits,
    guard: &Guard<'_>,
    step: FtpStep,
    budget: &mut u64,
) -> Result<Reply, FtpError> {
    guard
        .run(
            step,
            limits.reply_timeout,
            reader.read_reply_within(io, limits, budget),
        )
        .await?
        .map_err(|error| reply_failure(step, error))
}

impl ControlSession {
    /// TCP to the already resolved `addresses`, TLS (explicit `AUTH TLS` or
    /// implicit), `PBSZ 0`, `PROT P`, then `USER`/`PASS`; every reply read
    /// stays within `read_budget`. Credentials are consumed and zeroized on
    /// return. A first-contact operation has none: its verifier refuses
    /// every control certificate, and should a handshake ever complete
    /// without them nothing at all is sent on it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn establish(
        endpoint: &FtpsEndpoint,
        addresses: &[SocketAddr],
        config: Arc<ClientConfig>,
        credentials: Option<FtpCredentials>,
        limits: &FtpProtocolLimits,
        read_budget: u64,
        guard: &Guard<'_>,
        record: &mut EstablishRecord,
    ) -> Result<Self, FtpError> {
        if credentials
            .as_ref()
            .is_some_and(|credentials| !credentials.representable())
        {
            return Err(FtpError::new(
                BrowserErrorCode::Unauthorized,
                FtpDetail::CredentialNotRepresentable,
            ));
        }
        let network = Network::new(read_budget);
        let result = Self::establish_inner(
            endpoint,
            addresses,
            config,
            credentials,
            limits,
            read_budget,
            guard,
            record,
            network.clone(),
        )
        .await;
        record.source_bytes = network.received();
        result
    }
    #[allow(clippy::too_many_arguments)]
    async fn establish_inner(
        endpoint: &FtpsEndpoint,
        addresses: &[SocketAddr],
        config: Arc<ClientConfig>,
        credentials: Option<FtpCredentials>,
        limits: &FtpProtocolLimits,
        read_budget: u64,
        guard: &Guard<'_>,
        record: &mut EstablishRecord,
        network: Network,
    ) -> Result<Self, FtpError> {
        let mut budget = read_budget;
        let tcp = guard
            .run(
                FtpStep::Connect,
                limits.connect_timeout,
                TcpStream::connect(addresses),
            )
            .await?
            .map_err(|error| FtpError::io(FtpStep::Connect, &error))?;
        record.connected = true;
        let _ = tcp.set_nodelay(true);
        let peer = tcp
            .peer_addr()
            .map_err(|error| FtpError::io(FtpStep::Connect, &error))?;
        let tcp = MeteredTcp::new(tcp, network.clone());
        let connector = TlsConnector::from(config);
        let mut facts = ControlFacts::default();
        let (io, reader) = match endpoint.mode {
            FtpsMode::Explicit => {
                let mut tcp = tcp;
                let mut plain = ReplyReader::new(limits);
                let greeting = read_reply(
                    &mut plain,
                    &mut tcp,
                    limits,
                    guard,
                    FtpStep::Greeting,
                    &mut budget,
                )
                .await;
                record.source_bytes += plain.bytes_read;
                let greeting = greeting?;
                facts.greeting = Some(greeting.code);
                if greeting.code != 220 {
                    return Err(FtpError::reply(FtpStep::Greeting, greeting.code));
                }
                write_line(&mut tcp, b"AUTH TLS", limits, guard, FtpStep::AuthTls).await?;
                record.commands += 1;
                let before = plain.bytes_read;
                let auth = read_reply(
                    &mut plain,
                    &mut tcp,
                    limits,
                    guard,
                    FtpStep::AuthTls,
                    &mut budget,
                )
                .await;
                record.source_bytes += plain.bytes_read - before;
                let auth = auth?;
                facts.auth_tls = Some(auth.code);
                if auth.code != 234 {
                    // No fallback: the plain stream is dropped with nothing else sent.
                    return Err(FtpError::reply(FtpStep::AuthTls, auth.code));
                }
                if plain.buffered() != 0 {
                    return Err(FtpError::protocol(FtpDetail::PlaintextAfterAuthTls));
                }
                let tls = guard
                    .run(
                        FtpStep::ControlTls,
                        limits.tls_timeout,
                        connector.connect(endpoint.tls_name.clone(), tcp),
                    )
                    .await?
                    .map_err(|error| tls_failure(FtpStep::ControlTls, &error))?;
                (tls, ReplyReader::new(limits))
            }
            FtpsMode::Implicit => {
                let mut tls = guard
                    .run(
                        FtpStep::ControlTls,
                        limits.tls_timeout,
                        connector.connect(endpoint.tls_name.clone(), tcp),
                    )
                    .await?
                    .map_err(|error| tls_failure(FtpStep::ControlTls, &error))?;
                let mut reader = ReplyReader::new(limits);
                let greeting = read_reply(
                    &mut reader,
                    &mut tls,
                    limits,
                    guard,
                    FtpStep::Greeting,
                    &mut budget,
                )
                .await;
                record.source_bytes += reader.bytes_read;
                let greeting = greeting?;
                facts.greeting = Some(greeting.code);
                if greeting.code != 220 {
                    return Err(FtpError::reply(FtpStep::Greeting, greeting.code));
                }
                (tls, reader)
            }
        };
        record.tls_established = true;
        facts.control_tls = TlsFacts::of(io.get_ref().1);
        let reported_bytes = network.received();
        let mut session = Self {
            io,
            reader,
            peer,
            connector,
            tls_name: endpoint.tls_name.clone(),
            limits: limits.clone(),
            facts,
            reported_bytes,
            reported_traffic: network.total(),
            network,
            cleanup: false,
            handshake_limit: read_budget,
            read_budget: budget,
            commands: 0,
        };
        let Some(credentials) = credentials else {
            // Unreachable: an unpinned verifier accepts no control certificate.
            return Err(FtpError::new(
                BrowserErrorCode::TrustChanged,
                FtpDetail::Certificate(FtpStep::ControlTls),
            ));
        };
        let result = session.login(credentials, guard, record).await;
        record.source_bytes += session.take_source_bytes();
        session.reported_bytes = session.network.received();
        session.commands = 0;
        result.map(|()| session)
    }

    async fn login(
        &mut self,
        credentials: FtpCredentials,
        guard: &Guard<'_>,
        record: &mut EstablishRecord,
    ) -> Result<(), FtpError> {
        // Data protection before any credential: a refusal ends here.
        for (line, step) in [(&b"PBSZ 0"[..], FtpStep::Pbsz), (b"PROT P", FtpStep::Prot)] {
            let reply = self.command(line, guard, step).await?;
            record.commands += 1;
            if reply.code != 200 {
                return Err(FtpError::reply(step, reply.code));
            }
        }
        record.data_protection_accepted = true;
        // Credentials only ever travel on this verified TLS connection.
        record.user_sent = true;
        record.commands += 1;
        let user = self
            .secret_command(b"USER ", credentials.user(), guard, FtpStep::User)
            .await?;
        let login = match user.code {
            230 => user,
            331 => {
                record.password_sent = true;
                record.commands += 1;
                let pass = self
                    .secret_command(b"PASS ", credentials.password(), guard, FtpStep::Pass)
                    .await?;
                if !matches!(pass.code, 230 | 202) {
                    return Err(FtpError::reply(FtpStep::Pass, pass.code));
                }
                pass
            }
            code => return Err(FtpError::reply(FtpStep::User, code)),
        };
        self.facts.login = Some(login.code);
        drop(credentials);
        Ok(())
    }

    pub(crate) fn set_read_budget(&mut self, budget: u64) {
        self.read_budget = budget;
        if self.cleanup {
            self.network.cleanup_budget(budget);
        } else {
            self.network
                .input_limit(self.network.received().saturating_add(budget));
        }
    }
    pub(crate) fn begin_cleanup(&mut self) {
        self.cleanup = true;
        self.reported_traffic = self.network.total();
        self.network.cleanup_budget(0);
    }

    pub(crate) fn read_budget(&self) -> u64 {
        if self.cleanup {
            self.network.cleanup_left()
        } else {
            self.read_budget
        }
    }

    /// Bytes read from the peer since the previous call.
    pub(crate) fn take_source_bytes(&mut self) -> u64 {
        if self.cleanup {
            let total = self.network.total();
            let delta = total.saturating_sub(self.reported_traffic);
            self.reported_traffic = total;
            delta
        } else {
            let received = self.network.received();
            let delta = received.saturating_sub(self.reported_bytes);
            self.reported_bytes = received;
            delta
        }
    }

    pub(crate) fn peer(&self) -> SocketAddr {
        self.peer
    }

    /// Native test/harness counters only; retaining a meter retains no socket.
    #[cfg(test)]
    pub(super) fn network_meter(&self) -> Network {
        self.network.clone()
    }

    pub(super) fn commands(&self) -> u64 {
        self.commands
    }

    /// The data handshake: same configuration (session cache) and name as
    /// the control connection, so the server can require resumption.
    pub(crate) fn data_handshake(&self, tcp: TcpStream) -> (Connect<MeteredTcp>, Network) {
        let network = Network::new(self.handshake_limit.min(self.read_budget));
        let handshake = self
            .connector
            .connect(self.tls_name.clone(), MeteredTcp::new(tcp, network.clone()));
        (handshake, network)
    }

    pub(crate) async fn send(
        &mut self,
        line: &[u8],
        guard: &Guard<'_>,
        step: FtpStep,
    ) -> Result<(), FtpError> {
        if !check_argument(line) {
            return Err(FtpError::new(
                BrowserErrorCode::UnsupportedPath,
                FtpDetail::InvalidLocator,
            ));
        }
        guard.check(step)?;
        self.commands += 1;
        write_line(&mut self.io, line, &self.limits, guard, step).await
    }

    pub(crate) async fn read_reply(
        &mut self,
        guard: &Guard<'_>,
        step: FtpStep,
    ) -> Result<Reply, FtpError> {
        read_reply(
            &mut self.reader,
            &mut self.io,
            &self.limits,
            guard,
            step,
            &mut self.read_budget,
        )
        .await
    }

    pub(crate) async fn command(
        &mut self,
        line: &[u8],
        guard: &Guard<'_>,
        step: FtpStep,
    ) -> Result<Reply, FtpError> {
        self.send(line, guard, step).await?;
        self.read_reply(guard, step).await
    }

    /// Writes `prefix` + secret from one zeroized buffer; the line is never
    /// retained, formatted or logged.
    async fn secret_command(
        &mut self,
        prefix: &[u8],
        secret: &[u8],
        guard: &Guard<'_>,
        step: FtpStep,
    ) -> Result<Reply, FtpError> {
        let mut line = Zeroizing::new(Vec::with_capacity(prefix.len() + secret.len()));
        line.extend_from_slice(prefix);
        line.extend_from_slice(secret);
        write_line(&mut self.io, &line, &self.limits, guard, step).await?;
        drop(line);
        self.read_reply(guard, step).await
    }

    pub(crate) async fn feat(&mut self, guard: &Guard<'_>) -> Result<Feat, FtpError> {
        let reply = self.command(b"FEAT", guard, FtpStep::Feat).await?;
        let feat = if reply.code == 211 {
            Feat {
                implemented: true,
                mlst: reply.text.split(|byte| *byte == b'\n').skip(1).any(|line| {
                    let line = line.trim_ascii_start();
                    line.len() >= 4 && line[..4].eq_ignore_ascii_case(b"MLST")
                }),
                size: reply
                    .text
                    .split(|byte| *byte == b'\n')
                    .skip(1)
                    .any(|line| line.trim_ascii().eq_ignore_ascii_case(b"SIZE")),
            }
        } else {
            // RFC 2389: refusing FEAT does not prove an extension is absent.
            Feat {
                implemented: false,
                mlst: false,
                size: false,
            }
        };
        self.facts.feat = Some(feat);
        Ok(feat)
    }

    /// The Mounted Root Check's MLST probe of `path` (RFC 3659 §7.2). The one
    /// fact line repeats the path; the check's Driver bounds its reply lines
    /// like MLSD lines (`FtpProtocolLimits::for_mlst_probe`), so a Mount path
    /// at its limit still fits.
    pub(crate) async fn mlst(&mut self, path: &[u8], guard: &Guard<'_>) -> Result<Reply, FtpError> {
        let mut line = Vec::with_capacity(5 + path.len());
        line.extend_from_slice(b"MLST ");
        line.extend_from_slice(path);
        self.command(&line, guard, FtpStep::Mlst).await
    }

    pub(crate) async fn binary_type(&mut self, guard: &Guard<'_>) -> Result<Reply, FtpError> {
        self.command(b"TYPE I", guard, FtpStep::Type).await
    }

    pub(crate) async fn size(&mut self, path: &[u8], guard: &Guard<'_>) -> Result<Reply, FtpError> {
        let mut line = Vec::with_capacity(5 + path.len());
        line.extend_from_slice(b"SIZE ");
        line.extend_from_slice(path);
        self.command(&line, guard, FtpStep::Size).await
    }

    /// A captured copy requires actual resumption and the authenticated
    /// control leaf (rustls retains its certificate on a resumed session).
    /// Both connections use the same per-operation LeafVerifier and cache.
    pub(super) fn resumed_data(&self, data: &TlsStream<MeteredTcp>) -> bool {
        let control = self
            .io
            .get_ref()
            .1
            .peer_certificates()
            .and_then(|certs| certs.first());
        let connection = data.get_ref().1;
        connection.handshake_kind() == Some(rustls::HandshakeKind::Resumed)
            && control.is_some()
            && control
                == connection
                    .peer_certificates()
                    .and_then(|certs| certs.first())
    }

    /// EPSV first; PASV only when EPSV is not implemented and the peer is
    /// IPv4. Either way the data address is the control peer's IP.
    pub(crate) async fn open_passive(
        &mut self,
        policy: PassivePolicy,
        guard: &Guard<'_>,
    ) -> Result<(SocketAddr, PassiveFacts), FtpError> {
        let mut facts = PassiveFacts::default();
        if policy != PassivePolicy::PasvOnly {
            let reply = self.command(b"EPSV", guard, FtpStep::Epsv).await?;
            facts.epsv_reply = Some(reply.code);
            if reply.code == 229 {
                let port = parse_epsv(&reply.text).ok_or(FtpError::protocol(
                    FtpDetail::PassiveMalformed(FtpStep::Epsv),
                ))?;
                let address = SocketAddr::new(self.peer.ip(), port);
                facts.mode = Some(PassiveMode::Epsv);
                facts.data_address = Some(address);
                return Ok((address, facts));
            }
            if policy == PassivePolicy::EpsvOnly || !matches!(reply.code, 500 | 501 | 502 | 504) {
                return Err(FtpError::reply(FtpStep::Epsv, reply.code));
            }
        }
        let IpAddr::V4(peer) = self.peer.ip() else {
            return Err(FtpError::new(
                BrowserErrorCode::UnsupportedPath,
                FtpDetail::PassiveUnavailableOnIpv6,
            ));
        };
        let reply = self.command(b"PASV", guard, FtpStep::Pasv).await?;
        if reply.code != 227 {
            return Err(FtpError::reply(FtpStep::Pasv, reply.code));
        }
        let (advertised, port) = parse_pasv(&reply.text).ok_or(FtpError::protocol(
            FtpDetail::PassiveMalformed(FtpStep::Pasv),
        ))?;
        // The advertised host is evidence only; the data connection always
        // goes to the authenticated control peer.
        let address = SocketAddr::new(IpAddr::V4(peer), port);
        facts.mode = Some(PassiveMode::Pasv);
        facts.pasv_advertised = Some(advertised);
        facts.advertised_differs_from_peer = advertised != peer;
        facts.data_address = Some(address);
        Ok((address, facts))
    }

    /// QUIT, its reply, then our TLS `close_notify`; bounded by `guard` and
    /// the cleanup `budget`. Returns the reply code and the bytes read for it.
    pub(crate) async fn quit(
        mut self,
        guard: &Guard<'_>,
        budget: &mut CleanupBudget,
    ) -> (Option<u16>, u64) {
        let code = if budget.spend_call() {
            self.set_read_budget(budget.bytes);
            let code = match self.command(b"QUIT", guard, FtpStep::Quit).await {
                Ok(reply) => Some(reply.code),
                Err(_) => None,
            };
            budget.bytes = self.read_budget();
            code
        } else {
            None
        };
        let _ = guard
            .run(
                FtpStep::Quit,
                self.limits.data_close_timeout,
                self.io.shutdown(),
            )
            .await;
        (code, self.take_source_bytes())
    }
}

/// `229 Entering Extended Passive Mode (|||port|)` (RFC 2428 §3). The
/// network-address fields must be empty: a server cannot redirect here.
pub(crate) fn parse_epsv(text: &[u8]) -> Option<u16> {
    let open = text.iter().position(|byte| *byte == b'(')?;
    let rest = &text[open + 1..];
    let delimiter = *rest.first()?;
    if !(33..=126).contains(&delimiter) || delimiter.is_ascii_digit() {
        return None;
    }
    if rest.get(1) != Some(&delimiter) || rest.get(2) != Some(&delimiter) {
        return None;
    }
    let digits = &rest[3..];
    let end = digits.iter().position(|byte| *byte == delimiter)?;
    if digits.get(end + 1) != Some(&b')') || end == 0 || end > 5 {
        return None;
    }
    if !digits[..end].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let port = digits[..end]
        .iter()
        .fold(0u32, |port, digit| port * 10 + u32::from(digit - b'0'));
    u16::try_from(port).ok().filter(|port| *port != 0)
}

/// `227 Entering Passive Mode (h1,h2,h3,h4,p1,p2)`.
pub(crate) fn parse_pasv(text: &[u8]) -> Option<(Ipv4Addr, u16)> {
    let body = text.get(4..)?;
    let start = body.iter().position(u8::is_ascii_digit)?;
    let mut numbers = [0u16; 6];
    let mut index = 0;
    let mut current: Option<u16> = None;
    for byte in &body[start..] {
        match byte {
            b'0'..=b'9' => {
                let value = current.unwrap_or(0) * 10 + u16::from(byte - b'0');
                if value > 255 {
                    return None;
                }
                current = Some(value);
            }
            b',' if index < 5 => {
                numbers[index] = current.take()?;
                index += 1;
            }
            _ => break,
        }
    }
    if index != 5 {
        return None;
    }
    numbers[5] = current?;
    let octet = |index: usize| u8::try_from(numbers[index]).ok();
    let ip = Ipv4Addr::new(octet(0)?, octet(1)?, octet(2)?, octet(3)?);
    let port = numbers[4] * 256 + numbers[5];
    (port != 0).then_some((ip, port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_epsv_strictly() {
        assert_eq!(
            parse_epsv(b"229 Entering Extended Passive Mode (|||30001|)"),
            Some(30001)
        );
        assert_eq!(parse_epsv(b"229 ok (!!!2121!)"), Some(2121));
        assert_eq!(parse_epsv(b"229 ok (|||0|)"), None);
        assert_eq!(parse_epsv(b"229 ok (|||70000|)"), None);
        assert_eq!(parse_epsv(b"229 ok (||1.2.3.4|21|)"), None);
        assert_eq!(parse_epsv(b"229 ok (|1|10.0.0.1|21|)"), None);
        assert_eq!(parse_epsv(b"229 ok (|||21"), None);
        assert_eq!(parse_epsv(b"229 ok (|||+21|)"), None);
    }

    #[test]
    fn parses_pasv_and_keeps_the_advertised_host_separate() {
        assert_eq!(
            parse_pasv(b"227 Entering Passive Mode (127,0,0,2,117,49)."),
            Some((Ipv4Addr::new(127, 0, 0, 2), 30001))
        );
        assert_eq!(
            parse_pasv(b"227 =10,1,2,3,4,5"),
            Some((Ipv4Addr::new(10, 1, 2, 3), 1029))
        );
        assert_eq!(parse_pasv(b"227 (1,2,3,4,5)"), None);
        assert_eq!(parse_pasv(b"227 (1,2,3,4,5,256)"), None);
        assert_eq!(parse_pasv(b"227 (1,2,3,4,0,0)"), None);
    }
}
