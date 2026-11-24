//! One verified SFTP v3 transfer to a Host-owned capture destination.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::channel::{Frame, SftpChannel, wire_failure};
use super::wire::{self, Request};
use super::{SftpBackend, absolute, entry_kind, status, status_failure};
use crate::capture::{CapturedFile, CopyDestination, CopyRefusal, MAX_CAPTURE_BYTES};
use crate::{EntryKind, IoContext, RemoteLocator, RequestScope, StorageFailure};

const READ_BYTES: u32 = 32 * 1024;
const READ_WINDOW: usize = 32;
const SHORT_READ_LIMIT: usize = 32;
const REVALIDATION_BYTES: u64 = 64 * 1024 * 1024;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);
// SFTP length, type, request id, and string length, including a little room
// for the closed STATUS forms of READ.
const DATA_FRAME_OVERHEAD: u32 = 13;

pub struct SftpCopyRequest {
    pub scope: RequestScope,
    pub locator: RemoteLocator,
    pub destination: Arc<dyn CopyDestination>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SftpFileStamp {
    pub size: u64,
    pub modified_seconds: u32,
}

#[derive(Debug)]
pub struct SftpCopy {
    pub file: CapturedFile,
    pub stamp: SftpFileStamp,
    pub started_unix_ms: u64,
    pub completed_unix_ms: u64,
}

impl SftpBackend {
    pub(super) async fn copy(
        &self,
        request: SftpCopyRequest,
        io: &IoContext,
    ) -> Result<SftpCopy, StorageFailure> {
        if self.pin.is_none() {
            return Err(StorageFailure::TrustChanged);
        }
        let path = absolute(&request.locator)?;
        if path == b"/" {
            return Err(StorageFailure::NotFile);
        }
        let started_unix_ms = unix_ms();
        let mut channel = tokio::select! {
            biased;
            reason = io.stopped() => return Err(reason),
            channel = self.open(io) => channel?,
        };
        let mut handle = None;
        let result = tokio::select! {
            biased;
            reason = io.stopped() => Err(reason),
            result = transfer(&mut channel, &path, &request.destination, &mut handle, io) => result,
        };
        match result {
            Ok((file, stamp)) => {
                channel.finish(io).await?;
                Ok(SftpCopy {
                    file,
                    stamp,
                    started_unix_ms,
                    completed_unix_ms: unix_ms(),
                })
            }
            Err(reason) => {
                let synchronized = matches!(
                    reason,
                    StorageFailure::Canceled
                        | StorageFailure::Deadline
                        | StorageFailure::SourceChanged
                        | StorageFailure::Copy(_)
                );
                channel.retire_copy(handle, synchronized, io).await;
                Err(reason)
            }
        }
    }
}

async fn transfer(
    channel: &mut SftpChannel,
    path: &[u8],
    destination: &Arc<dyn CopyDestination>,
    owned_handle: &mut Option<Vec<u8>>,
    io: &IoContext,
) -> Result<(CapturedFile, SftpFileStamp), StorageFailure> {
    let read_bytes = maximum_read(channel, io).await?;
    let stamp = observe_file(channel, wire::FXP_LSTAT, path, io).await?;
    if stamp.size > MAX_CAPTURE_BYTES {
        return Err(StorageFailure::Copy(CopyRefusal::SizeLimit));
    }
    *owned_handle = Some(open_file(channel, path, io).await?);
    let handle = owned_handle.as_deref().ok_or(StorageFailure::Internal)?;
    revalidate(channel, wire::FXP_FSTAT, handle, stamp, io).await?;

    let opening_destination = Arc::clone(destination);
    let mut writer = io
        .run_blocking(move |work| {
            work.checkpoint()?;
            opening_destination
                .reserve(stamp.size)
                .map_err(StorageFailure::Copy)
        })
        .await?;
    io.checkpoint()?;
    destination.progress(0, Some(stamp.size));
    let mut reported_at = Instant::now();
    let mut offset = 0u64;
    while offset < stamp.size {
        let boundary = stamp.size.min(offset + REVALIDATION_BYTES);
        while offset < boundary {
            let window = read_window(channel, handle, offset, boundary, read_bytes, io).await?;
            offset += window.len() as u64;
            writer = io
                .run_blocking(move |work| {
                    work.checkpoint()?;
                    writer.append(&window).map_err(StorageFailure::Copy)?;
                    work.checkpoint()?;
                    Ok(writer)
                })
                .await?;
            if reported_at.elapsed() >= PROGRESS_INTERVAL {
                destination.progress(offset, Some(stamp.size));
                reported_at = Instant::now();
            }
        }
        if offset < stamp.size {
            revalidate(channel, wire::FXP_FSTAT, handle, stamp, io).await?;
        }
    }
    let eof = read_one(channel, handle, stamp.size, 1, io).await?;
    if eof.kind != wire::FXP_STATUS || status(&eof, channel.limits())? != wire::FX_EOF {
        return Err(StorageFailure::SourceChanged);
    }
    revalidate(channel, wire::FXP_FSTAT, handle, stamp, io).await?;
    let max_reply = status_ceiling(channel);
    let close = channel
        .exchange(wire::FXP_CLOSE, max_reply, |frame| frame.string(handle), io)
        .await?;
    let status_code = status(&close, channel.limits())?;
    if status_code != wire::FX_OK {
        return Err(status_failure(status_code));
    }
    owned_handle.take();
    revalidate(channel, wire::FXP_LSTAT, path, stamp, io).await?;
    let file = io
        .run_blocking(move |work| {
            work.checkpoint()?;
            let file = writer.seal(stamp.size).map_err(StorageFailure::Copy)?;
            work.checkpoint()?;
            Ok(file)
        })
        .await?;
    Ok((file, stamp))
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
        .unwrap_or(0)
}

async fn maximum_read(channel: &mut SftpChannel, io: &IoContext) -> Result<u32, StorageFailure> {
    if !channel.offers(wire::LIMITS_EXTENSION) {
        return Ok(READ_BYTES);
    }
    let reply = channel
        .call(wire::FXP_EXTENDED, wire::LIMITS_EXTENSION, io)
        .await?;
    if reply.kind != wire::FXP_EXTENDED_REPLY {
        return Err(StorageFailure::Protocol);
    }
    let (packet, read) = wire::read_copy_limits(&reply.payload).map_err(wire_failure)?;
    channel.narrow_outbound(packet);
    let body = if packet == 0 {
        u64::MAX
    } else {
        packet.saturating_sub(u64::from(DATA_FRAME_OVERHEAD))
    };
    let read = if read == 0 { u64::MAX } else { read };
    let maximum = body.min(read).min(u64::from(READ_BYTES)) as u32;
    if maximum == 0 {
        return Err(StorageFailure::Limit(crate::LimitAxis::ProtocolInput));
    }
    Ok(maximum)
}

async fn observe_file(
    channel: &mut SftpChannel,
    verb: u8,
    target: &[u8],
    io: &IoContext,
) -> Result<SftpFileStamp, StorageFailure> {
    let reply = channel.call(verb, target, io).await?;
    let attributes = match reply.kind {
        wire::FXP_ATTRS => {
            wire::read_attrs_reply(&reply.payload, channel.limits()).map_err(wire_failure)?
        }
        wire::FXP_STATUS => return Err(status_failure(status(&reply, channel.limits())?)),
        _ => return Err(StorageFailure::Protocol),
    };
    if entry_kind(attributes) != EntryKind::File {
        return Err(StorageFailure::NotFile);
    }
    Ok(SftpFileStamp {
        size: attributes
            .size
            .ok_or(StorageFailure::Copy(CopyRefusal::MissingSize))?,
        modified_seconds: attributes
            .mtime
            .ok_or(StorageFailure::Copy(CopyRefusal::MissingModified))?,
    })
}

async fn revalidate(
    channel: &mut SftpChannel,
    verb: u8,
    target: &[u8],
    expected: SftpFileStamp,
    io: &IoContext,
) -> Result<(), StorageFailure> {
    match observe_file(channel, verb, target, io).await {
        Ok(actual) if actual == expected => Ok(()),
        Ok(_)
        | Err(StorageFailure::NotFile | StorageFailure::NotFound | StorageFailure::Copy(_)) => {
            Err(StorageFailure::SourceChanged)
        }
        Err(error) => Err(error),
    }
}

async fn open_file(
    channel: &mut SftpChannel,
    path: &[u8],
    io: &IoContext,
) -> Result<Vec<u8>, StorageFailure> {
    let reply = channel
        .call_with(
            wire::FXP_OPEN,
            |frame| frame.string(path).u32(wire::FXF_READ).u32(0),
            io,
        )
        .await?;
    match reply.kind {
        wire::FXP_HANDLE => wire::read_handle(&reply.payload, channel.limits())
            .map(<[u8]>::to_vec)
            .map_err(wire_failure),
        wire::FXP_STATUS => Err(status_failure(status(&reply, channel.limits())?)),
        _ => Err(StorageFailure::Protocol),
    }
}

fn status_ceiling(channel: &SftpChannel) -> u32 {
    2 * channel.limits().max_status_text + 32
}

fn read_fields(request: Request, handle: &[u8], offset: u64, length: u32) -> Request {
    request.string(handle).u64(offset).u32(length)
}

async fn read_one(
    channel: &mut SftpChannel,
    handle: &[u8],
    offset: u64,
    length: u32,
    io: &IoContext,
) -> Result<Frame, StorageFailure> {
    let ceiling = status_ceiling(channel).max(length + DATA_FRAME_OVERHEAD);
    channel
        .exchange(
            wire::FXP_READ,
            ceiling,
            |request| read_fields(request, handle, offset, length),
            io,
        )
        .await
}

fn body<'a>(
    channel: &SftpChannel,
    reply: &'a Frame,
    length: u32,
    io: &IoContext,
) -> Result<&'a [u8], StorageFailure> {
    match reply.kind {
        wire::FXP_DATA => {
            let bytes = wire::read_data(&reply.payload, length).map_err(wire_failure)?;
            if bytes.is_empty() {
                return Err(StorageFailure::Protocol);
            }
            let count = bytes.len() as u64;
            io.source_io(count)?.consumed(count)?;
            Ok(bytes)
        }
        wire::FXP_STATUS => {
            let code = status(reply, channel.limits())?;
            Err(if code == wire::FX_EOF {
                StorageFailure::Copy(CopyRefusal::EarlyEnd)
            } else {
                status_failure(code)
            })
        }
        _ => Err(StorageFailure::Protocol),
    }
}

async fn read_window(
    channel: &mut SftpChannel,
    handle: &[u8],
    start: u64,
    boundary: u64,
    maximum: u32,
    io: &IoContext,
) -> Result<Vec<u8>, StorageFailure> {
    let mut outstanding = BTreeMap::new();
    let mut parts = Vec::with_capacity(READ_WINDOW);
    let mut offset = start;
    let window_length = (boundary - start).min(u64::from(maximum) * READ_WINDOW as u64);
    channel.expect_replies(
        (window_length as u32)
            + (status_ceiling(channel) + DATA_FRAME_OVERHEAD) * READ_WINDOW as u32,
    );
    while offset < start + window_length {
        let length = (start + window_length - offset).min(u64::from(maximum)) as u32;
        let (id, frame) = channel.encode_request(wire::FXP_READ, |request| {
            read_fields(request, handle, offset, length)
        })?;
        outstanding.insert(id, parts.len());
        parts.push((offset, length, Vec::new()));
        channel.send_frame(&frame, io).await?;
        offset += u64::from(length);
    }
    while !outstanding.is_empty() {
        let (id, reply) = channel.reply(io).await?;
        let index = outstanding.remove(&id).ok_or(StorageFailure::Protocol)?;
        let (_, length, bytes) = &mut parts[index];
        bytes.extend_from_slice(body(channel, &reply, *length, io)?);
    }
    let mut window = Vec::with_capacity(window_length as usize);
    for (offset, length, bytes) in parts {
        window.extend_from_slice(&bytes);
        let mut accepted = bytes.len() as u32;
        for _ in 0..SHORT_READ_LIMIT {
            if accepted == length {
                break;
            }
            let remaining = length - accepted;
            let reply =
                read_one(channel, handle, offset + u64::from(accepted), remaining, io).await?;
            let bytes = body(channel, &reply, remaining, io)?;
            window.extend_from_slice(bytes);
            accepted += bytes.len() as u32;
        }
        if accepted != length {
            return Err(StorageFailure::Limit(crate::LimitAxis::LogicalRequests));
        }
    }
    Ok(window)
}
