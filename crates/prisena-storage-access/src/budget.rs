use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::session::Operation;
use crate::{LimitAxis, OperationUsage, Reply, StorageFailure, lock};

const MIB: u32 = 1024 * 1024;
pub const MAX_RANGE_BYTES: u32 = 8 * MIB;
pub const JOB_ACTIVE_RANGES: usize = 8;
pub const PROCESS_ACTIVE_RANGES: usize = 32;
pub const JOB_QUEUED_RANGES: usize = 16;
pub const PROCESS_QUEUED_RANGES: usize = 64;
pub const JOB_RANGE_BUFFER_BYTES: u32 = 64 * MIB;
pub const PROCESS_RANGE_BUFFER_BYTES: u32 = 128 * MIB;
pub const SIGN_INS_PER_CONNECTION: usize = 4;
pub const SIGN_IN_WINDOW: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OperationEnvelope {
    duration: Duration,
    logical_requests: u64,
    physical_attempts: u64,
    source_bytes: u64,
    wire_bytes: u64,
    inspected_entries: u32,
}

impl OperationEnvelope {
    pub fn wall_time(self) -> Duration {
        self.duration
    }

    /// Keep an adapter's admitted directory Slice inside the shared envelope.
    pub fn narrow_directory(self, wire_bytes: u64, inspected_entries: u32) -> Self {
        Self {
            wire_bytes: self.wire_bytes.min(wire_bytes),
            inspected_entries: self.inspected_entries.min(inspected_entries),
            ..self
        }
    }
}

const fn envelope(
    seconds: u64,
    logical_requests: u64,
    physical_attempts: u64,
    source_mib: u32,
    wire_mib: u32,
) -> OperationEnvelope {
    OperationEnvelope {
        duration: Duration::from_secs(seconds),
        logical_requests,
        physical_attempts,
        source_bytes: source_mib as u64 * MIB as u64,
        wire_bytes: wire_mib as u64 * MIB as u64,
        inspected_entries: crate::MAX_DIRECTORY_ENTRIES,
    }
}

pub const OPEN_ENVELOPE: OperationEnvelope = envelope(60, 8_192, 12_288, 512, 768);
pub const LIVE_READ_ENVELOPE: OperationEnvelope = envelope(60, 2_048, 3_072, 256, 384);
pub const QUERY_ENVELOPE: OperationEnvelope = envelope(300, 20_000, 30_000, 2_048, 3_072);
pub const PHYSICAL_READ_ENVELOPE: OperationEnvelope = envelope(15, 64, 96, 4, 16);
pub const LIST_DIRECTORY_ENVELOPE: OperationEnvelope = envelope(15, 64, 192, 0, 64);

/// ADR-0242's finite pre-submission copy. One 512 MiB file has 16,384 full
/// reads of 32 KiB. The remaining calls cover bounded short replies, source
/// observations and retirement under the original operation.
#[cfg(feature = "sftp")]
pub const CAPTURE_COPY_ENVELOPE: OperationEnvelope = envelope(600, 32_768, 32_800, 512, 768);

/// One FTPS control connection and one data connection. Reserve both TLS
/// handshakes, bounded control traffic and cleanup beside the body allowance.
#[cfg(feature = "ftps")]
pub const FTPS_CAPTURE_ENVELOPE: OperationEnvelope = envelope(600, 64, 80, 512, 1_028);

/// One continuous MLSD traversal. Its output windows issue no extra commands.
#[cfg(feature = "ftps")]
pub fn ftps_directory_envelope(wire_bytes: u64, inspected_entries: u32) -> OperationEnvelope {
    OperationEnvelope {
        wire_bytes: LIST_DIRECTORY_ENVELOPE.wire_bytes.min(wire_bytes),
        inspected_entries: inspected_entries.min(1_000_000),
        ..LIST_DIRECTORY_ENVELOPE
    }
}

pub(crate) struct OperationBudget {
    envelope: OperationEnvelope,
    counters: Mutex<OperationCounters>,
}

#[derive(Default)]
struct OperationCounters {
    used: OperationUsage,
    source_in_progress: u64,
    wire_in_progress: u64,
}

impl OperationBudget {
    /// Refuse a read whose required work cannot fit even if queued calls finish.
    pub(crate) fn check_range(&self, bytes: u32) -> Result<(), StorageFailure> {
        let counters = lock(&self.counters);
        let used = counters.used;
        if used.logical_requests >= self.envelope.logical_requests {
            return Err(StorageFailure::Limit(LimitAxis::LogicalRequests));
        }
        if used.physical_attempts >= self.envelope.physical_attempts {
            return Err(StorageFailure::Limit(LimitAxis::PhysicalAttempts));
        }
        if u64::from(bytes) > self.envelope.source_bytes - used.source_bytes {
            return Err(StorageFailure::Limit(LimitAxis::SourceBytes));
        }
        Ok(())
    }

    pub(crate) fn new(envelope: OperationEnvelope) -> Self {
        Self {
            envelope,
            counters: Mutex::default(),
        }
    }
}

pub(crate) struct RangeCapacity {
    active: Arc<Semaphore>,
    buffers: Arc<Semaphore>,
    queue: Semaphore,
}

impl RangeCapacity {
    fn new(active: usize, buffers: u32, queue: usize) -> Self {
        Self {
            active: Arc::new(Semaphore::new(active)),
            buffers: Arc::new(Semaphore::new(buffers as usize)),
            queue: Semaphore::new(queue),
        }
    }

    pub(crate) fn job() -> Self {
        Self::new(JOB_ACTIVE_RANGES, JOB_RANGE_BUFFER_BYTES, JOB_QUEUED_RANGES)
    }
}

pub(crate) struct RangeScheduler {
    capacity: RangeCapacity,
    admission: Mutex<()>,
    changed: Notify,
}

impl Default for RangeScheduler {
    fn default() -> Self {
        Self {
            capacity: RangeCapacity::new(
                PROCESS_ACTIVE_RANGES,
                PROCESS_RANGE_BUFFER_BYTES,
                PROCESS_QUEUED_RANGES,
            ),
            admission: Mutex::new(()),
            changed: Notify::new(),
        }
    }
}

impl RangeScheduler {
    pub(crate) async fn take(
        self: &Arc<Self>,
        job: &RangeCapacity,
        len: u32,
    ) -> Result<RangeSlot, StorageFailure> {
        let (job_queued, process_queued) = {
            let _admission = lock(&self.admission);
            if let Some(slot) = self.try_take(job, len) {
                return Ok(slot);
            }
            let job_queued = job
                .queue
                .try_acquire()
                .map_err(|_| StorageFailure::Limit(LimitAxis::JobQueue))?;
            let process_queued = self
                .capacity
                .queue
                .try_acquire()
                .map_err(|_| StorageFailure::Limit(LimitAxis::ProcessQueue))?;
            (job_queued, process_queued)
        };
        loop {
            // Register before checking permits so the last release cannot be lost.
            let changed = self.changed.notified();
            {
                let _admission = lock(&self.admission);
                if let Some(slot) = self.try_take(job, len) {
                    drop((job_queued, process_queued));
                    return Ok(slot);
                }
            }
            changed.await;
        }
    }

    fn try_take(self: &Arc<Self>, job: &RangeCapacity, len: u32) -> Option<RangeSlot> {
        let permits = [
            job.active.clone().try_acquire_owned().ok()?,
            self.capacity.active.clone().try_acquire_owned().ok()?,
            job.buffers.clone().try_acquire_many_owned(len).ok()?,
            self.capacity
                .buffers
                .clone()
                .try_acquire_many_owned(len)
                .ok()?,
        ];
        Some(RangeSlot {
            permits: Some(permits),
            scheduler: self.clone(),
        })
    }
}

pub(crate) struct RangeSlot {
    permits: Option<[OwnedSemaphorePermit; 4]>,
    scheduler: Arc<RangeScheduler>,
}

impl Drop for RangeSlot {
    fn drop(&mut self) {
        drop(self.permits.take());
        self.scheduler.changed.notify_waiters();
    }
}

/// Keeps a range slot and its buffer capacity through response delivery.
pub struct RangeBytes {
    bytes: Box<[u8]>,
    _slot: RangeSlot,
}

impl RangeBytes {
    pub(crate) fn new(bytes: Box<[u8]>, slot: RangeSlot) -> Self {
        Self { bytes, _slot: slot }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl fmt::Debug for RangeBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RangeBytes")
            .field("len", &self.bytes.len())
            .finish()
    }
}

pub type RangeReply = Reply<RangeBytes>;

#[derive(Default)]
pub(crate) struct SignInLimiter(Mutex<HashMap<String, VecDeque<Instant>>>);

impl SignInLimiter {
    fn attempt(&self, connection: &str, reserve_last: bool) -> Result<(), StorageFailure> {
        let mut attempts = lock(&self.0);
        let now = Instant::now();
        attempts.retain(|_, times| {
            while times
                .front()
                .is_some_and(|previous| now.duration_since(*previous) >= SIGN_IN_WINDOW)
            {
                times.pop_front();
            }
            !times.is_empty()
        });
        let history = attempts.entry(connection.to_owned()).or_default();
        if history.len() >= SIGN_INS_PER_CONNECTION - usize::from(reserve_last) {
            return Err(StorageFailure::Limit(LimitAxis::SignInAttempts));
        }
        history.push_back(now);
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn only_foreground_may_spend_the_last_shared_connection_attempt() {
    let limiter = SignInLimiter::default();
    limiter.attempt("fixture", true).unwrap();
    limiter.attempt("fixture", false).unwrap();
    limiter.attempt("fixture", true).unwrap();
    assert_eq!(
        limiter.attempt("fixture", true),
        Err(StorageFailure::Limit(LimitAxis::SignInAttempts)),
    );
    limiter.attempt("fixture", false).unwrap();
    assert_eq!(
        limiter.attempt("fixture", false),
        Err(StorageFailure::Limit(LimitAxis::SignInAttempts)),
    );
}

/// Hold through the sign-in exchange and any blocking credential lookup
/// that survives its async waiter. Clones share the one counted permit.
#[derive(Clone)]
pub struct SignInPermit {
    _permit: Arc<OwnedSemaphorePermit>,
    #[cfg(feature = "hdfs-kerberos")]
    pub(crate) attempt: u64,
}

#[derive(Clone)]
pub struct IoContext {
    operation: Arc<Operation>,
    canceled: CancellationToken,
    sign_ins: Arc<SignInLimiter>,
    accounting: Arc<Mutex<CallAccounting>>,
    tasks: TaskTracker,
    admission: Option<crate::CallAdmission>,
    #[cfg(feature = "ftps")]
    ftps_stop: Option<crate::ftps::FtpsBrowseStop>,
    #[cfg(feature = "sftp")]
    pub(crate) sftp_admission: Option<Arc<dyn crate::sftp::SftpBrowseAdmission>>,
    #[cfg(feature = "sftp")]
    pub(crate) sftp_copy: bool,
}

#[derive(Default)]
struct CallAccounting {
    usage: OperationUsage,
    #[cfg(feature = "hdfs")]
    negotiated_protection: Option<crate::NegotiatedProtection>,
}

impl IoContext {
    pub(crate) fn new(
        operation: Arc<Operation>,
        canceled: CancellationToken,
        sign_ins: Arc<SignInLimiter>,
        admission: Option<crate::CallAdmission>,
    ) -> Self {
        Self {
            operation,
            canceled,
            sign_ins,
            accounting: Arc::default(),
            tasks: TaskTracker::new(),
            admission,
            #[cfg(feature = "ftps")]
            ftps_stop: None,
            #[cfg(feature = "sftp")]
            sftp_admission: None,
            #[cfg(feature = "sftp")]
            sftp_copy: false,
        }
    }

    pub fn deadline(&self) -> Instant {
        self.operation.id.deadline()
    }

    #[cfg(any(
        feature = "hdfs-kerberos",
        feature = "s3",
        feature = "sftp",
        feature = "ftps"
    ))]
    pub(crate) fn session_key(&self) -> &crate::StorageSessionKey {
        &self.operation.session.key
    }

    #[cfg(feature = "sftp")]
    pub(crate) fn sftp_credentials(
        &self,
    ) -> &tokio::sync::Mutex<crate::sftp::OperationCredentials> {
        &self.operation.sftp
    }

    #[cfg(feature = "ftps")]
    pub(crate) fn ftps_credentials(
        &self,
    ) -> &tokio::sync::Mutex<crate::ftps::OperationCredentials> {
        &self.operation.ftps
    }

    #[cfg(any(feature = "sftp", feature = "ftps"))]
    pub(crate) fn inspected_entry_ceiling(&self) -> u32 {
        self.operation.budget.envelope.inspected_entries
    }

    #[cfg(feature = "hdfs-kerberos")]
    pub(crate) fn operation(&self) -> &Operation {
        &self.operation
    }

    #[cfg(feature = "hdfs-kerberos")]
    pub(crate) fn pause_rejected_hdfs_authentication(
        &self,
        permit: &SignInPermit,
    ) -> Result<(), StorageFailure> {
        self.checkpoint()?;
        self.operation
            .pause_rejected_hdfs_authentication(permit.attempt, self);
        Ok(())
    }

    pub fn checkpoint(&self) -> Result<(), StorageFailure> {
        if let Some(reason) = self.operation.stop_reason() {
            return Err(reason);
        }
        if self.canceled.is_cancelled() {
            return Err(StorageFailure::Canceled);
        }
        #[cfg(feature = "ftps")]
        if let Some(stop) = &self.ftps_stop {
            if stop.revoked.is_cancelled() {
                return Err(StorageFailure::Revoked);
            }
            if stop.canceled.is_cancelled() {
                return Err(StorageFailure::Canceled);
            }
        }
        if let Some(admission) = &self.admission {
            admission.checkpoint()?;
        }
        Ok(())
    }

    pub(crate) async fn stopped(&self) -> StorageFailure {
        tokio::select! {
            _ = self.canceled.cancelled() => {}
            _ = self.wait_for_ftps_stop() => {}
            _ = tokio::time::sleep_until(self.deadline().into()) => {}
        }
        self.checkpoint().err().unwrap_or(StorageFailure::Deadline)
    }

    #[cfg(feature = "ftps")]
    pub(crate) fn set_ftps_stop(&mut self, stop: crate::ftps::FtpsBrowseStop) {
        self.ftps_stop = Some(stop);
    }

    async fn wait_for_ftps_stop(&self) {
        #[cfg(feature = "ftps")]
        if let Some(stop) = &self.ftps_stop {
            tokio::select! {
                () = stop.canceled.cancelled() => {}
                () = stop.revoked.cancelled() => {}
            }
            return;
        }
        std::future::pending::<()>().await;
    }

    #[cfg(any(feature = "ftps", feature = "sftp"))]
    fn ftps_browser_revoked(&self) -> bool {
        #[cfg(feature = "ftps")]
        return self
            .ftps_stop
            .as_ref()
            .is_some_and(|stop| stop.revoked.is_cancelled());
        #[cfg(not(feature = "ftps"))]
        false
    }

    #[cfg(any(feature = "ftps", feature = "sftp"))]
    async fn wait_for_ftps_revocation(&self) {
        #[cfg(feature = "ftps")]
        if let Some(stop) = &self.ftps_stop {
            return stop.revoked.cancelled().await;
        }
        std::future::pending::<()>().await;
    }

    #[cfg(any(feature = "ftps", feature = "sftp"))]
    pub(crate) fn transfer_cleanup_checkpoint(&self) -> Result<(), StorageFailure> {
        if self.operation.session.revoked.is_cancelled() || self.ftps_browser_revoked() {
            Err(StorageFailure::Revoked)
        } else {
            Ok(())
        }
    }

    #[cfg(any(feature = "ftps", feature = "sftp"))]
    pub(crate) async fn transfer_cleanup_revoked(&self) {
        tokio::select! {
            () = self.operation.session.revoked.cancelled() => {}
            () = self.wait_for_ftps_revocation() => {}
        }
    }

    /// Count a logical request immediately before dispatch.
    pub fn request(&self) -> Result<(), StorageFailure> {
        self.checkpoint()?;
        let mut counts = lock(&self.operation.budget.counters);
        increment(
            &mut counts.used.logical_requests,
            self.operation.budget.envelope.logical_requests,
            LimitAxis::LogicalRequests,
        )?;
        lock(&self.accounting).usage.logical_requests += 1;
        Ok(())
    }

    /// Count each physical attempt, including retries that later fail.
    pub fn attempt(&self) -> Result<(), StorageFailure> {
        self.checkpoint()?;
        let mut counts = lock(&self.operation.budget.counters);
        if let Some(admission) = &self.admission {
            admission.dispatch()?;
        }
        increment(
            &mut counts.used.physical_attempts,
            self.operation.budget.envelope.physical_attempts,
            LimitAxis::PhysicalAttempts,
        )?;
        lock(&self.accounting).usage.physical_attempts += 1;
        Ok(())
    }

    /// Used only after a transfer socket enters an admitted cleanup
    /// window. A stopped operation can no longer use ordinary dispatch.
    #[cfg(any(feature = "ftps", feature = "sftp"))]
    pub(crate) fn transfer_cleanup_command(&self) -> Result<(), StorageFailure> {
        let budget = &self.operation.budget;
        let mut counts = lock(&budget.counters);
        if counts.used.physical_attempts >= budget.envelope.physical_attempts {
            return Err(StorageFailure::Limit(LimitAxis::PhysicalAttempts));
        }
        increment(
            &mut counts.used.logical_requests,
            budget.envelope.logical_requests,
            LimitAxis::LogicalRequests,
        )?;
        counts.used.physical_attempts += 1;
        let mut accounting = lock(&self.accounting);
        accounting.usage.logical_requests += 1;
        accounting.usage.physical_attempts += 1;
        Ok(())
    }

    pub async fn sign_in(&self) -> Result<SignInPermit, StorageFailure> {
        self.debit_sign_in(self.reserve_sign_in().await?, false)
    }

    pub(crate) async fn reserve_sign_in(
        &self,
    ) -> Result<tokio::sync::OwnedSemaphorePermit, StorageFailure> {
        self.checkpoint()?;
        let session = &self.operation.session;
        let permit = tokio::select! {
            biased;
            reason = self.stopped() => return Err(reason),
            reason = session.wait_until_draining() => {
                self.checkpoint()?;
                return Err(reason);
            }
            permit = session.sign_in.clone().acquire_owned() => {
                permit.map_err(|_| StorageFailure::Internal)?
            }
        };
        Ok(permit)
    }

    pub(crate) fn debit_sign_in(
        &self,
        permit: tokio::sync::OwnedSemaphorePermit,
        reserve_last: bool,
    ) -> Result<SignInPermit, StorageFailure> {
        self.checkpoint()?;
        let session = &self.operation.session;
        session.authorize_credential_acquisition(|| {
            #[cfg(feature = "hdfs-kerberos")]
            let attempt = crate::next_id()?;
            self.sign_ins
                .attempt(&session.key.connection_id, reserve_last)?;
            lock(&self.accounting).usage.sign_ins += 1;
            #[cfg(feature = "hdfs-kerberos")]
            self.operation.record_sign_in(attempt);
            Ok(SignInPermit {
                _permit: Arc::new(permit),
                #[cfg(feature = "hdfs-kerberos")]
                attempt,
            })
        })
    }

    pub fn source_io(&self, maximum: u64) -> Result<ByteAllowance, StorageFailure> {
        self.allow_bytes(ByteKind::Source, maximum, true)
    }

    pub fn wire_io(&self, maximum: u64) -> Result<ByteAllowance, StorageFailure> {
        self.allow_bytes(ByteKind::Wire, maximum, true)
    }

    #[cfg(any(feature = "sftp", feature = "ftps"))]
    pub(crate) fn wire_io_at_most(&self, maximum: u64) -> Result<ByteAllowance, StorageFailure> {
        self.allow_bytes(ByteKind::Wire, maximum, false)
    }

    fn allow_bytes(
        &self,
        kind: ByteKind,
        maximum: u64,
        exact: bool,
    ) -> Result<ByteAllowance, StorageFailure> {
        self.checkpoint()?;
        let budget = &self.operation.budget;
        let mut counters = lock(&budget.counters);
        let (used, in_progress) = kind.counters(&mut counters);
        let remaining = kind.limit(budget.envelope) - *used - *in_progress;
        if exact && maximum > remaining {
            return Err(StorageFailure::Limit(kind.axis()));
        }
        let maximum = maximum.min(remaining);
        *in_progress += maximum;
        Ok(ByteAllowance {
            context: self.clone(),
            kind,
            remaining: maximum,
        })
    }

    /// Execute blocking I/O on the layer's bounded blocking pool. The layer
    /// joins this work before releasing its call's range slot on cancellation.
    pub async fn run_blocking<T, F>(&self, work: F) -> Result<T, StorageFailure>
    where
        T: Send + 'static,
        F: FnOnce(IoContext) -> Result<T, StorageFailure> + Send + 'static,
    {
        self.checkpoint()?;
        let context = self.clone();
        let tracked = self.tasks.token();
        tokio::task::spawn_blocking(move || {
            let _tracked = tracked;
            context.checkpoint()?;
            work(context)
        })
        .await
        .map_err(|_| StorageFailure::Internal)?
    }

    pub(crate) fn usage(&self) -> OperationUsage {
        lock(&self.accounting).usage
    }

    pub(crate) fn negotiated_protection(&self) -> Option<crate::NegotiatedProtection> {
        #[cfg(feature = "hdfs")]
        {
            lock(&self.accounting).negotiated_protection.clone()
        }
        #[cfg(not(feature = "hdfs"))]
        None
    }

    #[cfg(feature = "hdfs")]
    pub(crate) fn observe_protection(&self, protection: crate::NegotiatedProtection) {
        self.hdfs_state().observe_protection(&protection);
        lock(&self.accounting).negotiated_protection = Some(protection);
    }

    #[cfg(feature = "hdfs-kerberos")]
    pub(crate) fn observe_data_node(
        &self,
        name_node: &crate::NegotiatedProtection,
        data_node: prisena_hdfs_nn::DataNodeProtection,
    ) {
        let protection = self.hdfs_state().observe_data_node(name_node, data_node);
        lock(&self.accounting).negotiated_protection = Some(protection);
    }

    #[cfg(feature = "hdfs")]
    pub(crate) fn hdfs_state(&self) -> &crate::hdfs::OperationState {
        self.operation
            .hdfs
            .get_or_init(crate::hdfs::OperationState::default)
    }

    #[cfg(feature = "s3")]
    pub(crate) fn s3_state(&self) -> &crate::s3::OperationState {
        self.operation
            .s3
            .get_or_init(crate::s3::OperationState::default)
    }

    #[cfg(any(feature = "s3", feature = "sftp", feature = "ftps"))]
    pub(crate) fn authorize_credential<T>(
        &self,
        admit: impl FnOnce() -> Result<T, StorageFailure>,
    ) -> Result<T, StorageFailure> {
        self.operation.session.authorize_credential_acquisition(|| {
            if let Some(reason) = self.operation.stop_reason() {
                return Err(reason);
            }
            admit()
        })
    }

    #[cfg(any(feature = "hdfs", feature = "s3"))]
    pub(crate) fn can_read_source(&self) -> bool {
        self.operation.budget.envelope.source_bytes != 0
    }

    #[cfg(feature = "sftp")]
    pub(crate) fn track_socket(&self) -> tokio_util::task::task_tracker::TaskTrackerToken {
        self.tasks.token()
    }

    pub(crate) async fn drain_tasks(&self) {
        self.tasks.close();
        self.tasks.wait().await;
    }

    #[cfg(feature = "ftps")]
    pub(crate) fn has_pending_tasks(&self) -> bool {
        !self.tasks.is_empty()
    }
}

fn increment(used: &mut u64, limit: u64, axis: LimitAxis) -> Result<(), StorageFailure> {
    if *used >= limit {
        return Err(StorageFailure::Limit(axis));
    }
    *used += 1;
    Ok(())
}

#[derive(Clone, Copy)]
enum ByteKind {
    Source,
    Wire,
}

impl ByteKind {
    fn axis(self) -> LimitAxis {
        match self {
            Self::Source => LimitAxis::SourceBytes,
            Self::Wire => LimitAxis::WireBytes,
        }
    }

    fn limit(self, envelope: OperationEnvelope) -> u64 {
        match self {
            Self::Source => envelope.source_bytes,
            Self::Wire => envelope.wire_bytes,
        }
    }

    fn counters(self, counts: &mut OperationCounters) -> (&mut u64, &mut u64) {
        match self {
            Self::Source => (
                &mut counts.used.source_bytes,
                &mut counts.source_in_progress,
            ),
            Self::Wire => (&mut counts.used.wire_bytes, &mut counts.wire_in_progress),
        }
    }

    fn call_bytes(self, usage: &mut OperationUsage) -> &mut u64 {
        match self {
            Self::Source => &mut usage.source_bytes,
            Self::Wire => &mut usage.wire_bytes,
        }
    }
}

/// Caps one I/O's length against the shared operation counter before issuing
/// it. Report the bytes actually consumed, including partial or failed I/O.
pub struct ByteAllowance {
    context: IoContext,
    kind: ByteKind,
    remaining: u64,
}

impl ByteAllowance {
    #[cfg(any(feature = "s3", feature = "sftp", feature = "ftps"))]
    pub(crate) fn remaining(&self) -> u64 {
        self.remaining
    }

    #[cfg(any(feature = "sftp", feature = "ftps"))]
    pub(crate) fn checkpoint(&self) -> Result<(), StorageFailure> {
        self.context.checkpoint()
    }

    #[cfg(any(feature = "ftps", feature = "sftp"))]
    pub(crate) fn transfer_cleanup_checkpoint(&self) -> Result<(), StorageFailure> {
        self.context.transfer_cleanup_checkpoint()
    }

    #[cfg(feature = "sftp")]
    pub(crate) fn is_sftp_copy(&self) -> bool {
        self.context.sftp_copy
    }

    pub fn consumed(&mut self, bytes: u64) -> Result<(), StorageFailure> {
        if bytes > self.remaining {
            return Err(StorageFailure::Limit(self.kind.axis()));
        }
        let mut counters = lock(&self.context.operation.budget.counters);
        let (used, in_progress) = self.kind.counters(&mut counters);
        *in_progress -= bytes;
        *used += bytes;
        *self
            .kind
            .call_bytes(&mut lock(&self.context.accounting).usage) += bytes;
        self.remaining -= bytes;
        Ok(())
    }
}

impl Drop for ByteAllowance {
    fn drop(&mut self) {
        let mut counters = lock(&self.context.operation.budget.counters);
        let (_, in_progress) = self.kind.counters(&mut counters);
        *in_progress -= self.remaining;
    }
}
