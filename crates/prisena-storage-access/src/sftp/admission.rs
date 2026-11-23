//! Optional Host observation hooks for the requests of one SFTP operation.

use std::future::Future;

use tokio::time::{Instant, timeout_at};

use crate::{IoContext, OperationUsage, StorageFailure};

use super::socket::SocketControl;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SftpBrowseStep {
    Authenticate,
    Request,
    ReadDirectory,
    CloseDirectory,
    SendEof,
    JoinConnection,
}

pub trait SftpBrowseAdmission: Send + Sync {
    fn reserves_foreground_attempt(&self) -> bool;

    fn admit(
        &self,
        step: SftpBrowseStep,
        wire_ceiling: u64,
    ) -> Result<Box<dyn SftpBrowseTicket>, StorageFailure>;

    /// Attach the parsed names to the preceding READDIR reply in source order.
    fn directory_page(&self, entries: usize, inspected: u32, omitted: u32);
}

pub trait SftpBrowseTicket: Send {
    fn complete(
        self: Box<Self>,
        usage: OperationUsage,
        result: Result<(), StorageFailure>,
    ) -> Result<(), StorageFailure>;
}

impl IoContext {
    pub(super) fn reserve_last_sftp_attempt(&self) -> bool {
        self.sftp_admission
            .as_ref()
            .is_some_and(|admission| admission.reserves_foreground_attempt())
    }
}

struct InFlight<'a> {
    ticket: Option<Box<dyn SftpBrowseTicket>>,
    io: &'a IoContext,
    before: OperationUsage,
}

impl InFlight<'_> {
    fn settle(&mut self, result: Result<(), StorageFailure>) -> Result<(), StorageFailure> {
        let Some(ticket) = self.ticket.take() else {
            return Ok(());
        };
        let after = self.io.usage();
        let delta = OperationUsage {
            logical_requests: after.logical_requests - self.before.logical_requests,
            physical_attempts: after.physical_attempts - self.before.physical_attempts,
            source_bytes: after.source_bytes - self.before.source_bytes,
            wire_bytes: after.wire_bytes - self.before.wire_bytes,
            sign_ins: after.sign_ins - self.before.sign_ins,
        };
        ticket.complete(delta, result)
    }
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        let reason = self
            .io
            .checkpoint()
            .err()
            .unwrap_or(StorageFailure::Canceled);
        let _ = self.settle(Err(reason));
    }
}

pub(super) async fn observe<T>(
    io: &IoContext,
    step: SftpBrowseStep,
    wire_ceiling: u64,
    work: impl Future<Output = Result<T, StorageFailure>>,
) -> Result<T, StorageFailure> {
    let Some(admission) = &io.sftp_admission else {
        return work.await;
    };
    io.checkpoint()?;
    let ticket = admission.admit(step, wire_ceiling)?;
    let mut active = InFlight {
        ticket: Some(ticket),
        io,
        before: io.usage(),
    };
    let result = work.await;
    active.settle(result.as_ref().map(|_| ()).map_err(Clone::clone))?;
    result
}

pub(super) async fn observe_cleanup<T>(
    io: &IoContext,
    control: &SocketControl,
    step: SftpBrowseStep,
    wire_ceiling: u64,
    deadline: Instant,
    work: impl Future<Output = Result<T, StorageFailure>>,
) -> Result<T, StorageFailure> {
    control.pause_for_cleanup();
    let deadline = deadline.min(io.deadline().into());
    observe(io, step, wire_ceiling, async {
        let _window = control.cleanup_window(wire_ceiling, deadline)?;
        timeout_at(deadline, work)
            .await
            .map_err(|_| StorageFailure::Deadline)?
    })
    .await
}
