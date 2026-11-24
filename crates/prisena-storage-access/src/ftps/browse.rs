//! Browser authority for the two requests and the cleanup of one MLSD stream.

use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

use super::DirectoryFacts;
use crate::{
    EntryObservation, IoContext, LimitAxis, OperationUsage, RemoteLocator, RequestScope,
    StorageFailure,
};

pub const BROWSE_WINDOW_ENTRIES: usize = 128;
pub const BROWSE_WINDOW_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone)]
pub struct FtpsBrowseStop {
    pub canceled: CancellationToken,
    pub revoked: CancellationToken,
}

pub struct FtpsBrowseRequest {
    pub scope: RequestScope,
    pub directory: RemoteLocator,
    pub handshake_wire_bytes: u64,
    pub connect_timeout: Duration,
    pub window_bytes: usize,
    pub stop: FtpsBrowseStop,
}

pub struct FtpsDirectoryWindow {
    pub entries: Vec<EntryObservation>,
    pub unrepresentable_entries: u32,
}

#[derive(Debug)]
pub struct FtpsDirectoryEnd {
    pub partial_limit: Option<LimitAxis>,
    pub facts: DirectoryFacts,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FtpsListingCounts {
    pub inspected_entries: u32,
    pub unrepresentable_entries: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FtpsBrowseStep {
    Authenticate,
    List,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FtpsCleanupStep {
    Abort,
    Synchronize,
    Quit,
    JoinTask,
}

pub trait FtpsBrowseAdmission: Send + Sync {
    fn reserves_foreground_attempt(&self) -> bool;

    fn admit(
        &self,
        step: FtpsBrowseStep,
        wire_ceiling: u64,
    ) -> Result<Box<dyn FtpsBrowseTicket>, StorageFailure>;

    fn admit_cleanup(
        &self,
        step: FtpsCleanupStep,
    ) -> Result<Box<dyn FtpsCleanupTicket>, StorageFailure>;
}

pub trait FtpsBrowseTicket: Send + Sync {
    /// Recheck authority before parsing or receiving the next quoted window.
    fn admit_window(&self) -> Result<(), StorageFailure>;

    /// Admit a delivery under the original MLSD dispatch before retaining it.
    fn deliver(
        &self,
        window: FtpsDirectoryWindow,
    ) -> Pin<Box<dyn Future<Output = Result<(), StorageFailure>> + Send + '_>>;

    fn complete(
        self: Box<Self>,
        usage: OperationUsage,
        counts: FtpsListingCounts,
        result: Result<(), StorageFailure>,
    ) -> Result<(), StorageFailure>;
}

#[derive(Clone, Copy)]
pub struct FtpsCleanupAllowance {
    pub bytes: u64,
    pub calls: u64,
    pub deadline: Instant,
}

pub trait FtpsCleanupTicket: Send {
    fn allowance(&self) -> FtpsCleanupAllowance;

    fn complete(self: Box<Self>, bytes: u64, calls: u64);
}

pub(super) struct WindowDelivery<'a> {
    ticket: &'a dyn FtpsBrowseTicket,
    quote: usize,
    pub(super) remaining: usize,
    sent_omissions: u32,
}

impl<'a> WindowDelivery<'a> {
    pub(super) fn new(
        ticket: &'a dyn FtpsBrowseTicket,
        quote: usize,
    ) -> Result<Self, StorageFailure> {
        ticket.admit_window()?;
        Ok(Self {
            ticket,
            quote,
            remaining: quote,
            sent_omissions: 0,
        })
    }

    pub(super) async fn advance(
        &mut self,
        entries: &mut Vec<EntryObservation>,
        omitted: u32,
    ) -> Result<(), StorageFailure> {
        self.deliver(entries, omitted).await?;
        self.ticket.admit_window()?;
        self.remaining = self.quote;
        if entries.capacity() == 0 {
            entries.reserve_exact(BROWSE_WINDOW_ENTRIES);
        }
        Ok(())
    }

    pub(super) async fn deliver(
        &mut self,
        entries: &mut Vec<EntryObservation>,
        omitted: u32,
    ) -> Result<(), StorageFailure> {
        if !entries.is_empty() {
            self.ticket
                .deliver(FtpsDirectoryWindow {
                    entries: std::mem::take(entries),
                    unrepresentable_entries: omitted - self.sent_omissions,
                })
                .await?;
            self.sent_omissions = omitted;
        }
        Ok(())
    }
}

pub(super) struct Request<'a> {
    io: &'a IoContext,
    before: OperationUsage,
    ticket: Option<Box<dyn FtpsBrowseTicket>>,
}

impl<'a> Request<'a> {
    pub(super) fn new(
        io: &'a IoContext,
        admission: &dyn FtpsBrowseAdmission,
        step: FtpsBrowseStep,
        wire_ceiling: u64,
    ) -> Result<Self, StorageFailure> {
        io.checkpoint()?;
        Ok(Self {
            io,
            before: io.usage(),
            ticket: Some(admission.admit(step, wire_ceiling)?),
        })
    }

    pub(super) fn listing_ticket(&self) -> Result<&dyn FtpsBrowseTicket, StorageFailure> {
        self.ticket.as_deref().ok_or(StorageFailure::Internal)
    }

    pub(super) fn complete<T>(
        mut self,
        counts: FtpsListingCounts,
        result: Result<T, StorageFailure>,
    ) -> Result<T, StorageFailure> {
        self.settle(counts, result.as_ref().map(|_| ()).map_err(Clone::clone))?;
        result
    }

    fn settle(
        &mut self,
        counts: FtpsListingCounts,
        result: Result<(), StorageFailure>,
    ) -> Result<(), StorageFailure> {
        let Some(ticket) = self.ticket.take() else {
            return Ok(());
        };
        let after = self.io.usage();
        let before = self.before;
        ticket.complete(
            OperationUsage {
                logical_requests: after.logical_requests - before.logical_requests,
                physical_attempts: after.physical_attempts - before.physical_attempts,
                sign_ins: after.sign_ins - before.sign_ins,
                wire_bytes: after.wire_bytes - before.wire_bytes,
                source_bytes: after.source_bytes - before.source_bytes,
            },
            counts,
            result,
        )
    }
}

impl Drop for Request<'_> {
    fn drop(&mut self) {
        let reason = self
            .io
            .checkpoint()
            .err()
            .unwrap_or(StorageFailure::Canceled);
        let _ = self.settle(FtpsListingCounts::default(), Err(reason));
    }
}
