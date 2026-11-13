//! A serial source-neutral AF_UNIX range client. No hostnames, credentials,
//! protocol-specific requests, source paths or publication receipts occur here.
//!
//! An authenticated Job-control claim produces a move-only pending descriptor;
//! only a complete original-source match and an actual authority/payment adapter
//! can bind it into a Client lease. The original HDFS runtime supplies a
//! sealed account/receipt bridge; application registration, complete native
//! source qualification and sender/control retirement remain separate gates.

use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;

use prisena_format_plugin_contract::grpc::valid_descriptor_ticket;
use prisena_format_plugin_contract::grpc_wire::SupplyReaderRangeRequest;
use prisena_format_plugin_contract::hdfs_reader::Correlation;
use prisena_format_plugin_contract::reader_grant::{self, Grant};
use prisena_format_plugin_contract::reader_range::{
    self, FrozenSource, HEADER_BYTES, Header, Kind, Sequence,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Contract(reader_range::Error),
    Grant(reader_grant::Error),
    Authority,
    Funding,
    Descriptor,
    Clock,
    Io,
    Eof,
    Closed,
    Deadline,
    Limit,
}
impl From<reader_range::Error> for Error {
    fn from(value: reader_range::Error) -> Self {
        Self::Contract(value)
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Contract(_) => "Reader source protocol refused",
            Self::Grant(_) => "Reader source native grant refused",
            Self::Authority => "Reader source authority ended",
            Self::Funding => "Reader source original funding refused",
            Self::Descriptor => "Reader source descriptor refused",
            Self::Clock => "Reader source monotonic clock unavailable",
            Self::Io => "Reader source channel failed",
            Self::Eof => "Reader source channel ended before completion",
            Self::Closed => "Reader source channel closed",
            Self::Deadline => "Reader source original deadline expired",
            Self::Limit => "Reader source original IPC limit exhausted",
        })
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

/// Native-only evidence carrier for one already-paid original Host Format share.
/// Its only constructor is the actual registered runtime callback after
/// authenticated original Source/readiness/partition/FD admission. No public
/// constructor, Default, Clone, decoder or conversion from a wire Budget exists.
/// Its private fields cannot be minted by SDK callers. This type alone creates
/// no Host debit, source grant, transport allowance or retirement/refund proof.
pub struct ImportedHostFormatPartition {
    source: FrozenSource,
    format_bytes: usize,
    quarantine_bytes: usize,
    original: Option<crate::HdfsExecutionHandle>,
}
impl ImportedHostFormatPartition {
    pub fn hdfs_execution(&self) -> Option<&crate::HdfsExecutionHandle> {
        self.original.as_ref()
    }
    pub fn source(&self) -> &FrozenSource {
        &self.source
    }
    pub fn storage_limits(&self) -> (usize, usize) {
        (self.format_bytes, self.quarantine_bytes)
    }
    /// Shape/deadline only. Current source authority remains the actual native
    /// RangeAuthority's responsibility; this is not an authentication fallback.
    pub fn check_storage_bounds(&self) -> Result<()> {
        if self.format_bytes == 0 || self.quarantine_bytes == 0 {
            return Err(Error::Funding);
        }
        self.source.validate(monotonic_ns()?)?;
        Ok(())
    }
    /// Check only this actual range's unchanged original deadline. This does
    /// not replace the channel's post-seal native current-authority fence.
    pub fn check_range_deadline(&self, deadline_ns: u64) -> Result<()> {
        let now = monotonic_ns()?;
        self.source.validate(now)?;
        if deadline_ns <= now || deadline_ns > self.source.deadline_ns() {
            return Err(Error::Deadline);
        }
        Ok(())
    }
}
impl std::fmt::Debug for ImportedHostFormatPartition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ImportedHostFormatPartition([REDACTED])")
    }
}

/// Required concrete native bridge to the ORIGINAL source/Job authority and
/// funding. No implementation is provided by this candidate.
///
/// Before attach the owning adapter must pay this complete Client, control
/// workspace, authority/controller/native storage, the received descriptor and
/// socket capacity under disjoint original local and aggregate subdivisions.
/// Payment must outlive actual close; it cannot be a borrowed/refundable view.
/// The authority owns that original hold independently; forgetting a Client must
/// retain the debit, rather than end a borrow of a refundable outer scope.
/// Output/quarantine storage and all later aliases have separate original holds.
pub trait RangeAuthority: Send + 'static {
    /// Check original cancellation, revocation, Binding/Revision, source/witness,
    /// Generation, both epochs/readiness and frozen local/issuer validity.
    fn check_current(&self, correlation: &Correlation, deadline_ns: u64) -> Result<()>;
    /// Admit the original operation/attempt and worst-case IPC headroom BEFORE
    /// sending. No reset/refund or extra DN retry is created by this lane ID.
    fn admit_request(&mut self, request: &Header, maximum_ipc_bytes: u64) -> Result<()>;
    /// Record each successful syscall's actual bytes even if later admission or
    /// publication fails. This is separate from HDFS socket/validated counters.
    /// Original owner storage must remain paid if accounting refuses afterward.
    fn record_ipc(&mut self, sent: u64, received: u64) -> Result<()>;
    /// Native real-client transition only, after verified ReaderDone and local
    /// lane close. It grants no publication or Host retirement.
    fn reader_done(&mut self) -> Result<()> {
        Ok(())
    }
}

/// Actual original HDFS Open's move-only range input. Its only constructor is
/// the real registered callback after native Source/readiness/partition/FD
/// admission. No credential, anonymous pool, replacement Task or raw FD escapes.
pub struct HdfsReaderInput {
    descriptor: DescriptorLease<HdfsRangeAuthority>,
    partition: ImportedHostFormatPartition,
    execution: crate::HdfsExecutionHandle,
}
impl HdfsReaderInput {
    pub(crate) fn bind(
        pending: PendingDescriptorLease,
        partition: prisena_format_plugin_contract::reader_partition::FormatPartitionGrant,
        execution: crate::HdfsExecutionHandle,
        source: crate::AdapterSourceAuthority,
        gate: crate::reader_job::ReaderGateRef,
    ) -> Result<Self> {
        execution.check_current().map_err(|_| Error::Authority)?;
        source.authorize_live().map_err(|_| Error::Authority)?;
        let bytes = std::mem::size_of::<Client<HdfsRangeAuthority>>()
            .checked_add(HEADER_BYTES)
            .ok_or(Error::Funding)?;
        // Borrow the whole SAME original selected WORK subdivision. Its
        // source-qualified fixed quote includes the complete driver/header/IO
        // overlap; the actual inline owner is a minimum, never an alternative
        // payment or a serialized-length estimate. Metadata P/W remain dynamic.
        let control = execution
            .profile()
            .map_err(|_| Error::Authority)?
            .control_bytes;
        if control < bytes {
            return Err(Error::Funding);
        }
        let layout = std::alloc::Layout::from_size_align(
            bytes,
            std::mem::align_of::<Client<HdfsRangeAuthority>>(),
        )
        .map_err(|_| Error::Funding)?;
        let work = execution
            .start_driver_control(layout)
            .map_err(|_| Error::Funding)?;
        let authority = HdfsRangeAuthority {
            execution: execution.clone(),
            source,
            frozen: partition.source,
            gate,
            _work: work,
        };
        let descriptor = pending.bind(partition.source, authority)?;
        let (format, quarantine) = (
            usize::try_from(partition.format_bytes).map_err(|_| Error::Funding)?,
            usize::try_from(partition.quarantine_bytes).map_err(|_| Error::Funding)?,
        );
        let control = execution
            .profile()
            .map_err(|_| Error::Authority)?
            .control_bytes;
        let partition = ImportedHostFormatPartition {
            source: partition.source,
            format_bytes: format.checked_sub(control).ok_or(Error::Funding)?,
            quarantine_bytes: quarantine,
            original: Some(execution.clone()),
        };
        Ok(Self {
            descriptor,
            partition,
            execution,
        })
    }
    pub fn execution(&self) -> &crate::HdfsExecutionHandle {
        &self.execution
    }

    pub fn into_parts(
        self,
    ) -> (
        DescriptorLease<HdfsRangeAuthority>,
        ImportedHostFormatPartition,
        crate::HdfsExecutionHandle,
    ) {
        (self.descriptor, self.partition, self.execution)
    }
}
/// Selected Rust 1.98.1 Darwin native std Mutex requested Layout. This is a
/// source/platform requirement, not allocator usable size or an RSS guarantee.
pub fn hdfs_native_mutex_layout()
-> std::result::Result<std::alloc::Layout, crate::HdfsExecutionError> {
    if !cfg!(all(target_os = "macos", target_pointer_width = "64")) {
        return Err(crate::HdfsExecutionError::Authority);
    }
    std::alloc::Layout::from_size_align(64, 8).map_err(|_| crate::HdfsExecutionError::Invariant)
}

/// Pure requested-layout minimum for the compiled fixed driver/control profile.
/// Add the native kernel/callback's own source-qualified simultaneous Layouts.
/// This computes no payment, source permission or positive qualification.
pub fn hdfs_driver_control_bytes() -> std::result::Result<usize, crate::HdfsExecutionError> {
    crate::hdfs_control::ScopeOwner::layout()?
        .size()
        .checked_add(std::mem::size_of::<Client<HdfsRangeAuthority>>())
        .and_then(|bytes| bytes.checked_add(HEADER_BYTES))
        .ok_or(crate::HdfsExecutionError::Capacity)
}

/// The original HDFS runtime's sealed authority. An SDK caller may consume it
/// through Client, but cannot construct it or replace its original payments.
pub struct HdfsRangeAuthority {
    execution: crate::HdfsExecutionHandle,
    source: crate::AdapterSourceAuthority,
    frozen: FrozenSource,
    gate: crate::reader_job::ReaderGateRef,
    _work: crate::HdfsControlLoan,
}
impl RangeAuthority for HdfsRangeAuthority {
    fn check_current(&self, correlation: &Correlation, deadline_ns: u64) -> Result<()> {
        if correlation != &self.frozen.correlation || deadline_ns > self.frozen.deadline_ns() {
            return Err(Error::Authority);
        }
        self.execution
            .check_source_current()
            .map_err(|_| Error::Authority)?;
        self.source.authorize_live().map_err(|_| Error::Authority)
    }
    fn admit_request(&mut self, request: &Header, maximum_ipc_bytes: u64) -> Result<()> {
        self.check_current(&request.correlation, request.deadline_ns)?;
        self.execution
            .admit_range(request, maximum_ipc_bytes)
            .map_err(|_| Error::Limit)
    }
    fn record_ipc(&mut self, sent: u64, received: u64) -> Result<()> {
        self.execution
            .record_range_ipc(sent, received)
            .map_err(|_| Error::Limit)
    }
    fn reader_done(&mut self) -> Result<()> {
        self.execution
            .await_host_completion()
            .map_err(|_| Error::Authority)?;
        self.gate.reader_done().map_err(|_| Error::Authority)
    }
}

/// A verified complete range after the Reader's per-range observation. It is
/// still provisional until actual Host final completion and Worker final gates.
/// Private fields prevent the SDK bridge from sealing a merely partial buffer.
pub struct ValidatedRange {
    header: Header,
}
impl ValidatedRange {
    /// Immutable full correlation of this actually verified range token.
    pub fn correlation(&self) -> &Correlation {
        &self.header.correlation
    }
    pub fn offset(&self) -> u64 {
        self.header.offset
    }
    pub fn bytes(&self) -> usize {
        self.header.length as usize
    }
    pub fn request(&self) -> u64 {
        self.header.request
    }
    pub fn attempt(&self) -> u64 {
        self.header.attempt
    }
    pub fn deadline_ns(&self) -> u64 {
        self.header.deadline_ns
    }
}
impl std::fmt::Debug for ValidatedRange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ValidatedRange")
            .field("offset", &self.offset())
            .field("bytes", &self.bytes())
            .field("request", &self.request())
            .field("attempt", &self.attempt())
            .finish_non_exhaustive()
    }
}

/// ReaderDone plus local range-lane close, retaining the original authority.
/// This is deliberately NOT a final receipt or a publication-capable source
/// fence. Only native Host reap/current-authority validation may supply that.
pub struct AwaitHostCompletion<A: RangeAuthority> {
    correlation: Correlation,
    _authority: A,
}
impl<A: RangeAuthority> AwaitHostCompletion<A> {
    pub fn correlation(&self) -> &Correlation {
        &self.correlation
    }
}

/// Actual same-source final fence, obtained only after ReaderDone, local lane
/// close and consumption of the independently authenticated Host receipt. It
/// retains only its genuine original execution. It creates no source authority,
/// credentials, task, account or constructor.
pub struct HdfsCompletionFence {
    execution: crate::HdfsExecutionHandle,
}
impl HdfsCompletionFence {
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(crate) fn from_actual_component_gate(
        execution: crate::HdfsExecutionHandle,
    ) -> std::result::Result<Self, crate::HdfsExecutionError> {
        execution.check_completed_current()?;
        Ok(Self { execution })
    }

    pub fn correlation(&self) -> &Correlation {
        self.execution
            .imported_correlation()
            .expect("genuine completed original partition")
    }
    pub(crate) fn original_execution(&self) -> &crate::HdfsExecutionHandle {
        &self.execution
    }
}
impl AwaitHostCompletion<HdfsRangeAuthority> {
    /// Call on the original registered blocking caller BEFORE inserting the
    /// captured subject into the native Session store. The Runtime repeats its
    /// current-source/deadline fence before public result publication.
    pub fn complete(self) -> Result<HdfsCompletionFence> {
        self._authority
            .source
            .authorize_live()
            .map_err(|_| Error::Authority)?;
        self._authority
            .gate
            .require_completion(&self._authority.execution)
            .map_err(|_| Error::Authority)?;
        let execution = self._authority.execution.clone();
        if execution
            .imported_correlation()
            .map_err(|_| Error::Authority)?
            != &self.correlation
        {
            return Err(Error::Authority);
        }
        drop(self);
        Ok(HdfsCompletionFence { execution })
    }
}

/// One owned channel, no cloned FD, queue, producer, reconnect or reader pool.
/// Call only on an already-paid, actually registered blocking producer. This
/// synchronous adapter must never be polled directly on an async executor.
pub struct Client<A: RangeAuthority> {
    // Actual socket closes before the original authority/controller payment.
    stream: Option<UnixStream>,
    source: FrozenSource,
    sequence: Sequence,
    sent: u64,
    received: u64,
    authority: A,
}
/// One consumed physical right, with a fully preflighted typed native grant.
/// Only the authenticated Job channel can construct it. It is never installed
/// into retained AdapterSourceAuthority or a Session, and cannot clone its FD.
///
/// This transport owner is not a payment: actual native admission must already
/// fund pending descriptors/IPC under the original cross-role account BEFORE
/// delivery. The current application has no such gate and refuses all supplies.
pub struct PendingDescriptorLease {
    descriptor: Option<OwnedFd>,
    grant: Grant,
}
impl PendingDescriptorLease {
    /// The private Job channel has authenticated context and consumed the one-use
    /// ticket before calling this, including on out-of-order or rejected supply.
    pub(crate) fn decode_claimed(
        descriptor: OwnedFd,
        request: &SupplyReaderRangeRequest,
    ) -> Result<Self> {
        // Bound the decoded known native supply and leave 16 bytes for the
        // outer number/oneof. The exact grant itself is always 492 bytes. This
        // re-encoded size does not count discarded protobuf unknown fields;
        // the received outer gRPC envelope retains its separate 64KiB limit.
        if prisena_format_plugin_contract::grpc::encoded_message_bytes(request)
            > reader_grant::MAX_PENDING_DESCRIPTOR_BYTES - 16
        {
            return Err(Error::Descriptor);
        }
        let ticket = request.descriptor_ticket.as_deref().unwrap_or_default();
        if !valid_descriptor_ticket(ticket) {
            return Err(Error::Descriptor);
        }
        let grant = Grant::decode(&request.grant_frame, monotonic_ns()?).map_err(Error::Grant)?;
        if grant.ticket.as_bytes().as_slice() != ticket.as_bytes() {
            return Err(Error::Descriptor);
        }
        // Inspect the actual received right. A regular file, AF_INET socket,
        // datagram or unconnected Unix stream cannot masquerade as this source.
        validate_connected_unix_stream(&descriptor)?;
        Ok(Self {
            descriptor: Some(descriptor),
            grant,
        })
    }

    pub(crate) fn verify_actual_job(
        &self,
        job: &str,
        worker_epoch: &str,
        retained_source: &str,
    ) -> Result<()> {
        self.grant
            .verify_actual_job(job, worker_epoch, retained_source)
            .map_err(Error::Grant)
    }

    pub(crate) fn verify_source(&self, source: &FrozenSource) -> Result<()> {
        if &self.grant.source == source {
            Ok(())
        } else {
            Err(Error::Authority)
        }
    }

    /// Move into one ephemeral per-Job lease only after the concrete native
    /// gate has frozen the complete expected source independently. Exact source
    /// equality includes original length, witness, all startup correlation and
    /// unreset remaining limits/deadlines. Never obtain `expected` by copying
    /// this received grant; it comes from the original live Job/source owners.
    ///
    /// A must own actual already-paid pending/right/controller storage and the
    /// original local AND aggregate obligations. There is no default adapter.
    pub fn bind<A: RangeAuthority>(
        mut self,
        expected: FrozenSource,
        authority: A,
    ) -> Result<DescriptorLease<A>> {
        let lease = DescriptorLease {
            descriptor: self.descriptor.take(),
            source: self.grant.source,
            authority: Some(authority),
        };
        // Construct the ordered owner first, so all failures close the physical
        // FD before A can retire its real payment. No replacement/reset exists.
        if lease.source != expected {
            return Err(Error::Authority);
        }
        lease.source.validate(monotonic_ns()?)?;
        lease
            .authority
            .as_ref()
            .ok_or(Error::Authority)?
            .check_current(&lease.source.correlation, lease.source.deadline_ns())?;
        Ok(lease)
    }
}
impl std::fmt::Debug for PendingDescriptorLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PendingReaderRangeDescriptor([REDACTED])")
    }
}

/// One physical range FD bound to the exact original Job/source and controller.
/// No public constructor, Clone, raw-FD accessor or reusable source-grant form.
/// The only constructor consumes the authenticated pending ticket owner.
pub struct DescriptorLease<A: RangeAuthority> {
    descriptor: Option<OwnedFd>,
    source: FrozenSource,
    authority: Option<A>,
}
impl<A: RangeAuthority> Drop for DescriptorLease<A> {
    fn drop(&mut self) {
        // Actual close precedes the original authority/payment retirement even
        // on expired/revoked/mismatched attachment and after partial setup.
        self.descriptor.take();
        self.authority.take();
    }
}

impl<A: RangeAuthority> Client<A> {
    /// Immutable exact source/limits accepted by this typed descriptor lease.
    /// Reading these facts creates no attachment, payment or current authority.
    pub fn frozen_source(&self) -> &FrozenSource {
        &self.source
    }
    /// Only the distinct move-only per-Job descriptor lease can attach. A raw
    /// FD or retained LocalSourceAuthority cannot construct a range Client.
    pub fn attach(mut pending: DescriptorLease<A>) -> Result<Self> {
        let source = pending.source;
        let now_ns = monotonic_ns()?;
        source.validate(now_ns)?;
        pending
            .authority
            .as_ref()
            .ok_or(Error::Authority)?
            .check_current(&source.correlation, source.deadline_ns())?;
        validate_connected_unix_stream(pending.descriptor.as_ref().ok_or(Error::Descriptor)?)?;
        let stream = UnixStream::from(pending.descriptor.take().ok_or(Error::Descriptor)?);
        stream
            .set_nonblocking(true)
            .map_err(|_| Error::Descriptor)?;
        #[cfg(target_os = "macos")]
        {
            let yes: libc::c_int = 1;
            // SAFETY: live socket and exact c_int option extent.
            if unsafe {
                libc::setsockopt(
                    stream.as_raw_fd(),
                    libc::SOL_SOCKET,
                    libc::SO_NOSIGPIPE,
                    (&yes as *const libc::c_int).cast(),
                    std::mem::size_of_val(&yes) as libc::socklen_t,
                )
            } != 0
            {
                return Err(Error::Descriptor);
            }
        }
        let sequence = Sequence::new(source, now_ns)?;
        let authority = pending.authority.take().ok_or(Error::Authority)?;
        Ok(Self {
            stream: Some(stream),
            source,
            sequence,
            sent: 0,
            received: 0,
            authority,
        })
    }
    pub fn len(&self) -> u64 {
        self.source.length
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Allocation-free original range checks before quarantine construction.
    /// A later IO attempt repeats authority/deadline checks and performs its own
    /// monotonic request admission; this method creates no reservation or retry.
    pub fn preflight(&self, offset: u64, length: usize) -> Result<()> {
        self.checkpoint(self.source.deadline_ns())?;
        if length == 0
            || length > reader_range::MAX_DATA_BYTES
            || offset
                .checked_add(length as u64)
                .ok_or(Error::Contract(reader_range::Error::Range))?
                > self.source.length
        {
            return Err(Error::Contract(reader_range::Error::Range));
        }
        Ok(())
    }

    /// Write only into a caller-owned, fully prepaid quarantine of the exact
    /// requested length. On ANY error it remains unpublishable and this lane
    /// closes; no partial output or fresh-attempt retry can turn into success.
    /// The actual SDK bridge must keep the quarantine private until this returns.
    pub fn read_into(
        &mut self,
        offset: u64,
        output: &mut [u8],
        control: &mut [u8; HEADER_BYTES],
    ) -> Result<ValidatedRange> {
        let result = self.read_inner(offset, output, control);
        if result.is_err() {
            self.close();
        }
        result
    }
    fn read_inner(
        &mut self,
        offset: u64,
        output: &mut [u8],
        control: &mut [u8; HEADER_BYTES],
    ) -> Result<ValidatedRange> {
        self.checkpoint(self.source.deadline_ns())?;
        let request = self
            .sequence
            .next_read(offset, output.len(), monotonic_ns()?)?;
        let maximum_ipc_bytes = (2 * HEADER_BYTES) as u64 + u64::from(request.length);
        self.admit(&request, maximum_ipc_bytes)?;
        request.encode(control)?;
        self.write_all(control, request.deadline_ns)?;
        self.read_header(control, &request)?;
        let response = Header::decode(control)?;
        response.verify_reply(&request, monotonic_ns()?)?;
        if response.kind != Kind::Data || response.body_bytes as usize != output.len() {
            return Err(Error::Contract(reader_range::Error::Range));
        }
        self.read_exact(output, request.deadline_ns)?;
        self.checkpoint(request.deadline_ns)?;
        self.sequence.complete(&request)?;
        Ok(ValidatedRange { header: request })
    }

    /// Recheck after a paid owner conversion/Bytes seal. Keep the ORIGINAL
    /// request deadline; output conversion and scheduling may not renew it.
    /// Only the exact last completed range can pass this late-result fence.
    pub fn recheck_completed(&mut self, validated: &ValidatedRange) -> Result<()> {
        let result = self
            .sequence
            .verify_completed(&validated.header)
            .map_err(Error::from)
            .and_then(|()| self.checkpoint(validated.header.deadline_ns));
        if result.is_err() {
            self.close();
        }
        result
    }

    /// Stop range admission, obtain only the Reader's provisional final report,
    /// then close this FD. Native Host completion remains independently required.
    pub fn finish(mut self, control: &mut [u8; HEADER_BYTES]) -> Result<AwaitHostCompletion<A>> {
        let result = self.finish_inner(control);
        self.close();
        result?;
        self.authority.reader_done()?;
        Ok(AwaitHostCompletion {
            correlation: self.source.correlation,
            _authority: self.authority,
        })
    }
    fn finish_inner(&mut self, control: &mut [u8; HEADER_BYTES]) -> Result<()> {
        self.checkpoint(self.source.deadline_ns())?;
        let request = self.sequence.next_finish(monotonic_ns()?)?;
        self.admit(&request, (2 * HEADER_BYTES) as u64)?;
        request.encode(control)?;
        self.write_all(control, request.deadline_ns)?;
        self.read_header(control, &request)?;
        Header::decode(control)?.verify_reply(&request, monotonic_ns()?)?;
        self.checkpoint(request.deadline_ns)?;
        self.sequence.complete(&request)?;
        Ok(())
    }
    /// Idempotent local stop only. This does not assert remote drain/reap, free
    /// credentials, release a Host payment or mint any final receipt.
    pub fn close(&mut self) {
        self.stream.take();
    }

    fn admit(&mut self, request: &Header, maximum_ipc_bytes: u64) -> Result<()> {
        let spent = self.sent.checked_add(self.received).ok_or(Error::Limit)?;
        if spent.checked_add(maximum_ipc_bytes).ok_or(Error::Limit)?
            > self.source.remaining_ipc_stream_bytes
        {
            return Err(Error::Limit);
        }
        self.authority.admit_request(request, maximum_ipc_bytes)?;
        self.checkpoint(request.deadline_ns)
    }
    fn checkpoint(&self, deadline_ns: u64) -> Result<()> {
        if self.stream.is_none() {
            return Err(Error::Closed);
        }
        if monotonic_ns()? >= deadline_ns.min(self.source.deadline_ns()) {
            return Err(Error::Deadline);
        }
        self.authority
            .check_current(&self.source.correlation, deadline_ns)
    }
    fn record(&mut self, sent: usize, received: usize) -> Result<()> {
        self.sent = self.sent.checked_add(sent as u64).ok_or(Error::Limit)?;
        self.received = self
            .received
            .checked_add(received as u64)
            .ok_or(Error::Limit)?;
        // Record actual consumed bytes before reporting an over-limit state.
        self.authority.record_ipc(sent as u64, received as u64)?;
        if self.sent.checked_add(self.received).ok_or(Error::Limit)?
            > self.source.remaining_ipc_stream_bytes
        {
            return Err(Error::Limit);
        }
        Ok(())
    }
    fn write_all(&mut self, mut bytes: &[u8], deadline_ns: u64) -> Result<()> {
        while !bytes.is_empty() {
            self.checkpoint(deadline_ns)?;
            let result = self.stream.as_mut().ok_or(Error::Closed)?.write(bytes);
            match result {
                Ok(0) => return Err(Error::Eof),
                Ok(count) => {
                    self.record(count, 0)?;
                    bytes = &bytes[count..];
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    self.wait(libc::POLLOUT, deadline_ns)?
                }
                Err(_) => return Err(Error::Io),
            }
        }
        self.checkpoint(deadline_ns)
    }
    fn read_header(&mut self, control: &mut [u8; HEADER_BYTES], request: &Header) -> Result<()> {
        self.read_exact(&mut control[..4], request.deadline_ns)?;
        let declared =
            u32::from_be_bytes([control[0], control[1], control[2], control[3]]) as usize;
        // A fixed control reply/failure or the exact requested data extent.
        // Reject a short/oversized declaration before waiting for its body.
        let control_length = HEADER_BYTES - 4;
        let data_length = control_length
            .checked_add(request.length as usize)
            .ok_or(Error::Limit)?;
        let valid =
            declared == control_length || (request.kind == Kind::Read && declared == data_length);
        if !valid {
            return Err(Error::Contract(reader_range::Error::Frame));
        }
        self.read_exact(&mut control[4..], request.deadline_ns)
    }
    fn read_exact(&mut self, mut bytes: &mut [u8], deadline_ns: u64) -> Result<()> {
        while !bytes.is_empty() {
            self.checkpoint(deadline_ns)?;
            let result = self.stream.as_mut().ok_or(Error::Closed)?.read(bytes);
            match result {
                Ok(0) => return Err(Error::Eof),
                Ok(count) => {
                    self.record(0, count)?;
                    bytes = &mut bytes[count..];
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    self.wait(libc::POLLIN, deadline_ns)?
                }
                Err(_) => return Err(Error::Io),
            }
        }
        self.checkpoint(deadline_ns)
    }
    fn wait(&self, events: i16, deadline_ns: u64) -> Result<()> {
        loop {
            self.checkpoint(deadline_ns)?;
            let remaining = deadline_ns
                .checked_sub(monotonic_ns()?)
                .ok_or(Error::Deadline)?;
            // Round up only within the original absolute deadline. Wake at
            // least every 25ms for original revocation/cancel/readiness checks.
            let millis = remaining.div_ceil(1_000_000).min(25) as libc::c_int;
            let mut poll = libc::pollfd {
                fd: self.stream.as_ref().ok_or(Error::Closed)?.as_raw_fd(),
                events,
                revents: 0,
            };
            // SAFETY: one live pollfd; finite timeout, no borrowed pointer retained.
            let status = unsafe { libc::poll(&mut poll, 1, millis) };
            if status < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(Error::Io);
            }
            self.checkpoint(deadline_ns)?;
            if status == 0 {
                continue;
            }
            if poll.revents & events != 0 {
                return Ok(());
            }
            if poll.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                return Err(Error::Eof);
            }
            return Err(Error::Io);
        }
    }
}

fn validate_connected_unix_stream(fd: &OwnedFd) -> Result<()> {
    let raw = fd.as_raw_fd();
    let mut socket_type: libc::c_int = 0;
    let mut length = std::mem::size_of_val(&socket_type) as libc::socklen_t;
    // SAFETY: exact writable option extent, no pointer retained.
    if unsafe {
        libc::getsockopt(
            raw,
            libc::SOL_SOCKET,
            libc::SO_TYPE,
            (&mut socket_type as *mut libc::c_int).cast(),
            &mut length,
        )
    } != 0
        || length as usize != std::mem::size_of_val(&socket_type)
        || socket_type != libc::SOCK_STREAM
    {
        return Err(Error::Descriptor);
    }
    for peer in [false, true] {
        let mut address = std::mem::MaybeUninit::<libc::sockaddr_storage>::zeroed();
        let mut length = std::mem::size_of::<libc::sockaddr_storage>() as libc::socklen_t;
        // SAFETY: full native sockaddr storage; inspected only after success.
        let status = unsafe {
            if peer {
                libc::getpeername(raw, address.as_mut_ptr().cast(), &mut length)
            } else {
                libc::getsockname(raw, address.as_mut_ptr().cast(), &mut length)
            }
        };
        if status != 0
            || length as usize > std::mem::size_of::<libc::sockaddr_storage>()
            || (length as usize)
                < std::mem::offset_of!(libc::sockaddr, sa_family)
                    + std::mem::size_of::<libc::sa_family_t>()
        {
            return Err(Error::Descriptor);
        }
        // SAFETY: storage was zero-initialized and the successful syscall
        // returned enough bytes through the actual platform family field. Read
        // only that field through sockaddr, never address or padding bytes.
        let family = unsafe { (*address.as_ptr().cast::<libc::sockaddr>()).sa_family };
        if family as libc::c_int != libc::AF_UNIX {
            return Err(Error::Descriptor);
        }
    }
    // SAFETY: fcntl uses integer flags and retains no pointer.
    let flags = unsafe { libc::fcntl(raw, libc::F_GETFD) };
    if flags < 0 || unsafe { libc::fcntl(raw, libc::F_SETFD, flags | libc::FD_CLOEXEC) } != 0 {
        return Err(Error::Descriptor);
    }
    Ok(())
}

pub fn monotonic_ns() -> Result<u64> {
    let mut value = std::mem::MaybeUninit::<libc::timespec>::uninit();
    // SAFETY: exact writable timespec and supported process-shared clock.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, value.as_mut_ptr()) } != 0 {
        return Err(Error::Clock);
    }
    // SAFETY: successful clock_gettime initialized both fields.
    let value = unsafe { value.assume_init() };
    let seconds = u64::try_from(value.tv_sec).map_err(|_| Error::Clock)?;
    let nanos = u64::try_from(value.tv_nsec).map_err(|_| Error::Clock)?;
    if nanos >= 1_000_000_000 {
        return Err(Error::Clock);
    }
    seconds
        .checked_mul(1_000_000_000)
        .and_then(|value| value.checked_add(nanos))
        .ok_or(Error::Clock)
}
