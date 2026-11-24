//! A single EPSV transfer guarded by two MLST observations and binary SIZE.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::Instant;
use tokio_rustls::client::TlsStream;

use super::super::browse::FtpsCleanupStep;
use super::super::mlsd::{parse_modified_time, parse_u64};
use super::super::{FtpsBackend, absolute, socket, tls};
use super::{ControlSession, Reply, parse_epsv, receive, send, start_listing, step, upgrade};
use crate::capture::{CapturedFile, CopyDestination, CopyRefusal, CopyWriter, MAX_CAPTURE_BYTES};
use crate::{ByteAllowance, FtpsFailure, IoContext, RemoteLocator, RequestScope, StorageFailure};

const HANDSHAKE_BYTES: u64 = 1024 * 1024;
const CLEANUP_STEP_BYTES: u64 = 256 * 1024;
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

pub struct FtpsCopyRequest {
    pub scope: RequestScope,
    pub locator: RemoteLocator,
    pub destination: Arc<dyn CopyDestination>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FtpsModifiedTime {
    pub unix_seconds: i64,
    pub nanoseconds: u32,
    pub fractional_digits: u8,
}

#[derive(Debug)]
pub struct FtpsCopy {
    pub file: CapturedFile,
    pub modified: FtpsModifiedTime,
    pub exact_length: bool,
    pub unique_compared: bool,
    pub started_unix_ms: u64,
    pub completed_unix_ms: u64,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct FileObservation {
    mlst_size: u64,
    modified: FtpsModifiedTime,
    unique: Option<[u8; 32]>,
    exact_size: Option<u64>,
}

impl FtpsBackend {
    pub(in crate::ftps) async fn copy(
        &self,
        request: FtpsCopyRequest,
        io: &IoContext,
    ) -> Result<FtpsCopy, StorageFailure> {
        if self.pin.is_none() {
            return Err(StorageFailure::TrustChanged);
        }
        let path = absolute(&request.locator)?;
        if path == b"/" {
            return Err(StorageFailure::NotFile);
        }
        let started_unix_ms = unix_ms();
        let wire = socket::WireMeter::new(io, Some(HANDSHAKE_BYTES))?;
        let mut control = tokio::select! {
            biased;
            reason = io.stopped() => return Err(reason),
            control = self.open(io, Arc::clone(&wire), false) => control?,
        };
        wire.begin_transfer();
        let result = tokio::select! {
            biased;
            reason = io.stopped() => Err(reason),
            result = control.capture_file(&path, &request.destination, io) => result,
        };
        control.finish_copy(io).await;
        io.checkpoint()?;
        let (file, facts) = result?;
        Ok(FtpsCopy {
            file,
            modified: facts.modified,
            exact_length: facts.exact_size.is_some(),
            unique_compared: facts.unique.is_some(),
            started_unix_ms,
            completed_unix_ms: unix_ms(),
        })
    }
}

impl ControlSession {
    async fn capture_file(
        &mut self,
        path: &[u8],
        destination: &Arc<dyn CopyDestination>,
        io: &IoContext,
    ) -> Result<(CapturedFile, FileObservation), StorageFailure> {
        self.check_copy_sync()?;
        if self.copy_command(b"TYPE I", None, io).await?.code != 200 {
            return Err(StorageFailure::Protocol);
        }
        let before = self.observe_copy(path, io).await?;
        let limit = before.exact_size.unwrap_or(MAX_CAPTURE_BYTES);
        if before.mlst_size > MAX_CAPTURE_BYTES || limit > MAX_CAPTURE_BYTES {
            return Err(StorageFailure::Copy(CopyRefusal::SizeLimit));
        }
        let source_bytes = io.source_io(limit)?;
        let owned_destination = Arc::clone(destination);
        let writer = io
            .run_blocking(move |work| {
                work.checkpoint()?;
                owned_destination
                    .reserve(limit)
                    .map_err(StorageFailure::Copy)
            })
            .await?;
        destination.progress(0, before.exact_size);
        let data = self.open_retr(path, limit, io).await?;
        let (writer, written) = self
            .read_copy(
                data,
                writer,
                destination,
                source_bytes,
                before.exact_size,
                io,
            )
            .await?;
        let completion = receive(
            &mut self.control,
            &mut self.replies,
            &self.limits,
            &self.wire,
            io,
        )
        .await
        .map_err(incomplete)?;
        if !matches!(completion.code, 226 | 250) || self.replies.buffered() != 0 {
            return Err(StorageFailure::Copy(CopyRefusal::EarlyEnd));
        }
        self.synchronized = true;
        self.transfer_open = false;
        let after = self
            .observe_copy(path, io)
            .await
            .map_err(|error| match error {
                StorageFailure::NotFile
                | StorageFailure::PathIndeterminate
                | StorageFailure::Copy(CopyRefusal::MissingSize | CopyRefusal::MissingModified) => {
                    StorageFailure::SourceChanged
                }
                other => other,
            })?;
        if before != after {
            return Err(StorageFailure::SourceChanged);
        }
        let file = io
            .run_blocking(move |work| {
                work.checkpoint()?;
                let file = writer.seal(written).map_err(StorageFailure::Copy)?;
                work.checkpoint()?;
                Ok(file)
            })
            .await?;
        Ok((file, before))
    }

    async fn copy_command(
        &mut self,
        verb: &[u8],
        argument: Option<&[u8]>,
        io: &IoContext,
    ) -> Result<Reply, StorageFailure> {
        self.synchronized = false;
        let reply = self.command(verb, argument, io).await?;
        self.check_copy_sync()?;
        Ok(reply)
    }

    fn check_copy_sync(&mut self) -> Result<(), StorageFailure> {
        self.synchronized = self.replies.buffered() == 0;
        if !self.synchronized {
            return Err(StorageFailure::Protocol);
        }
        Ok(())
    }

    async fn observe_copy(
        &mut self,
        path: &[u8],
        io: &IoContext,
    ) -> Result<FileObservation, StorageFailure> {
        self.synchronized = false;
        let reply = self.mlst(path, io).await?;
        self.check_copy_sync()?;
        let mut observed = parse_observation(&reply, self.limits.mlsd_facts)?;
        if self.size_offered {
            let reply = self.copy_command(b"SIZE", Some(path), io).await?;
            observed.exact_size = Some(match reply.code {
                213 => reply
                    .text
                    .get(4..)
                    .and_then(parse_u64)
                    .ok_or(StorageFailure::Protocol)?,
                550 => return Err(StorageFailure::PathIndeterminate),
                code => return Err(super::path_failure(code)),
            });
        }
        Ok(observed)
    }

    async fn open_retr(
        &mut self,
        path: &[u8],
        limit: u64,
        io: &IoContext,
    ) -> Result<TlsStream<socket::MeteredTcp>, StorageFailure> {
        let reply = self.copy_command(b"EPSV", None, io).await?;
        if reply.code != 229 {
            return Err(StorageFailure::Copy(CopyRefusal::TlsNotQualified));
        }
        let port = parse_epsv(&reply.text).ok_or(StorageFailure::Protocol)?;
        let peer = SocketAddr::new(self.peer.ip(), port);
        let socket = step(io, self.limits.connect_timeout, async {
            io.attempt()?;
            TcpStream::connect(peer)
                .await
                .map_err(|_| StorageFailure::EndpointUnavailable)
        })
        .await?;
        let mut socket = socket::MeteredTcp::new(socket, Arc::clone(&self.wire));
        socket.bound_receive(HANDSHAKE_BYTES);
        self.synchronized = false;
        send(
            &mut self.control,
            b"RETR",
            Some(path),
            self.limits.reply_timeout,
            &self.wire,
            io,
        )
        .await?;
        self.transfer_open = true;
        let handshake = step(
            io,
            self.limits.tls_timeout,
            upgrade(
                socket,
                Arc::clone(&self.tls),
                self.name.clone(),
                &self.wire,
                true,
            ),
        );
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
                return Err(super::path_failure(reply.code));
            }
            Ok(())
        };
        let mut data = start_listing(preliminary, handshake)
            .await
            .map_err(incomplete)?;
        // Rustls preserves the authenticated leaf in a resumed session.
        // This copy uses only the original control connection's TLS cache.
        let control_leaf = self
            .control
            .get_ref()
            .1
            .peer_certificates()
            .and_then(|chain| chain.first());
        let tls = data.get_ref().1;
        if tls.handshake_kind() != Some(rustls::HandshakeKind::Resumed)
            || control_leaf.is_none()
            || control_leaf != tls.peer_certificates().and_then(|chain| chain.first())
        {
            return Err(StorageFailure::Copy(CopyRefusal::TlsNotQualified));
        }
        data.get_mut().0.bound_receive(limit * 2 + HANDSHAKE_BYTES);
        Ok(data)
    }

    async fn read_copy(
        &self,
        mut data: TlsStream<socket::MeteredTcp>,
        mut writer: Box<dyn CopyWriter>,
        destination: &Arc<dyn CopyDestination>,
        mut source_bytes: ByteAllowance,
        exact: Option<u64>,
        io: &IoContext,
    ) -> Result<(Box<dyn CopyWriter>, u64), StorageFailure> {
        let mut buffer = vec![0; self.limits.data_buffer_bytes];
        let mut written = 0;
        let mut reported_at = Instant::now();
        loop {
            let room = source_bytes.remaining();
            // After the body allowance is spent, one byte can prove excess.
            // It is covered by the ciphertext meter and never joins the copy.
            let take = buffer.len().min(room.max(1) as usize);
            let read = step(io, IDLE_TIMEOUT, async {
                data.read(&mut buffer[..take]).await.map_err(|_| {
                    self.wire
                        .failure()
                        .unwrap_or(StorageFailure::Copy(CopyRefusal::EarlyEnd))
                })
            })
            .await?;
            if read == 0 {
                // tokio-rustls reports a bare TCP FIN as UnexpectedEof.
                if exact.is_some_and(|expected| written != expected) {
                    return Err(StorageFailure::SourceChanged);
                }
                // Pure-FTPd waits for the client's close_notify before 226.
                let _ = step(io, self.limits.data_close_timeout, async {
                    data.shutdown()
                        .await
                        .map_err(|_| StorageFailure::EndpointUnavailable)
                })
                .await;
                return Ok((writer, written));
            }
            if read as u64 > room {
                return Err(if exact.is_some() {
                    StorageFailure::SourceChanged
                } else {
                    StorageFailure::Copy(CopyRefusal::SizeLimit)
                });
            }
            source_bytes.consumed(read as u64)?;
            (writer, buffer) = io
                .run_blocking(move |work| {
                    work.checkpoint()?;
                    writer
                        .append(&buffer[..read])
                        .map_err(StorageFailure::Copy)?;
                    work.checkpoint()?;
                    Ok((writer, buffer))
                })
                .await?;
            written += read as u64;
            if reported_at.elapsed() >= PROGRESS_INTERVAL {
                destination.progress(written, exact);
                reported_at = Instant::now();
            }
        }
    }

    async fn finish_copy(mut self, io: &IoContext) {
        let cutoff = (Instant::now() + self.limits.abort_drain_timeout)
            .min(Instant::from(io.deadline()) + self.limits.abort_drain_timeout);
        if self.transfer_open {
            self.synchronized = self
                .settle_cleanup_step(io, FtpsCleanupStep::Abort, CLEANUP_STEP_BYTES, cutoff)
                .await
                && self
                    .settle_cleanup_step(
                        io,
                        FtpsCleanupStep::Synchronize,
                        CLEANUP_STEP_BYTES,
                        cutoff,
                    )
                    .await;
        }
        if self.synchronized {
            let deadline = cutoff.min(Instant::now() + self.limits.quit_timeout);
            self.settle_cleanup_step(io, FtpsCleanupStep::Quit, CLEANUP_STEP_BYTES, deadline)
                .await;
        }
    }
}

fn parse_observation(
    reply: &Reply,
    maximum_facts: usize,
) -> Result<FileObservation, StorageFailure> {
    if reply.code != 250 {
        return Err(super::path_failure(reply.code));
    }
    let facts = super::mlst_fact_line(&reply.text)
        .and_then(|facts| facts.strip_suffix(b";"))
        .ok_or(StorageFailure::Protocol)?;
    let mut seen = Vec::<&[u8]>::new();
    let mut is_file = false;
    let mut size = None;
    let mut modified = None;
    let mut unique = None;
    for fact in facts.split(|byte| *byte == b';') {
        let equals = fact
            .iter()
            .position(|byte| *byte == b'=')
            .ok_or(StorageFailure::Protocol)?;
        let key = &fact[..equals];
        let value = &fact[equals + 1..];
        if seen.len() == maximum_facts
            || key.is_empty()
            || !key
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
            || seen.iter().any(|known| known.eq_ignore_ascii_case(key))
        {
            return Err(StorageFailure::Protocol);
        }
        seen.push(key);
        if key.eq_ignore_ascii_case(b"type") {
            is_file = value.eq_ignore_ascii_case(b"file");
        } else if key.eq_ignore_ascii_case(b"size") {
            size = Some(parse_u64(value).ok_or(StorageFailure::Protocol)?);
        } else if key.eq_ignore_ascii_case(b"modify") {
            modified = Some(parse_modified_time(value).ok_or(StorageFailure::Protocol)?);
        } else if key.eq_ignore_ascii_case(b"unique") {
            unique = Some(tls::sha256(value));
        }
    }
    if !is_file {
        return Err(StorageFailure::NotFile);
    }
    Ok(FileObservation {
        mlst_size: size.ok_or(StorageFailure::Copy(CopyRefusal::MissingSize))?,
        modified: modified.ok_or(StorageFailure::Copy(CopyRefusal::MissingModified))?,
        unique,
        exact_size: None,
    })
}

fn incomplete(error: StorageFailure) -> StorageFailure {
    match error {
        StorageFailure::EndpointUnavailable
        | StorageFailure::Ftps(FtpsFailure::ListingInterrupted) => {
            StorageFailure::Copy(CopyRefusal::EarlyEnd)
        }
        StorageFailure::Ftps(FtpsFailure::DataCertificateMismatch) => {
            StorageFailure::Copy(CopyRefusal::TlsNotQualified)
        }
        other => other,
    }
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
        .unwrap_or(0)
}
