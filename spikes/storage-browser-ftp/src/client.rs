//! Hand-written minimal read-only FTPS client on tokio + tokio-rustls.
//!
//! Type-state is the policy: a [`Session`] only exists after a verified TLS
//! control connection plus `PBSZ 0`/`PROT P`, and credentials can only be sent
//! by `Session::connect`, after that point. There is no plaintext login API and
//! no fallback from a refused `AUTH TLS`.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Notify;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::evidence::{Completeness, DataEnd, StopReason, classify, reported_total};
use crate::limits::{Limits, PassBudget};
use crate::mlsd::{Entry, Item, LineSplitter, ParseCounters, Parsed, parse_line};
use crate::reply::{Reply, ReplyError, ReplyReader};
use crate::tls::TlsFacts;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TlsMode {
    /// `AUTH TLS` on a plain control connection (RFC 4217).
    Explicit,
    /// TLS from the first byte (port 990 convention).
    Implicit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PassivePolicy {
    /// EPSV; PASV only when EPSV is not implemented (500/501/502/504).
    EpsvThenPasv,
    EpsvOnly,
    /// Test hook: force PASV to observe the advertised address.
    PasvOnly,
}

/// Bytes overwritten on drop. Best effort: it does not chase copies made by
/// the TLS stack or the kernel.
pub struct Secret(Vec<u8>);

impl Secret {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.fill(0);
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

pub struct Credentials {
    pub user: Vec<u8>,
    pub password: Secret,
}

#[derive(Clone, Debug)]
pub struct Endpoint {
    pub addr: SocketAddr,
    pub server_name: ServerName<'static>,
    pub mode: TlsMode,
}

#[derive(Debug)]
pub enum FtpError {
    Connect(String),
    Timeout(&'static str),
    Reply(&'static str, ReplyError),
    Greeting(Reply),
    /// `AUTH TLS` was refused. The connection is dropped; nothing else is sent.
    AuthTlsRefused(Reply),
    /// Plaintext bytes followed the 234 reply (response injection guard).
    PlaintextAfterAuth(usize),
    TlsHandshake(String),
    DataProtectionRefused(Reply),
    LoginRefused(Reply),
    InvalidArgument,
    PassiveRefused(Reply),
    PassiveMalformed(Reply),
    DataConnect(String),
    Io(String),
}

impl fmt::Display for FtpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(kind) => write!(f, "connect failed: {kind}"),
            Self::Timeout(step) => write!(f, "timeout during {step}"),
            Self::Reply(step, error) => write!(f, "{step}: {error}"),
            Self::Greeting(reply) => write!(f, "unexpected greeting {reply:?}"),
            Self::AuthTlsRefused(reply) => write!(f, "AUTH TLS refused: {reply:?}"),
            Self::PlaintextAfterAuth(bytes) => {
                write!(f, "{bytes} plaintext bytes followed the AUTH TLS reply")
            }
            Self::TlsHandshake(error) => write!(f, "TLS handshake failed: {error}"),
            Self::DataProtectionRefused(reply) => write!(f, "PBSZ/PROT P refused: {reply:?}"),
            Self::LoginRefused(reply) => write!(f, "login refused: {reply:?}"),
            Self::InvalidArgument => f.write_str("argument contains CR, LF or NUL"),
            Self::PassiveRefused(reply) => write!(f, "passive mode refused: {reply:?}"),
            Self::PassiveMalformed(reply) => write!(f, "malformed passive reply: {reply:?}"),
            Self::DataConnect(kind) => write!(f, "data connect failed: {kind}"),
            Self::Io(kind) => write!(f, "control I/O failed: {kind}"),
        }
    }
}

#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "harness", derive(serde::Serialize))]
pub struct SessionEvidence {
    pub greeting: String,
    pub auth_reply: Option<String>,
    pub control_tls: TlsFacts,
    pub pbsz_reply: String,
    pub prot_reply: String,
    pub login_reply: String,
}

#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "harness", derive(serde::Serialize))]
pub struct PassiveEvidence {
    pub mode: String,
    pub epsv_reply: Option<u16>,
    /// The address a PASV reply advertised; never connected to.
    pub pasv_advertised: Option<String>,
    pub pasv_address_differs_from_control_peer: bool,
    pub data_addr: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "harness", derive(serde::Serialize))]
pub enum ControlState {
    /// The reply stream is known to be in step (completion read, or the NOOP
    /// sentinel answered after an abort).
    Synced,
    /// Protocol state unknown: the connection must be retired.
    Unknown(String),
}

#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "harness", derive(serde::Serialize))]
pub struct AbortSettlement {
    /// Replies read after `ABOR`, before the NOOP sentinel.
    pub abort_replies: Vec<(u16, String)>,
    /// Replies read after `NOOP` (the last one is 200 when synced).
    pub sentinel_replies: Vec<(u16, String)>,
    pub noop_synced: bool,
    pub elapsed_ms: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listing {
    /// RFC 3659 machine listing, parsed.
    Mlsd,
    /// Unqualified LIST, lines counted only (vsftpd has no MLSD).
    ListLinesOnly,
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "harness", derive(serde::Serialize))]
pub struct PassReport {
    pub command: String,
    pub passive: PassiveEvidence,
    pub preliminary: Option<(u16, String)>,
    pub completion: Option<(u16, String)>,
    pub data_tls: Option<TlsFacts>,
    pub data_end: DataEnd,
    #[cfg_attr(feature = "harness", serde(skip))]
    pub counters: ParseCounters,
    pub entries: u64,
    pub lines: u64,
    pub cdir_pdir: u64,
    pub client_skipped: u64,
    pub non_utf8_names: u64,
    pub data_bytes: u64,
    pub completeness: Completeness,
    pub reported_total: Option<u64>,
    pub elapsed_ms: f64,
    pub first_batch_ms: Option<f64>,
    pub abort: Option<AbortSettlement>,
    pub control_state: ControlState,
    pub error: Option<String>,
}

/// Cloneable cancellation handle, independent of the borrowed Session.
#[derive(Clone, Default)]
pub struct CancelToken(Arc<(AtomicBool, Notify)>);

impl CancelToken {
    pub fn cancel(&self) {
        self.0.0.store(true, Ordering::SeqCst);
        self.0.1.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.0.load(Ordering::SeqCst)
    }
}

pub struct Session {
    io: TlsStream<TcpStream>,
    reader: ReplyReader,
    peer: SocketAddr,
    tls: Arc<rustls::ClientConfig>,
    server_name: ServerName<'static>,
    limits: Limits,
    pub passive: PassivePolicy,
    pub evidence: SessionEvidence,
}

fn check_argument(bytes: &[u8]) -> Result<(), FtpError> {
    if bytes.iter().any(|byte| matches!(byte, b'\r' | b'\n' | 0)) {
        Err(FtpError::InvalidArgument)
    } else {
        Ok(())
    }
}

async fn write_line<W: AsyncWrite + Unpin>(io: &mut W, line: &[u8]) -> Result<(), FtpError> {
    let mut buffer = Vec::with_capacity(line.len() + 2);
    buffer.extend_from_slice(line);
    buffer.extend_from_slice(b"\r\n");
    let result = io.write_all(&buffer).await;
    buffer.fill(0);
    result.map_err(|error| FtpError::Io(error.kind().to_string()))?;
    io.flush()
        .await
        .map_err(|error| FtpError::Io(error.kind().to_string()))
}

async fn read_reply<R: AsyncRead + Unpin>(
    reader: &mut ReplyReader,
    io: &mut R,
    limits: &Limits,
    step: &'static str,
) -> Result<Reply, FtpError> {
    timeout(limits.reply_timeout, reader.read_reply(io, limits))
        .await
        .map_err(|_| FtpError::Timeout(step))?
        .map_err(|error| FtpError::Reply(step, error))
}

fn lossy(reply: &Reply) -> String {
    reply.text_lossy()
}

impl Session {
    pub async fn connect(
        endpoint: &Endpoint,
        tls: Arc<rustls::ClientConfig>,
        credentials: &Credentials,
        limits: &Limits,
        passive: PassivePolicy,
    ) -> Result<Self, FtpError> {
        check_argument(&credentials.user)?;
        check_argument(&credentials.password.0)?;
        let tcp = timeout(limits.connect_timeout, TcpStream::connect(endpoint.addr))
            .await
            .map_err(|_| FtpError::Timeout("connect"))?
            .map_err(|error| FtpError::Connect(error.kind().to_string()))?;
        tcp.set_nodelay(true).ok();
        let peer = tcp
            .peer_addr()
            .map_err(|error| FtpError::Connect(error.kind().to_string()))?;
        let connector = TlsConnector::from(tls.clone());
        let mut evidence = SessionEvidence::default();
        let (mut io, mut reader) = match endpoint.mode {
            TlsMode::Explicit => {
                let mut tcp = tcp;
                let mut plain = ReplyReader::new(limits);
                let greeting = read_reply(&mut plain, &mut tcp, limits, "greeting").await?;
                evidence.greeting = lossy(&greeting);
                if greeting.code != 220 {
                    return Err(FtpError::Greeting(greeting));
                }
                write_line(&mut tcp, b"AUTH TLS").await?;
                let auth = read_reply(&mut plain, &mut tcp, limits, "AUTH TLS").await?;
                evidence.auth_reply = Some(lossy(&auth));
                if auth.code != 234 {
                    // No fallback: the plain stream is dropped here.
                    return Err(FtpError::AuthTlsRefused(auth));
                }
                if plain.buffered() != 0 {
                    return Err(FtpError::PlaintextAfterAuth(plain.buffered()));
                }
                let io = timeout(
                    limits.tls_timeout,
                    connector.connect(endpoint.server_name.clone(), tcp),
                )
                .await
                .map_err(|_| FtpError::Timeout("control TLS handshake"))?
                .map_err(|error| FtpError::TlsHandshake(error.to_string()))?;
                (io, ReplyReader::new(limits))
            }
            TlsMode::Implicit => {
                let mut io = timeout(
                    limits.tls_timeout,
                    connector.connect(endpoint.server_name.clone(), tcp),
                )
                .await
                .map_err(|_| FtpError::Timeout("control TLS handshake"))?
                .map_err(|error| FtpError::TlsHandshake(error.to_string()))?;
                let mut reader = ReplyReader::new(limits);
                let greeting = read_reply(&mut reader, &mut io, limits, "greeting").await?;
                evidence.greeting = lossy(&greeting);
                if greeting.code != 220 {
                    return Err(FtpError::Greeting(greeting));
                }
                (io, reader)
            }
        };
        evidence.control_tls = TlsFacts::of(io.get_ref().1);
        write_line(&mut io, b"PBSZ 0").await?;
        let pbsz = read_reply(&mut reader, &mut io, limits, "PBSZ").await?;
        evidence.pbsz_reply = lossy(&pbsz);
        if pbsz.code != 200 {
            return Err(FtpError::DataProtectionRefused(pbsz));
        }
        write_line(&mut io, b"PROT P").await?;
        let prot = read_reply(&mut reader, &mut io, limits, "PROT").await?;
        evidence.prot_reply = lossy(&prot);
        if prot.code != 200 {
            return Err(FtpError::DataProtectionRefused(prot));
        }
        // Credentials only ever travel on this verified TLS connection.
        let mut line = b"USER ".to_vec();
        line.extend_from_slice(&credentials.user);
        write_line(&mut io, &line).await?;
        let user = read_reply(&mut reader, &mut io, limits, "USER").await?;
        let login = match user.code {
            230 => user,
            331 => {
                let mut line = b"PASS ".to_vec();
                line.extend_from_slice(&credentials.password.0);
                let written = write_line(&mut io, &line).await;
                line.fill(0);
                written?;
                let pass = read_reply(&mut reader, &mut io, limits, "PASS").await?;
                if pass.code != 230 && pass.code != 202 {
                    return Err(FtpError::LoginRefused(pass));
                }
                pass
            }
            _ => return Err(FtpError::LoginRefused(user)),
        };
        evidence.login_reply = lossy(&login);
        Ok(Self {
            io,
            reader,
            peer,
            tls,
            server_name: endpoint.server_name.clone(),
            limits: limits.clone(),
            passive,
            evidence,
        })
    }

    pub async fn command(&mut self, line: &[u8]) -> Result<Reply, FtpError> {
        check_argument(line)?;
        write_line(&mut self.io, line).await?;
        read_reply(&mut self.reader, &mut self.io, &self.limits, "command").await
    }

    /// FEAT lines, and whether MLST/MLSD is advertised.
    pub async fn feat(&mut self) -> Result<(Vec<String>, bool), FtpError> {
        let reply = self.command(b"FEAT").await?;
        if reply.code != 211 {
            return Ok((vec![lossy(&reply)], false));
        }
        let lines: Vec<String> = reply
            .text
            .split(|byte| *byte == b'\n')
            .map(|line| String::from_utf8_lossy(line).trim().to_string())
            .collect();
        let mlst = lines
            .iter()
            .any(|line| line.to_ascii_uppercase().starts_with("MLST"));
        Ok((lines, mlst))
    }

    async fn open_passive(&mut self) -> Result<(SocketAddr, PassiveEvidence), FtpError> {
        let mut evidence = PassiveEvidence::default();
        if self.passive != PassivePolicy::PasvOnly {
            let reply = self.command(b"EPSV").await?;
            evidence.epsv_reply = Some(reply.code);
            if reply.code == 229 {
                let port = parse_epsv(&reply.text).ok_or(FtpError::PassiveMalformed(reply))?;
                let addr = SocketAddr::new(self.peer.ip(), port);
                evidence.mode = "EPSV".into();
                evidence.data_addr = addr.to_string();
                return Ok((addr, evidence));
            }
            if self.passive == PassivePolicy::EpsvOnly
                || !matches!(reply.code, 500 | 501 | 502 | 504)
            {
                return Err(FtpError::PassiveRefused(reply));
            }
        }
        if !self.peer.is_ipv4() {
            return Err(FtpError::InvalidArgument);
        }
        let reply = self.command(b"PASV").await?;
        if reply.code != 227 {
            return Err(FtpError::PassiveRefused(reply));
        }
        let (advertised, port) =
            parse_pasv(&reply.text).ok_or_else(|| FtpError::PassiveMalformed(reply.clone()))?;
        // The advertised host is evidence only; the data connection always
        // goes to the authenticated control peer.
        let addr = SocketAddr::new(self.peer.ip(), port);
        evidence.mode = "PASV".into();
        evidence.pasv_advertised = Some(advertised.to_string());
        evidence.pasv_address_differs_from_control_peer = IpAddr::V4(advertised) != self.peer.ip();
        evidence.data_addr = addr.to_string();
        Ok((addr, evidence))
    }

    /// One listing pass. Entries are handed to `sink` in bounded batches and
    /// never accumulated here.
    pub async fn list_pass(
        &mut self,
        listing: Listing,
        path: &[u8],
        budget: &PassBudget,
        cancel: &CancelToken,
        sink: &mut (dyn FnMut(&[Entry]) + Send),
    ) -> Result<PassReport, FtpError> {
        check_argument(path)?;
        let started = Instant::now();
        let (addr, passive) = self.open_passive().await?;
        let data_tcp = timeout(self.limits.connect_timeout, TcpStream::connect(addr))
            .await
            .map_err(|_| FtpError::Timeout("data connect"))?
            .map_err(|error| FtpError::DataConnect(error.kind().to_string()))?;
        data_tcp.set_nodelay(true).ok();
        let verb: &[u8] = match listing {
            Listing::Mlsd => b"MLSD",
            Listing::ListLinesOnly => b"LIST",
        };
        let mut command = verb.to_vec();
        if !path.is_empty() {
            command.push(b' ');
            command.extend_from_slice(path);
        }
        let mut report = PassReport {
            command: String::from_utf8_lossy(&command).into_owned(),
            passive,
            preliminary: None,
            completion: None,
            data_tls: None,
            data_end: DataEnd::Error("not started".into()),
            counters: ParseCounters::default(),
            entries: 0,
            lines: 0,
            cdir_pdir: 0,
            client_skipped: 0,
            non_utf8_names: 0,
            data_bytes: 0,
            completeness: Completeness::Unknown("not started".into()),
            reported_total: None,
            elapsed_ms: 0.0,
            first_batch_ms: None,
            abort: None,
            control_state: ControlState::Synced,
            error: None,
        };
        write_line(&mut self.io, &command).await?;

        // The data handshake runs while the preliminary reply is awaited:
        // some servers accept TLS before sending 150, others after.
        let connector = TlsConnector::from(self.tls.clone());
        let server_name = self.server_name.clone();
        let tls_timeout = self.limits.tls_timeout;
        let handshake = tokio::spawn(async move {
            timeout(tls_timeout, connector.connect(server_name, data_tcp)).await
        });
        let preliminary = read_reply(
            &mut self.reader,
            &mut self.io,
            &self.limits,
            "preliminary reply",
        )
        .await;
        let preliminary = match preliminary {
            Ok(reply) => reply,
            Err(error) => {
                handshake.abort();
                report.error = Some(error.to_string());
                report.control_state = ControlState::Unknown("no preliminary reply".into());
                report.completeness = Completeness::Unknown("no preliminary reply".into());
                return Ok(self.finish_report(report, started));
            }
        };
        report.preliminary = Some((preliminary.code, lossy(&preliminary)));
        if !preliminary.is_preliminary() {
            handshake.abort();
            report.data_end = DataEnd::Error("no data transfer".into());
            report.completeness = if preliminary.class() >= 4 {
                Completeness::Failed {
                    code: preliminary.code,
                }
            } else {
                Completeness::Unknown("completion without a preliminary reply".into())
            };
            return Ok(self.finish_report(report, started));
        }
        let mut data = match handshake.await {
            Ok(Ok(Ok(stream))) => stream,
            Ok(Ok(Err(error))) => {
                let error = format!("data TLS handshake failed: {error}");
                report.error = Some(error.clone());
                report.data_end = DataEnd::Error(error);
                self.read_completion(&mut report).await;
                return Ok(self.finish_report(report, started));
            }
            other => {
                let error = if other.is_ok() {
                    "data TLS handshake timeout".to_string()
                } else {
                    "data TLS task failed".to_string()
                };
                report.error = Some(error.clone());
                report.data_end = DataEnd::Error(error);
                self.read_completion(&mut report).await;
                return Ok(self.finish_report(report, started));
            }
        };
        report.data_tls = Some(TlsFacts::of(data.get_ref().1));

        let mut splitter = LineSplitter::new(&self.limits);
        let mut counters = ParseCounters::default();
        let mut batch: Vec<Entry> = Vec::with_capacity(self.limits.batch_entries);
        let deadline = started + budget.deadline;
        let data_end = 'stream: loop {
            while let Some(item) = splitter.next_item() {
                match (listing, item) {
                    (_, Item::Oversized) => {
                        counters.lines += 1;
                        counters.oversized_lines += 1;
                    }
                    (Listing::ListLinesOnly, Item::Line(_)) => {
                        counters.lines += 1;
                    }
                    (Listing::Mlsd, Item::Line(line)) => {
                        if let Parsed::Entry(entry) = parse_line(line, &self.limits, &mut counters)
                        {
                            batch.push(entry);
                            if batch.len() == self.limits.batch_entries {
                                sink(&batch);
                                batch.clear();
                                report
                                    .first_batch_ms
                                    .get_or_insert(started.elapsed().as_secs_f64() * 1e3);
                            }
                        }
                    }
                }
                if counters.entries >= budget.max_entries {
                    break 'stream DataEnd::StoppedByClient(StopReason::EntryBudget);
                }
            }
            if splitter.bytes_read >= budget.max_data_bytes {
                break DataEnd::StoppedByClient(StopReason::ByteBudget);
            }
            let now = Instant::now();
            if now >= deadline {
                break DataEnd::StoppedByClient(StopReason::Deadline);
            }
            let notified = cancel.0.1.notified();
            if cancel.is_cancelled() {
                break DataEnd::StoppedByClient(StopReason::Cancelled);
            }
            let wait = self.limits.data_idle_timeout.min(deadline - now);
            tokio::select! {
                read = timeout(wait, splitter.fill(&mut data)) => match read {
                    Err(_) if Instant::now() >= deadline => {
                        break DataEnd::StoppedByClient(StopReason::Deadline)
                    }
                    Err(_) => break DataEnd::IdleTimeout,
                    Ok(Ok(0)) => break DataEnd::TlsCloseNotify,
                    Ok(Ok(_)) => {}
                    Ok(Err(error)) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                        break DataEnd::TlsUnauthenticatedEof
                    }
                    Ok(Err(error)) => break DataEnd::Error(error.kind().to_string()),
                },
                () = notified => break DataEnd::StoppedByClient(StopReason::Cancelled),
            }
        };
        if !batch.is_empty() {
            sink(&batch);
            report
                .first_batch_ms
                .get_or_insert(started.elapsed().as_secs_f64() * 1e3);
            batch.clear();
        }
        let ended = matches!(
            data_end,
            DataEnd::TlsCloseNotify | DataEnd::TlsUnauthenticatedEof
        );
        if ended && splitter.residual() {
            counters.lines += 1;
            counters.unterminated_tail += 1;
        }
        report.data_bytes = splitter.bytes_read;
        report.data_end = data_end.clone();
        report.counters = counters;
        if let DataEnd::StoppedByClient(_) = data_end {
            let settlement = self.abort_transfer(data).await;
            report.control_state = if settlement.noop_synced {
                ControlState::Synced
            } else {
                ControlState::Unknown("abort did not settle".into())
            };
            report.abort = Some(settlement);
        } else {
            // Polite close; a failure here does not change the evidence.
            let _ = timeout(Duration::from_secs(1), data.shutdown()).await;
            drop(data);
            self.read_completion(&mut report).await;
        }
        Ok(self.finish_report(report, started))
    }

    async fn read_completion(&mut self, report: &mut PassReport) {
        match read_reply(&mut self.reader, &mut self.io, &self.limits, "completion").await {
            Ok(reply) => {
                report.reported_total = reported_total(&reply.text);
                report.completion = Some((reply.code, lossy(&reply)));
            }
            Err(error) => {
                report.error.get_or_insert(error.to_string());
                report.control_state = ControlState::Unknown("no completion reply".into());
            }
        }
    }

    fn finish_report(&self, mut report: PassReport, started: Instant) -> PassReport {
        // Only a started transfer (1xx) is classified from its data end and
        // completion reply; earlier outcomes were set where they happened.
        if report
            .preliminary
            .as_ref()
            .is_some_and(|(code, _)| *code < 200)
        {
            let completion = report
                .completion
                .as_ref()
                .map(|(code, text)| (*code, Some(text.as_bytes())));
            report.completeness = classify(&report.data_end, completion, &report.counters);
        }
        report.entries = report.counters.entries;
        report.lines = report.counters.lines;
        report.cdir_pdir = report.counters.cdir_pdir;
        report.client_skipped = report.counters.client_skipped();
        report.non_utf8_names = report.counters.non_utf8_names;
        report.elapsed_ms = started.elapsed().as_secs_f64() * 1e3;
        report
    }

    /// Cancellation settlement: close the data connection first (a blocked
    /// server write then fails), send ABOR, read its replies, then require
    /// the NOOP sentinel before calling the control state known.
    async fn abort_transfer(&mut self, data: TlsStream<TcpStream>) -> AbortSettlement {
        let started = Instant::now();
        let deadline = tokio::time::Instant::now() + self.limits.abort_drain_timeout;
        drop(data);
        let mut settlement = AbortSettlement::default();
        if write_line(&mut self.io, b"ABOR").await.is_err() {
            settlement.elapsed_ms = started.elapsed().as_secs_f64() * 1e3;
            return settlement;
        }
        for _ in 0..4 {
            match tokio::time::timeout_at(
                deadline,
                self.reader.read_reply(&mut self.io, &self.limits),
            )
            .await
            {
                Ok(Ok(reply)) => {
                    let terminal = reply.class() == 2 || reply.class() == 5;
                    settlement.abort_replies.push((reply.code, lossy(&reply)));
                    if terminal {
                        break;
                    }
                }
                _ => {
                    settlement.elapsed_ms = started.elapsed().as_secs_f64() * 1e3;
                    return settlement;
                }
            }
        }
        if write_line(&mut self.io, b"NOOP").await.is_ok() {
            for _ in 0..4 {
                match tokio::time::timeout_at(
                    deadline,
                    self.reader.read_reply(&mut self.io, &self.limits),
                )
                .await
                {
                    Ok(Ok(reply)) => {
                        let synced = reply.code == 200;
                        settlement
                            .sentinel_replies
                            .push((reply.code, lossy(&reply)));
                        if synced {
                            settlement.noop_synced = true;
                            break;
                        }
                    }
                    _ => break,
                }
            }
        }
        settlement.elapsed_ms = started.elapsed().as_secs_f64() * 1e3;
        settlement
    }

    /// QUIT, best-effort 221, TLS close_notify, close.
    pub async fn quit(mut self) -> Option<u16> {
        let quit_timeout = self.limits.quit_timeout;
        let code = timeout(quit_timeout, async {
            write_line(&mut self.io, b"QUIT").await.ok()?;
            self.reader
                .read_reply(&mut self.io, &self.limits)
                .await
                .ok()
                .map(|reply| reply.code)
        })
        .await
        .unwrap_or_default();
        let _ = timeout(quit_timeout, self.io.shutdown()).await;
        code
    }

    /// Drop the connection without further protocol (unknown state).
    pub fn retire(self) {}
}

/// `229 Entering Extended Passive Mode (|||port|)` (RFC 2428 section 3).
pub fn parse_epsv(text: &[u8]) -> Option<u16> {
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
    let port: u32 = std::str::from_utf8(&digits[..end]).ok()?.parse().ok()?;
    u16::try_from(port).ok().filter(|port| *port != 0)
}

/// `227 Entering Passive Mode (h1,h2,h3,h4,p1,p2)`.
pub fn parse_pasv(text: &[u8]) -> Option<(Ipv4Addr, u16)> {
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
    let ip = Ipv4Addr::new(
        numbers[0] as u8,
        numbers[1] as u8,
        numbers[2] as u8,
        numbers[3] as u8,
    );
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
        assert_eq!(parse_epsv(b"229 ok (|||21"), None);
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
