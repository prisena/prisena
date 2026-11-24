//! Bounded frames on one SFTP subsystem channel.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use russh::ChannelMsg;
use tokio::time::{Instant, timeout_at};

use crate::{IoContext, LimitAxis, StorageFailure};

use super::SftpBrowseStep;
use super::admission::{observe, observe_cleanup};
use super::socket::{CONTROL_BYTES, COPY_CLEANUP_BYTES, SocketControl};
use super::transport::SftpConnection;
use super::wire::{self, ProtocolLimits, Request};

const MAX_TRANSPORT_CHUNK: usize = 300 * 1024;

pub(super) struct Frame {
    pub(super) kind: u8,
    pub(super) payload: Vec<u8>,
}

pub(super) struct SftpChannel {
    connection: SftpConnection,
    limits: ProtocolLimits,
    received: Vec<u8>,
    next_id: u32,
    extensions: Vec<Vec<u8>>,
    pending: BTreeSet<u32>,
    outbound_limit: usize,
}

impl SftpChannel {
    pub(super) async fn start(
        connection: SftpConnection,
        io: &IoContext,
    ) -> Result<Self, StorageFailure> {
        let mut channel = Self {
            connection,
            limits: ProtocolLimits::PROTOTYPE,
            received: Vec::new(),
            next_id: 1,
            extensions: Vec::new(),
            pending: BTreeSet::new(),
            outbound_limit: ProtocolLimits::PROTOTYPE.max_packet as usize,
        };
        let init = Request::new(wire::FXP_INIT)
            .u32(wire::SFTP_VERSION)
            .finish();
        let maximum = channel.limits.max_packet;
        channel.extensions = observe(
            io,
            SftpBrowseStep::Request,
            u64::from(maximum) + 2 * CONTROL_BYTES,
            async {
                channel.send(&init, maximum, io).await?;
                let reply = channel.frame(io, false).await?;
                if reply.kind != wire::FXP_VERSION || !channel.received.is_empty() {
                    return Err(StorageFailure::Protocol);
                }
                wire::read_version(&reply.payload, &channel.limits).map_err(wire_failure)
            },
        )
        .await?;
        Ok(channel)
    }

    pub(super) fn limits(&self) -> &ProtocolLimits {
        &self.limits
    }

    pub(super) fn offers(&self, extension: &[u8]) -> bool {
        self.extensions.iter().any(|name| name == extension)
    }

    pub(super) fn narrow_outbound(&mut self, packet_bytes: u64) {
        if packet_bytes != 0 {
            self.outbound_limit = self
                .outbound_limit
                .min(usize::try_from(packet_bytes).unwrap_or(usize::MAX));
        }
    }

    async fn send(
        &mut self,
        frame: &[u8],
        max_reply: u32,
        io: &IoContext,
    ) -> Result<(), StorageFailure> {
        self.expect_replies(max_reply);
        self.send_frame(frame, io).await
    }

    pub(super) fn expect_replies(&self, maximum: u32) {
        self.connection.control.expect_reply(maximum);
    }

    pub(super) async fn send_frame(
        &mut self,
        frame: &[u8],
        io: &IoContext,
    ) -> Result<(), StorageFailure> {
        io.request()?;
        io.attempt()?;
        self.remember(frame, io)?;
        self.send_data(frame).await
    }

    fn remember(&mut self, frame: &[u8], io: &IoContext) -> Result<(), StorageFailure> {
        if io.sftp_copy && frame.get(4) != Some(&wire::FXP_INIT) {
            let id = frame
                .get(5..9)
                .and_then(<[u8]>::first_chunk::<4>)
                .ok_or(StorageFailure::Protocol)?;
            if !self.pending.insert(u32::from_be_bytes(*id)) {
                return Err(StorageFailure::Protocol);
            }
        }
        Ok(())
    }

    async fn send_data(&mut self, frame: &[u8]) -> Result<(), StorageFailure> {
        if frame.len() > self.outbound_limit {
            return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
        }
        self.connection
            .channel
            .data(frame)
            .await
            .map_err(|_| self.connection.failure())
    }

    pub(super) async fn call(
        &mut self,
        kind: u8,
        argument: &[u8],
        io: &IoContext,
    ) -> Result<Frame, StorageFailure> {
        self.call_with(kind, |request| request.string(argument), io)
            .await
    }

    pub(super) fn encode_request(
        &mut self,
        kind: u8,
        fields: impl FnOnce(Request) -> Request,
    ) -> Result<(u32, Vec<u8>), StorageFailure> {
        let id = self.next_id;
        self.next_id = id.checked_add(1).ok_or(StorageFailure::Protocol)?;
        Ok((id, fields(Request::new(kind).u32(id)).finish()))
    }

    pub(super) async fn call_with(
        &mut self,
        kind: u8,
        fields: impl FnOnce(Request) -> Request + Send,
        io: &IoContext,
    ) -> Result<Frame, StorageFailure> {
        let step = match kind {
            wire::FXP_READDIR => SftpBrowseStep::ReadDirectory,
            wire::FXP_CLOSE => SftpBrowseStep::CloseDirectory,
            _ => SftpBrowseStep::Request,
        };
        let max_reply = if kind == wire::FXP_CLOSE {
            2 * self.limits.max_status_text + 32
        } else {
            self.limits.max_packet
        };
        let cleanup =
            (step == SftpBrowseStep::CloseDirectory).then(|| Arc::clone(&self.connection.control));
        let wire_ceiling = u64::from(max_reply) + 2 * CONTROL_BYTES;
        let work = self.exchange(kind, max_reply, fields, io);
        if let Some(control) = cleanup {
            observe_cleanup(
                io,
                &control,
                step,
                wire_ceiling,
                Instant::now() + Duration::from_secs(2),
                work,
            )
            .await
        } else {
            observe(io, step, wire_ceiling, work).await
        }
    }

    pub(super) async fn exchange(
        &mut self,
        kind: u8,
        max_reply: u32,
        fields: impl FnOnce(Request) -> Request + Send,
        io: &IoContext,
    ) -> Result<Frame, StorageFailure> {
        let (id, frame) = self.encode_request(kind, fields)?;
        self.send(&frame, max_reply, io).await?;
        let (received, reply) = self.reply(io).await?;
        if !self.received.is_empty()
            || received != id
            || reply.payload.len() + 5 > max_reply as usize
        {
            return Err(StorageFailure::Protocol);
        }
        Ok(reply)
    }

    pub(super) async fn reply(&mut self, io: &IoContext) -> Result<(u32, Frame), StorageFailure> {
        self.read_reply(io, false).await
    }

    async fn read_reply(
        &mut self,
        io: &IoContext,
        cleanup: bool,
    ) -> Result<(u32, Frame), StorageFailure> {
        let reply = self.frame(io, cleanup).await?;
        self.tagged_reply(reply, io.sftp_copy)
    }

    fn tagged_reply(
        &mut self,
        mut reply: Frame,
        track_copy: bool,
    ) -> Result<(u32, Frame), StorageFailure> {
        let id = reply
            .payload
            .first_chunk::<4>()
            .ok_or(StorageFailure::Protocol)?;
        let id = u32::from_be_bytes(*id);
        if track_copy && !self.pending.remove(&id) {
            return Err(StorageFailure::Protocol);
        }
        reply.payload.drain(..4);
        Ok((id, reply))
    }

    fn buffered_frame(&mut self) -> Result<Option<Frame>, StorageFailure> {
        let Some(header) = self.received.first_chunk::<4>() else {
            return Ok(None);
        };
        let length = u32::from_be_bytes(*header);
        if length == 0 || length > self.limits.max_packet {
            return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
        }
        let end = 4 + length as usize;
        if self.received.len() < end {
            return Ok(None);
        }
        let kind = self.received[4];
        let payload = self.received[5..end].to_vec();
        self.received.drain(..end);
        Ok(Some(Frame { kind, payload }))
    }

    async fn frame(&mut self, io: &IoContext, cleanup: bool) -> Result<Frame, StorageFailure> {
        loop {
            if cleanup {
                io.transfer_cleanup_checkpoint()?;
            } else {
                io.checkpoint()?;
            }
            if let Some(frame) = self.buffered_frame()? {
                return Ok(frame);
            }
            match self.connection.channel.wait().await {
                Some(ChannelMsg::Data { data }) => {
                    if data.len() > MAX_TRANSPORT_CHUNK {
                        return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
                    }
                    self.received.extend_from_slice(&data);
                }
                Some(ChannelMsg::Close | ChannelMsg::Eof | ChannelMsg::Failure) | None => {
                    return Err(self.connection.failure());
                }
                Some(_) => {}
            }
        }
    }

    pub(super) async fn finish(self, io: &IoContext) -> Result<(), StorageFailure> {
        if !self.received.is_empty() || !self.pending.is_empty() {
            return Err(StorageFailure::Protocol);
        }
        self.connection.finish(io).await
    }

    /// Discard already buffered replies. Russh acknowledges enqueueing
    /// writes, so unresolved requests may still contain ordinary READs
    /// waiting to reach the socket. Only a synchronized channel reopens
    /// its socket for the exact CLOSE and EOF steps.
    pub(super) async fn retire_copy(
        mut self,
        handle: Option<Vec<u8>>,
        synchronized: bool,
        io: &IoContext,
    ) {
        let deadline = (Instant::now() + Duration::from_secs(5))
            .min(Instant::from(io.deadline()) + Duration::from_secs(5));
        if synchronized && let Some(handle) = handle {
            let control = Arc::clone(&self.connection.control);
            control.pause_for_cleanup();
            let mut budget = CopyCleanup {
                bytes: COPY_CLEANUP_BYTES,
                deadline,
            };
            let result = async {
                io.transfer_cleanup_checkpoint()?;
                while let Some(reply) = self.buffered_frame()? {
                    self.tagged_reply(reply, true)?;
                }
                if !self.pending.is_empty() || !self.received.is_empty() {
                    return Err(StorageFailure::Protocol);
                }
                budget
                    .step(io, &control, async {
                        let (expected, frame) =
                            self.encode_request(wire::FXP_CLOSE, |frame| frame.string(&handle))?;
                        io.transfer_cleanup_command()?;
                        self.expect_replies(2 * self.limits.max_status_text + 32);
                        self.remember(&frame, io)?;
                        self.send_data(&frame).await?;
                        let (actual, reply) = self.read_reply(io, true).await?;
                        if expected != actual
                            || !self.received.is_empty()
                            || super::status(&reply, &self.limits)? != wire::FX_OK
                        {
                            return Err(StorageFailure::Protocol);
                        }
                        Ok(())
                    })
                    .await?;
                budget.step(io, &control, self.connection.send_eof()).await
            }
            .await;
            let _ = result;
        }
        self.connection.retire_local(deadline).await;
    }
}

struct CopyCleanup {
    bytes: u64,
    deadline: Instant,
}

impl CopyCleanup {
    async fn step<T>(
        &mut self,
        io: &IoContext,
        control: &SocketControl,
        work: impl std::future::Future<Output = Result<T, StorageFailure>>,
    ) -> Result<T, StorageFailure> {
        io.transfer_cleanup_checkpoint()?;
        if self.bytes == 0 || Instant::now() >= self.deadline {
            return Err(StorageFailure::Deadline);
        }
        let before = io.usage().wire_bytes;
        let window = control.cleanup_window(self.bytes, self.deadline)?;
        let result = tokio::select! {
            biased;
            () = io.transfer_cleanup_revoked() => Err(StorageFailure::Revoked),
            result = timeout_at(self.deadline, work) => result.unwrap_or(Err(StorageFailure::Deadline)),
        };
        drop(window);
        self.bytes -= io.usage().wire_bytes - before;
        result
    }
}

pub(super) fn wire_failure(error: wire::WireError) -> StorageFailure {
    match error {
        wire::WireError::TooLong { .. } | wire::WireError::TooMany { .. } => {
            StorageFailure::Limit(LimitAxis::ProtocolInput)
        }
        wire::WireError::Version(_) => StorageFailure::UnsupportedConfiguration,
        _ => StorageFailure::Protocol,
    }
}
