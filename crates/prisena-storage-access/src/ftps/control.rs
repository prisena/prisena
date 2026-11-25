//! TLS-only control and passive data paths for one FTPS operation.

mod capture;
pub use capture::{FtpsCopy, FtpsCopyRequest, FtpsModifiedTime};

use std::ffi::OsString;
use std::future::Future;
use std::io;
use std::net::{SocketAddr, SocketAddrV4, ToSocketAddrs};
use std::os::unix::ffi::OsStringExt;
use std::sync::Arc;
use std::time::Duration;

use rustls::ClientConfig;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{Instant, timeout_at};
use tokio_rustls::{TlsConnector, client::TlsStream};
use zeroize::Zeroizing;

use crate::{
    DirectoryBatch, EntryKind, EntryObservation, EntryStat, FtpsFailure, IoContext, LimitAxis,
    RemoteEntryAttributes, SignInPermit, StorageFailure,
};

use super::browse::{
    BROWSE_WINDOW_ENTRIES, FtpsBrowseAdmission, FtpsBrowseTicket, FtpsCleanupStep,
    FtpsDirectoryEnd, WindowDelivery,
};
use super::limits::Limits;
use super::mlsd::{self, Entry, Item, LineSplitter, ParseCounters, Parsed};
use super::passive::{parse_epsv, parse_pasv};
use super::reply::{Reply, ReplyError, ReplyReader};
use super::socket::{MeteredTcp, WireMeter};
use super::{
    CertificateDecision, DirectoryFacts, FtpsBindingSource, FtpsEndpoint, FtpsMode, FtpsPassword,
    tls,
};

pub(super) struct ControlSession {
    control: TlsStream<MeteredTcp>,
    replies: ReplyReader,
    limits: Limits,
    peer: SocketAddr,
    name: ServerName<'static>,
    tls: Arc<ClientConfig>,
    wire: Arc<WireMeter>,
    synchronized: bool,
    transfer_open: bool,
    size_offered: bool,
}

impl ControlSession {
    pub(super) async fn connect(
        endpoint: &FtpsEndpoint,
        pin: Option<[u8; 32]>,
        password: Option<FtpsPassword>,
        source: &Arc<dyn FtpsBindingSource>,
        io: &IoContext,
        wire: Arc<WireMeter>,
        reserve_attempt: bool,
    ) -> Result<Self, StorageFailure> {
        let slot = io.reserve_sign_in().await?;
        let owner = Arc::clone(source);
        io.run_blocking(move |work| owner.authorize_connect(work.session_key(), pin))
            .await?;
        let sign_in = io.debit_sign_in(slot, reserve_attempt)?;

        let limits = Limits::default();
        let socket = step(io, limits.connect_timeout, dial(endpoint, io, &sign_in)).await?;
        let peer = socket
            .peer_addr()
            .map_err(|_| StorageFailure::EndpointUnavailable)?;
        let mut stream = MeteredTcp::new(socket, Arc::clone(&wire));
        let mut replies = ReplyReader::new(&limits);
        if endpoint.mode == FtpsMode::Explicit {
            greeting(&mut stream, &mut replies, &limits, &wire, io).await?;
            send(
                &mut stream,
                b"AUTH TLS",
                None,
                limits.reply_timeout,
                &wire,
                io,
            )
            .await?;
            let reply = receive(&mut stream, &mut replies, &limits, &wire, io).await?;
            if reply.code != 234 || replies.buffered() != 0 {
                return Err(StorageFailure::Ftps(FtpsFailure::TlsRefused));
            }
        }

        let (tls, observation) = tls::operation_config(pin)?;
        let handshake = step(
            io,
            limits.tls_timeout,
            upgrade(
                stream,
                Arc::clone(&tls),
                endpoint.name.clone(),
                &wire,
                false,
            ),
        )
        .await;
        let mut matched = false;
        if let Some((certificate, decision)) = observation.take() {
            let source = Arc::clone(source);
            io.run_blocking(move |work| {
                source.observe_certificate(work.session_key(), certificate, decision)
            })
            .await?;
            matched = decision == CertificateDecision::Matched;
        }
        let mut control = handshake?;
        if !matched {
            return Err(StorageFailure::TrustChanged);
        }
        let password = password.ok_or(StorageFailure::CredentialUnavailable)?;
        if endpoint.mode == FtpsMode::Implicit {
            greeting(&mut control, &mut replies, &limits, &wire, io).await?;
        }
        let mut session = Self {
            control,
            replies,
            limits,
            peer,
            name: endpoint.name.clone(),
            tls,
            wire,
            synchronized: true,
            transfer_open: false,
            size_offered: false,
        };
        if session.command(b"PBSZ 0", None, io).await?.code != 200
            || session.command(b"PROT P", None, io).await?.code != 200
        {
            return Err(StorageFailure::Ftps(FtpsFailure::DataProtectionRefused));
        }
        let login = session
            .command(b"USER", Some(endpoint.username.as_bytes()), io)
            .await?;
        let code = if login.code == 331 {
            session
                .command(b"PASS", Some(password.value.as_bytes()), io)
                .await?
                .code
        } else {
            login.code
        };
        drop(password);
        if code != 230 {
            return Err(if (400..500).contains(&code) {
                StorageFailure::EndpointUnavailable
            } else {
                StorageFailure::Unauthorized {
                    method_mismatch: code == 332,
                }
            });
        }
        let feat = session.command(b"FEAT", None, io).await?;
        if feat.code != 211
            || !feat
                .text
                .split(|byte| *byte == b'\n')
                .any(|line| advertises(line, b"MLST"))
        {
            return Err(StorageFailure::Ftps(FtpsFailure::MachineListingUnavailable));
        }
        session.size_offered = feat
            .text
            .split(|byte| *byte == b'\n')
            .any(|line| advertises(line, b"SIZE"));
        Ok(session)
    }

    pub(super) async fn stat(
        &mut self,
        path: &[u8],
        io: &IoContext,
    ) -> Result<EntryStat, StorageFailure> {
        let reply = self.mlst(path, io).await?;
        decode_mlst(&reply, &self.limits)
    }

    async fn mlst(&mut self, path: &[u8], io: &IoContext) -> Result<Reply, StorageFailure> {
        send(
            &mut self.control,
            b"MLST",
            Some(path),
            self.limits.reply_timeout,
            &self.wire,
            io,
        )
        .await?;
        let limits = Limits {
            // A peer can repeat the entire admitted path in the MLST fact line.
            reply_line_bytes: self
                .limits
                .mlsd_line_bytes
                .max(self.limits.reply_line_bytes),
            ..self.limits.clone()
        };
        receive(
            &mut self.control,
            &mut self.replies,
            &limits,
            &self.wire,
            io,
        )
        .await
    }

    pub(super) async fn list(
        &mut self,
        path: &[u8],
        max_entries: u32,
        io: &IoContext,
    ) -> Result<DirectoryBatch, StorageFailure> {
        let mut counters = ParseCounters::default();
        let listing = self
            .transfer(path, max_entries, io, None, &mut counters)
            .await?;
        if listing.partial_limit.is_some() {
            self.abort(io).await;
        }
        Ok(listing)
    }

    pub(super) async fn stream(
        &mut self,
        path: &[u8],
        io: &IoContext,
        publish: &dyn FtpsBrowseTicket,
        window_bytes: usize,
        counters: &mut ParseCounters,
    ) -> Result<FtpsDirectoryEnd, StorageFailure> {
        let delivery = WindowDelivery::new(publish, window_bytes)?;
        let batch = self
            .transfer(path, u32::MAX, io, Some(delivery), counters)
            .await?;
        Ok(FtpsDirectoryEnd {
            partial_limit: batch.partial_limit,
            facts: batch.ftps.ok_or(StorageFailure::Internal)?,
        })
    }

    async fn transfer(
        &mut self,
        path: &[u8],
        max_entries: u32,
        io: &IoContext,
        mut delivery: Option<WindowDelivery<'_>>,
        counters: &mut ParseCounters,
    ) -> Result<DirectoryBatch, StorageFailure> {
        let inspected_ceiling = io.inspected_entry_ceiling();
        if inspected_ceiling == 0 {
            return Err(StorageFailure::Limit(LimitAxis::DirectoryEntries));
        }
        self.synchronized = false;
        let integer_type = self.command(b"TYPE I", None, io).await?;
        if integer_type.code != 200 {
            return Err(path_failure(integer_type.code));
        }
        let (peer, advertised_pasv_endpoint) = self.passive(io).await?;
        let socket = step(io, self.limits.connect_timeout, async {
            io.attempt()?;
            TcpStream::connect(peer)
                .await
                .map_err(|_| StorageFailure::EndpointUnavailable)
        })
        .await?;
        let mut data = {
            let data_handshake = step(
                io,
                self.limits.tls_timeout,
                upgrade(
                    MeteredTcp::new(socket, Arc::clone(&self.wire)),
                    Arc::clone(&self.tls),
                    self.name.clone(),
                    &self.wire,
                    true,
                ),
            );
            send(
                &mut self.control,
                b"MLSD",
                Some(path),
                self.limits.reply_timeout,
                &self.wire,
                io,
            )
            .await?;
            self.transfer_open = true;
            let preliminary = async {
                let reply = receive(
                    &mut self.control,
                    &mut self.replies,
                    &self.limits,
                    &self.wire,
                    io,
                )
                .await?;
                if !matches!(reply.code, 125 | 150) {
                    return Err(path_failure(reply.code));
                }
                Ok(())
            };
            start_listing(preliminary, data_handshake).await?
        };
        let window_capacity = if delivery.is_some() {
            BROWSE_WINDOW_ENTRIES
        } else {
            max_entries as usize
        };
        let mut entries = Vec::with_capacity(window_capacity);
        let mut lines = LineSplitter::new(&self.limits);
        let partial_limit = 'listing: loop {
            while let Some(item) = lines.next_item() {
                io.checkpoint()?;
                match item {
                    Item::Oversized => {
                        counters.lines += 1;
                        counters.oversized_lines += 1;
                    }
                    Item::Line(line) => {
                        if let Parsed::Entry(entry) = mlsd::parse_line(line, &self.limits, counters)
                        {
                            if path.len() + entry.name.len() + usize::from(path != b"/") > 4096 {
                                counters.long_names += 1;
                            } else {
                                entries.push(observation(entry));
                            }
                        }
                    }
                }
                if counters.lines >= u64::from(inspected_ceiling)
                    || entries.len() == max_entries as usize
                {
                    break 'listing Some(LimitAxis::DirectoryEntries);
                }
                if let Some(window) = &mut delivery
                    && entries.len() == window_capacity
                {
                    window
                        .advance(&mut entries, counters.client_skipped() as u32)
                        .await?;
                }
            }
            if let Some(window) = &mut delivery
                && window.remaining == 0
            {
                window
                    .advance(&mut entries, counters.client_skipped() as u32)
                    .await?;
            }
            let quote = delivery
                .as_ref()
                .map_or(usize::MAX, |window| window.remaining);
            let read = step(io, self.limits.data_idle_timeout, async {
                lines.fill(&mut data, quote).await.map_err(|error| {
                    self.wire
                        .failure()
                        .unwrap_or(if error.kind() == io::ErrorKind::UnexpectedEof {
                            StorageFailure::Ftps(FtpsFailure::ListingInterrupted)
                        } else {
                            StorageFailure::EndpointUnavailable
                        })
                })
            })
            .await;
            match read {
                Ok(0) => break None,
                Ok(bytes) => {
                    if let Some(window) = &mut delivery {
                        window.remaining -= bytes;
                    }
                }
                Err(StorageFailure::Limit(LimitAxis::WireBytes)) => {
                    break Some(LimitAxis::WireBytes);
                }
                Err(error) => return Err(interrupted_listing(error)),
            }
        };
        if partial_limit.is_none() {
            let _ = step(io, self.limits.data_close_timeout, async {
                data.shutdown()
                    .await
                    .map_err(|_| StorageFailure::EndpointUnavailable)
            })
            .await;
        }
        drop(data);
        let reported_truncation = if partial_limit.is_some() {
            false
        } else {
            if lines.residual() {
                counters.unterminated_tail += 1;
                counters.lines += 1;
            }
            let end = receive(
                &mut self.control,
                &mut self.replies,
                &self.limits,
                &self.wire,
                io,
            )
            .await
            .map_err(interrupted_listing)?;
            if !matches!(end.code, 226 | 250) {
                return Err(StorageFailure::Ftps(FtpsFailure::ListingInterrupted));
            }
            self.synchronized = true;
            self.transfer_open = false;
            end.text
                .windows(b"Output truncated to ".len())
                .any(|bytes| bytes == b"Output truncated to ")
        };
        if let Some(window) = &mut delivery {
            window
                .deliver(&mut entries, counters.client_skipped() as u32)
                .await?;
        }
        Ok(DirectoryBatch {
            entries,
            continuation: None,
            partial_limit,
            inspected_entries: counters.lines as u32,
            ftps: Some(DirectoryFacts {
                reported_truncation,
                advertised_pasv_endpoint,
            }),
            unrepresentable_entries: counters.client_skipped() as u32,
        })
    }

    async fn passive(
        &mut self,
        io: &IoContext,
    ) -> Result<(SocketAddr, Option<SocketAddrV4>), StorageFailure> {
        let reply = self.command(b"EPSV", None, io).await?;
        let (port, advertised) = if reply.code == 229 {
            (
                parse_epsv(&reply.text).ok_or(StorageFailure::Protocol)?,
                None,
            )
        } else if self.peer.is_ipv4() && matches!(reply.code, 500 | 501 | 502 | 504) {
            let reply = self.command(b"PASV", None, io).await?;
            if reply.code != 227 {
                return Err(path_failure(reply.code));
            }
            let (address, port) = parse_pasv(&reply.text).ok_or(StorageFailure::Protocol)?;
            (port, Some(SocketAddrV4::new(address, port)))
        } else {
            return Err(path_failure(reply.code));
        };
        // Only the authenticated control peer may supply the data connection.
        Ok((SocketAddr::new(self.peer.ip(), port), advertised))
    }

    async fn command(
        &mut self,
        verb: &[u8],
        argument: Option<&[u8]>,
        io: &IoContext,
    ) -> Result<Reply, StorageFailure> {
        send(
            &mut self.control,
            verb,
            argument,
            self.limits.reply_timeout,
            &self.wire,
            io,
        )
        .await?;
        receive(
            &mut self.control,
            &mut self.replies,
            &self.limits,
            &self.wire,
            io,
        )
        .await
    }

    async fn abort(&mut self, io: &IoContext) {
        self.wire.begin_cleanup();
        let deadline = (Instant::now() + self.limits.abort_drain_timeout).min(io.deadline().into());
        let result = timeout_at(deadline, async {
            send(
                &mut self.control,
                b"ABOR",
                None,
                self.limits.reply_timeout,
                &self.wire,
                io,
            )
            .await?;
            for _ in 0..4 {
                let reply = receive(
                    &mut self.control,
                    &mut self.replies,
                    &self.limits,
                    &self.wire,
                    io,
                )
                .await?;
                if matches!(reply.code, 200..=299 | 500..=599) {
                    send(
                        &mut self.control,
                        b"NOOP",
                        None,
                        self.limits.reply_timeout,
                        &self.wire,
                        io,
                    )
                    .await?;
                    for _ in 0..4 {
                        let reply = receive(
                            &mut self.control,
                            &mut self.replies,
                            &self.limits,
                            &self.wire,
                            io,
                        )
                        .await?;
                        if reply.code == 200 {
                            return Ok(());
                        }
                    }
                    break;
                }
            }
            Err(StorageFailure::Protocol)
        })
        .await;
        self.synchronized = matches!(result, Ok(Ok(())));
    }

    pub(super) async fn finish(mut self, io: &IoContext) -> Result<(), StorageFailure> {
        if self.synchronized {
            self.wire.begin_cleanup();
            let deadline = (Instant::now() + self.limits.quit_timeout).min(io.deadline().into());
            let _ = timeout_at(deadline, self.command(b"QUIT", None, io)).await;
        }
        io.checkpoint()
    }

    pub(super) async fn finish_browse(
        mut self,
        io: &IoContext,
        admission: &dyn FtpsBrowseAdmission,
        abort: bool,
    ) {
        if self.transfer_open && abort {
            let deadline = Instant::now() + self.limits.abort_drain_timeout;
            self.synchronized = self
                .cleanup(io, admission, FtpsCleanupStep::Abort, deadline)
                .await
                && self
                    .cleanup(io, admission, FtpsCleanupStep::Synchronize, deadline)
                    .await;
        }
        if self.synchronized {
            let deadline = Instant::now() + self.limits.quit_timeout;
            self.cleanup(io, admission, FtpsCleanupStep::Quit, deadline)
                .await;
        }
    }

    async fn cleanup(
        &mut self,
        io: &IoContext,
        admission: &dyn FtpsBrowseAdmission,
        step: FtpsCleanupStep,
        deadline: Instant,
    ) -> bool {
        let Ok(ticket) = admission.admit_cleanup(step) else {
            return false;
        };
        let before = io.usage();
        let allowance = ticket.allowance();
        let deadline = deadline.min(allowance.deadline.into());
        let settled = allowance.calls > 0
            && self
                .settle_cleanup_step(io, step, allowance.bytes, deadline)
                .await;
        let after = io.usage();
        ticket.complete(
            after.wire_bytes - before.wire_bytes,
            after.logical_requests - before.logical_requests,
        );
        settled
    }

    async fn settle_cleanup_step(
        &mut self,
        io: &IoContext,
        step: FtpsCleanupStep,
        bytes: u64,
        deadline: Instant,
    ) -> bool {
        if bytes == 0 || deadline <= Instant::now() || io.transfer_cleanup_checkpoint().is_err() {
            return false;
        }
        self.wire.begin_ticketed_cleanup(bytes, deadline);
        tokio::select! {
            biased;
            () = io.transfer_cleanup_revoked() => false,
            result = timeout_at(deadline, self.cleanup_command(io, step)) => matches!(result, Ok(Ok(()))),
        }
    }

    async fn cleanup_command(
        &mut self,
        io: &IoContext,
        step: FtpsCleanupStep,
    ) -> Result<(), StorageFailure> {
        let (verb, maximum_replies) = match step {
            FtpsCleanupStep::Abort => (b"ABOR".as_slice(), 4),
            FtpsCleanupStep::Synchronize => (b"NOOP".as_slice(), 4),
            FtpsCleanupStep::Quit => (b"QUIT".as_slice(), 1),
            FtpsCleanupStep::JoinTask => return Err(StorageFailure::Internal),
        };
        io.transfer_cleanup_command()?;
        write_command(&mut self.control, verb, None, &self.wire).await?;
        for _ in 0..maximum_replies {
            let reply = read_reply(
                &mut self.control,
                &mut self.replies,
                &self.limits,
                &self.wire,
            )
            .await?;
            if match step {
                FtpsCleanupStep::Abort => matches!(reply.code, 200..=299 | 500..=599),
                FtpsCleanupStep::Synchronize => reply.code == 200,
                FtpsCleanupStep::Quit => reply.code == 221,
                FtpsCleanupStep::JoinTask => false,
            } {
                return Ok(());
            }
        }
        Err(StorageFailure::Protocol)
    }
}

async fn dial(
    endpoint: &FtpsEndpoint,
    io: &IoContext,
    permit: &SignInPermit,
) -> Result<TcpStream, StorageFailure> {
    let host = endpoint.host.clone();
    let port = endpoint.port;
    let permit = permit.clone();
    let addresses = io
        .run_blocking(move |work| {
            // DNS can outlive the waiting future. It keeps the original slot.
            let _permit = permit;
            work.checkpoint()?;
            let addresses = (host.as_str(), port)
                .to_socket_addrs()
                .map_err(|_| StorageFailure::EndpointUnavailable)?
                .take(8)
                .collect::<Vec<_>>();
            work.checkpoint()?;
            Ok(addresses)
        })
        .await?;
    for address in addresses {
        io.attempt()?;
        if let Ok(socket) = TcpStream::connect(address).await {
            return Ok(socket);
        }
    }
    Err(StorageFailure::EndpointUnavailable)
}

async fn greeting(
    socket: &mut (impl AsyncRead + Unpin),
    replies: &mut ReplyReader,
    limits: &Limits,
    wire: &WireMeter,
    io: &IoContext,
) -> Result<(), StorageFailure> {
    let first = receive(socket, replies, limits, wire, io).await?;
    let reply = if first.code == 120 {
        receive(socket, replies, limits, wire, io).await?
    } else {
        first
    };
    if reply.code != 220 {
        return Err(StorageFailure::EndpointUnavailable);
    }
    Ok(())
}

async fn upgrade(
    socket: MeteredTcp,
    config: Arc<ClientConfig>,
    name: ServerName<'static>,
    wire: &WireMeter,
    data: bool,
) -> Result<TlsStream<MeteredTcp>, StorageFailure> {
    TlsConnector::from(config)
        .connect(name, socket)
        .await
        .map_err(|error| wire.failure().unwrap_or_else(|| tls::failure(&error, data)))
}

async fn send(
    socket: &mut (impl AsyncWrite + Unpin),
    verb: &[u8],
    argument: Option<&[u8]>,
    timeout: Duration,
    wire: &WireMeter,
    io: &IoContext,
) -> Result<(), StorageFailure> {
    io.request()?;
    io.attempt()?;
    step(io, timeout, write_command(socket, verb, argument, wire)).await
}

async fn write_command(
    socket: &mut (impl AsyncWrite + Unpin),
    verb: &[u8],
    argument: Option<&[u8]>,
    wire: &WireMeter,
) -> Result<(), StorageFailure> {
    let mut line = Zeroizing::new(Vec::with_capacity(
        verb.len() + argument.map_or(0, |value| value.len() + 1) + 2,
    ));
    line.extend_from_slice(verb);
    if let Some(value) = argument {
        line.push(b' ');
        line.extend_from_slice(value);
    }
    line.extend_from_slice(b"\r\n");
    let failed = |_| {
        wire.failure()
            .unwrap_or(StorageFailure::EndpointUnavailable)
    };
    socket.write_all(&line).await.map_err(failed)?;
    socket.flush().await.map_err(failed)
}

async fn receive(
    socket: &mut (impl AsyncRead + Unpin),
    replies: &mut ReplyReader,
    limits: &Limits,
    wire: &WireMeter,
    io: &IoContext,
) -> Result<Reply, StorageFailure> {
    step(
        io,
        limits.reply_timeout,
        read_reply(socket, replies, limits, wire),
    )
    .await
}

async fn read_reply(
    socket: &mut (impl AsyncRead + Unpin),
    replies: &mut ReplyReader,
    limits: &Limits,
    wire: &WireMeter,
) -> Result<Reply, StorageFailure> {
    replies.read_reply(socket, limits).await.map_err(|error| {
        wire.failure().unwrap_or(match error {
            ReplyError::Io(_) | ReplyError::Eof => StorageFailure::EndpointUnavailable,
            ReplyError::LineTooLong | ReplyError::TooManyLines | ReplyError::TooLarge => {
                StorageFailure::Limit(LimitAxis::ProtocolInput)
            }
            ReplyError::Malformed => StorageFailure::Protocol,
        })
    })
}

async fn step<T>(
    io: &IoContext,
    timeout: Duration,
    work: impl Future<Output = Result<T, StorageFailure>>,
) -> Result<T, StorageFailure> {
    io.checkpoint()?;
    let overall: Instant = io.deadline().into();
    let deadline = (Instant::now() + timeout).min(overall);
    timeout_at(deadline, work).await.map_err(|_| {
        if deadline == overall {
            StorageFailure::Deadline
        } else {
            StorageFailure::EndpointUnavailable
        }
    })?
}

fn advertises(line: &[u8], feature: &[u8]) -> bool {
    line.split(u8::is_ascii_whitespace)
        .find(|word| !word.is_empty())
        .is_some_and(|word| word.eq_ignore_ascii_case(feature))
}

fn path_failure(code: u16) -> StorageFailure {
    match code {
        500 | 502 | 504 => StorageFailure::Ftps(FtpsFailure::MachineListingUnavailable),
        530 | 550 => StorageFailure::PathIndeterminate,
        400..=499 => StorageFailure::EndpointUnavailable,
        _ => StorageFailure::Protocol,
    }
}

fn interrupted_listing(error: StorageFailure) -> StorageFailure {
    match error {
        StorageFailure::EndpointUnavailable | StorageFailure::Protocol => {
            StorageFailure::Ftps(FtpsFailure::ListingInterrupted)
        }
        error => error,
    }
}

fn decode_mlst(reply: &Reply, limits: &Limits) -> Result<EntryStat, StorageFailure> {
    if reply.code != 250 {
        return Err(match reply.code {
            501 => StorageFailure::Ftps(FtpsFailure::MachineListingUnavailable),
            code => path_failure(code),
        });
    }
    let unusable = StorageFailure::Ftps(FtpsFailure::MachineListingUnavailable);
    let facts_line = mlst_fact_line(&reply.text).ok_or_else(|| unusable.clone())?;
    let mut line = Vec::with_capacity(facts_line.len() + 8);
    line.extend_from_slice(facts_line);
    line.extend_from_slice(b" entry\r\n");
    let mut counters = ParseCounters::default();
    let (kind, attributes) = match mlsd::parse_line(&line, limits, &mut counters) {
        Parsed::Entry(entry) => (entry_kind(entry.kind), Some(attributes(&entry))),
        Parsed::CdirPdir => (EntryKind::Directory, None),
        Parsed::Skipped => return Err(unusable),
    };
    Ok(EntryStat {
        kind,
        witness: None,
        hdfs: None,
        attributes,
    })
}

fn mlst_fact_line(reply: &[u8]) -> Option<&[u8]> {
    let mut records = reply
        .split(|byte| *byte == b'\n')
        .skip(1)
        .filter_map(|line| line.strip_prefix(b" "))
        .filter(|line| line.first().is_some_and(|byte| *byte != b' '));
    let record = records.next().filter(|_| records.next().is_none())?;
    let separator = record.iter().position(|byte| *byte == b' ')?;
    // The echoed pathname shows that this is a fact line. The request
    // already holds the selected path, so the echo is never a locator.
    (separator + 1 < record.len()).then_some(&record[..separator])
}

async fn start_listing<T>(
    preliminary: impl Future<Output = Result<(), StorageFailure>>,
    data_handshake: impl Future<Output = Result<T, StorageFailure>>,
) -> Result<T, StorageFailure> {
    tokio::pin!(data_handshake, preliminary);
    tokio::select! {
        biased;
        reply = &mut preliminary => {
            reply?;
            data_handshake.await.map_err(interrupted_listing)
        }
        data = &mut data_handshake => {
            // A conclusive certificate rejection may prevent the server
            // from sending 150. A plain passive EOF can also follow a valid
            // path refusal, so check the original reply in that case.
            if !matches!(&data, Err(StorageFailure::Ftps(FtpsFailure::DataCertificateMismatch))) {
                preliminary.await?;
            }
            data.map_err(interrupted_listing)
        }
    }
}

fn entry_kind(kind: mlsd::EntryKind) -> EntryKind {
    match kind {
        mlsd::EntryKind::Dir => EntryKind::Directory,
        mlsd::EntryKind::File => EntryKind::File,
        mlsd::EntryKind::Symlink => EntryKind::Symlink,
        mlsd::EntryKind::Other => EntryKind::Other,
    }
}

fn attributes(entry: &Entry) -> RemoteEntryAttributes {
    RemoteEntryAttributes {
        length: entry.size,
        modified_seconds: entry.modified_seconds,
    }
}

fn observation(entry: Entry) -> EntryObservation {
    let attributes = Some(attributes(&entry));
    EntryObservation {
        kind: entry_kind(entry.kind),
        name: OsString::from_vec(entry.name.into_vec()),
        hdfs: None,
        attributes,
        #[cfg(feature = "s3")]
        s3: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::{pending, ready};

    #[test]
    fn mlst_requires_an_echoed_path_before_accepting_its_facts() {
        assert_eq!(mlst_fact_line(b"250-Listing\n type=dir; \n250 End"), None);
        assert_eq!(
            mlst_fact_line(b"250-Listing\n type=dir; /name with spaces\n250 End"),
            Some(b"type=dir;".as_slice())
        );
    }

    #[test]
    fn unusable_mlst_can_fall_back_while_path_refusals_stay_indeterminate() {
        let limits = Limits::default();
        for code in [500, 501, 502, 504, 250] {
            let reply = Reply {
                code,
                text: b"250-Listing\n type=dir; \n250 End".to_vec(),
                lines: 3,
            };
            assert_eq!(
                decode_mlst(&reply, &limits).unwrap_err(),
                StorageFailure::Ftps(FtpsFailure::MachineListingUnavailable)
            );
        }
        for code in [530, 550] {
            let reply = Reply {
                code,
                text: Vec::new(),
                lines: 1,
            };
            assert_eq!(
                decode_mlst(&reply, &limits).unwrap_err(),
                StorageFailure::PathIndeterminate
            );
        }
    }

    #[tokio::test]
    async fn an_observed_data_certificate_refusal_does_not_wait_for_150() {
        let refusal = StorageFailure::Ftps(FtpsFailure::DataCertificateMismatch);
        let result = tokio::time::timeout(
            Duration::from_millis(250),
            start_listing(pending(), ready(Err::<(), _>(refusal.clone()))),
        )
        .await
        .unwrap();
        assert_eq!(result, Err(refusal));

        let preliminary = async {
            tokio::task::yield_now().await;
            Err(StorageFailure::PathIndeterminate)
        };
        let passive = ready(Err::<(), _>(StorageFailure::EndpointUnavailable));
        assert_eq!(
            start_listing(preliminary, passive).await,
            Err(StorageFailure::PathIndeterminate)
        );
    }
}
