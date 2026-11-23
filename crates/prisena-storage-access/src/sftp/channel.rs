//! Serial browsing requests on one SFTP subsystem channel.

use russh::ChannelMsg;

use crate::{IoContext, LimitAxis, StorageFailure};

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
        loop {
            match channel.connection.channel.wait().await {
                Some(ChannelMsg::Success) => break,
                Some(
                    ChannelMsg::Data { .. }
                    | ChannelMsg::ExtendedData { .. }
                    | ChannelMsg::Failure
                    | ChannelMsg::Close
                    | ChannelMsg::Eof,
                )
                | None => return Err(channel.connection.failure()),
                Some(_) => {}
            }
        }
        let init = Request::new(wire::FXP_INIT)
            .u32(wire::SFTP_VERSION)
            .finish();
        channel.send(&init, io).await?;
        let reply = channel.frame(io).await?;
        if reply.kind != wire::FXP_VERSION || !channel.received.is_empty() {
            return Err(StorageFailure::Protocol);
        }
        wire::read_version(&reply.payload, &channel.limits).map_err(wire_failure)?;
        Ok(channel)
    }

    pub(super) fn limits(&self) -> &ProtocolLimits {
        &self.limits
    }

    async fn send(&mut self, frame: &[u8], io: &IoContext) -> Result<(), StorageFailure> {
        io.request()?;
        io.attempt()?;
        self.connection.control.expect_reply(self.limits.max_packet);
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
        let id = self.next_id;
        self.next_id = id.checked_add(1).ok_or(StorageFailure::Protocol)?;
        let frame = Request::new(kind).u32(id).string(argument).finish();
        self.send(&frame, io).await?;
        let reply = self.frame(io).await?;
        if !self.received.is_empty() || reply.payload.get(..4) != Some(id.to_be_bytes().as_slice())
        {
            return Err(StorageFailure::Protocol);
        }
        Ok(Frame {
            kind: reply.kind,
            payload: reply.payload[4..].to_vec(),
        })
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
