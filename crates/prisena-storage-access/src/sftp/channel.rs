//! Serial browsing requests on one SFTP subsystem channel.

use std::sync::Arc;
use std::time::Duration;

use russh::ChannelMsg;
use tokio::time::Instant;

use crate::{IoContext, LimitAxis, StorageFailure};

use super::SftpBrowseStep;
use super::admission::{observe, observe_cleanup};
use super::socket::CONTROL_BYTES;
use super::transport::SftpConnection;
use super::wire::{self, ProtocolLimits, Request};

const MAX_TRANSPORT_CHUNK: usize = 300 * 1024;

pub(super) struct Frame {
    pub(super) kind: u8,
    pub(super) payload: Vec<u8>,
}

pub(super) struct BrowseChannel {
    connection: SftpConnection,
    limits: ProtocolLimits,
    received: Vec<u8>,
    next_id: u32,
}

impl BrowseChannel {
    pub(super) async fn start(
        connection: SftpConnection,
        io: &IoContext,
    ) -> Result<Self, StorageFailure> {
        let mut channel = Self {
            connection,
            limits: ProtocolLimits::PROTOTYPE,
            received: Vec::new(),
            next_id: 1,
        };
        let init = Request::new(wire::FXP_INIT)
            .u32(wire::SFTP_VERSION)
            .finish();
        let maximum = channel.limits.max_packet;
        observe(
            io,
            SftpBrowseStep::Request,
            u64::from(maximum) + 2 * CONTROL_BYTES,
            async {
                channel.send(&init, maximum, io).await?;
                let reply = channel.frame(io).await?;
                if reply.kind != wire::FXP_VERSION || !channel.received.is_empty() {
                    return Err(StorageFailure::Protocol);
                }
                wire::read_version(&reply.payload, &channel.limits).map_err(wire_failure)?;
                Ok(())
            },
        )
        .await?;
        Ok(channel)
    }

    pub(super) fn limits(&self) -> &ProtocolLimits {
        &self.limits
    }

    async fn send(
        &mut self,
        frame: &[u8],
        max_reply: u32,
        io: &IoContext,
    ) -> Result<(), StorageFailure> {
        io.request()?;
        io.attempt()?;
        self.connection.control.expect_reply(max_reply);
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
        let work = async {
            let id = self.next_id;
            self.next_id = id.checked_add(1).ok_or(StorageFailure::Protocol)?;
            let frame = Request::new(kind).u32(id).string(argument).finish();
            self.send(&frame, max_reply, io).await?;
            let reply = self.frame(io).await?;
            if !self.received.is_empty()
                || reply.payload.get(..4) != Some(id.to_be_bytes().as_slice())
                || reply.payload.len() + 1 > max_reply as usize
            {
                return Err(StorageFailure::Protocol);
            }
            Ok(Frame {
                kind: reply.kind,
                payload: reply.payload[4..].to_vec(),
            })
        };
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

    async fn frame(&mut self, io: &IoContext) -> Result<Frame, StorageFailure> {
        loop {
            io.checkpoint()?;
            if let Some(header) = self.received.first_chunk::<4>() {
                let length = u32::from_be_bytes(*header);
                if length == 0 || length > self.limits.max_packet {
                    return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
                }
                let end = 4 + length as usize;
                if self.received.len() >= end {
                    let kind = self.received[4];
                    let payload = self.received[5..end].to_vec();
                    self.received.drain(..end);
                    return Ok(Frame { kind, payload });
                }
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
        if !self.received.is_empty() {
            return Err(StorageFailure::Protocol);
        }
        self.connection.finish(io).await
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
