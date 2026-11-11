//! One original Job's private Reader producer (HD-12).
//!
//! The post-confinement inherited Host lane is the only partition constructor.
//! The main Reader process thread drives one owned current-thread runtime and
//! the bounded synchronous observation passes. No detached task, warm pool,
//! public qualification token or replacement budget exists. HD-13 still owns
//! the real Host escrow, caller, watchdog and actual process reap.

mod dial;
mod funding;
mod source_requirements;
pub use source_requirements::{
    NativeReaderChildSourceRequirements, native_reader_child_source_requirements,
    visit_native_reader_child_source_rows,
};
const NN_ATTEMPTS_PER_OBSERVATION: usize = 3;
const DN_ATTEMPTS_PER_SEGMENT: usize = 3;
#[cfg(feature = "hdfs-reader-test-barriers")]
mod test_barrier;
#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
mod test_probe;
use funding::{DnFunding, Live, Partition, Payment};
use krb5::checked::CheckedTime;
use prisena_format_plugin_contract::{
    hdfs_reader::{Bootstrap, MAX_ENDPOINTS},
    hdfs_reader_source::{
        Grant, READER_REPORT_BYTES, ReaderCounters, ReaderOutcome, ReaderReport, Source,
    },
    hdfs_reader_supply::Expected,
    reader_dial::{self, Phase as DialPhase},
    reader_range::{self, HEADER_BYTES, Header, Kind, Sequence},
};
use prisena_hdfs_auth::reader_supply::{
    Identity, ImportedServices, OriginalSupply, SecretFrame, SupplySlot,
};
use prisena_hdfs_contract::{
    DataNodeMappingInput, EndpointInput, HdfsAbsolutePath, HdfsMountedRootV1, HdfsReaderConfig,
    ServiceBindingInput,
};
use prisena_hdfs_dn as dn;
use prisena_hdfs_file_observation::{self as observation, Storage};
use prisena_hdfs_nn as nn;
use sha2::{Digest, Sha256};
use std::{
    mem::size_of,
    os::{fd::AsRawFd, unix::net::UnixStream},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Failure {
    Canceled,
    Expired,
    Unavailable,
    SourceChanged,
    Limit,
    Permission,
    Authentication,
    Protocol,
    Internal,
}
type Result<T> = std::result::Result<T, Failure>;
impl Failure {
    fn wire(self) -> reader_range::Failure {
        match self {
            Self::Canceled => reader_range::Failure::Canceled,
            Self::Expired => reader_range::Failure::Expired,
            Self::Unavailable => reader_range::Failure::Unavailable,
            Self::SourceChanged => reader_range::Failure::SourceChanged,
            Self::Limit => reader_range::Failure::Limit,
            Self::Permission => reader_range::Failure::Permission,
            Self::Authentication => reader_range::Failure::Authentication,
            Self::Protocol => reader_range::Failure::Protocol,
            Self::Internal => reader_range::Failure::Internal,
        }
    }
}
fn monotonic_ns() -> Result<u64> {
    let mut value = std::mem::MaybeUninit::<libc::timespec>::uninit();
    // SAFETY: clock_gettime writes the complete initialized timespec on success.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, value.as_mut_ptr()) } != 0 {
        return Err(Failure::Expired);
    }
    let value = unsafe { value.assume_init() };
    u64::try_from(value.tv_sec)
        .ok()
        .and_then(|v| v.checked_mul(1_000_000_000))
        .and_then(|v| {
            u64::try_from(value.tv_nsec)
                .ok()
                .filter(|n| *n < 1_000_000_000)
                .and_then(|n| v.checked_add(n))
        })
        .ok_or(Failure::Expired)
}
fn wall() -> Result<CheckedTime> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Failure::Expired)?;
    CheckedTime::new(
        i64::try_from(elapsed.as_secs()).map_err(|_| Failure::Expired)?,
        elapsed.subsec_micros(),
    )
    .map_err(|_| Failure::Expired)
}
fn deadline(ns: u64) -> Result<Instant> {
    Instant::now()
        .checked_add(Duration::from_nanos(
            ns.checked_sub(monotonic_ns()?)
                .filter(|v| *v != 0)
                .ok_or(Failure::Expired)?,
        ))
        .ok_or(Failure::Expired)
}

fn host_open(host_fd: i32) -> Result<()> {
    if host_fd < 0 {
        return Ok(());
    }
    let mut byte = 0u8;
    // SAFETY: the caller retains the validated inherited UnixStream owner.
    // Peeking observes Host cancellation/data/EOF without consuming a frame.
    let n = unsafe {
        libc::recv(
            host_fd,
            (&mut byte as *mut u8).cast(),
            1,
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        )
    };
    if n >= 0 {
        return Err(Failure::Canceled);
    }
    match std::io::Error::last_os_error().kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted => Ok(()),
        _ => Err(Failure::Canceled),
    }
}

/// Post-Start private receiving always watches the independent Host lane.
/// A partial source or secret frame cannot keep the producer asleep until its
/// longer operation deadline after Host cancel/EOF. Both FDs remain owned by
/// this synchronous process root; there is no detached receive task.
fn read_private(
    stream: &mut UnixStream,
    host: &UnixStream,
    mut bytes: &mut [u8],
    until: u64,
    checkpoint: impl Fn() -> Result<()>,
) -> Result<()> {
    stream
        .set_nonblocking(true)
        .map_err(|_| Failure::Unavailable)?;
    while !bytes.is_empty() {
        host_open(host.as_raw_fd())?;
        checkpoint()?;
        let remaining = until
            .checked_sub(monotonic_ns()?)
            .filter(|n| *n != 0)
            .ok_or(Failure::Expired)?;
        match std::io::Read::read(stream, bytes) {
            Ok(0) => return Err(Failure::Unavailable),
            Ok(n) => bytes = &mut bytes[n..],
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                let mut fds = [
                    libc::pollfd {
                        fd: stream.as_raw_fd(),
                        events: libc::POLLIN,
                        revents: 0,
                    },
                    libc::pollfd {
                        fd: host.as_raw_fd(),
                        events: libc::POLLIN,
                        revents: 0,
                    },
                ];
                // SAFETY: fds is initialized and both borrowed owners outlive
                // this bounded poll. No descriptor is closed by this call.
                let result = unsafe {
                    libc::poll(
                        fds.as_mut_ptr(),
                        fds.len() as libc::nfds_t,
                        remaining.div_ceil(1_000_000).min(20) as i32,
                    )
                };
                if result < 0
                    && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted
                {
                    return Err(Failure::Unavailable);
                }
            }
            Err(_) => return Err(Failure::Unavailable),
        }
    }
    host_open(host.as_raw_fd())?;
    checkpoint()?;
    if monotonic_ns()? >= until {
        return Err(Failure::Expired);
    }
    Ok(())
}

struct Control<'a> {
    partition: &'a Partition,
    host_fd: i32,
    last_wall: AtomicU64,
    #[cfg(feature = "hdfs-reader-test-barriers")]
    barrier: test_barrier::ReaderBarrierSlot,
}
impl Control<'_> {
    fn check(&self) -> Result<CheckedTime> {
        self.partition.checkpoint()?;
        if let Err(error) = host_open(self.host_fd) {
            self.partition.cancel();
            return Err(error);
        }
        let now = wall()?;
        let tick = u64::try_from(now.seconds())
            .ok()
            .and_then(|n| n.checked_mul(1_000_000))
            .and_then(|n| n.checked_add(u64::from(now.microseconds())))
            .ok_or(Failure::Expired)?;
        self.last_wall
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                (tick >= old).then_some(tick)
            })
            .map_err(|_| Failure::Expired)?;
        Ok(now)
    }
    async fn changed(&self) {
        while self.check().is_ok() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}
impl nn::Control for Control<'_> {
    fn checkpoint(&self) -> nn::Result<CheckedTime> {
        self.check().map_err(|failure| match failure {
            Failure::Canceled => nn::Failure::Canceled,
            Failure::Expired => nn::Failure::Expired,
            _ => nn::Failure::Funding,
        })
    }
    async fn changed(&self) {
        self.changed().await;
    }
}
impl dn::Control for Control<'_> {
    fn checkpoint(&self) -> dn::Result<CheckedTime> {
        self.check().map_err(|failure| match failure {
            Failure::Canceled => dn::Failure::Canceled,
            Failure::Expired => dn::Failure::Expired,
            _ => dn::Failure::Funding,
        })
    }
    async fn changed(&self) {
        self.changed().await;
    }
}
impl observation::Control for Control<'_> {
    fn checkpoint(&self) -> observation::Result<()> {
        self.check()
            .map(|_| ())
            .map_err(|_| observation::Failure::Canceled)
    }
}

type Closed<'a> = observation::ClosedObservation<'a, Partition>;
type Buffer = prisena_hdfs_mapped_storage::MappedStorage<u8, Payment>;
fn buffer(partition: &Partition, length: usize, ipc: bool) -> Result<Buffer> {
    let claim = observation::AllocationClaim {
        kind: observation::ResourceKind::Scratch,
        elements: length,
        element_bytes: 1,
        element_alignment: 1,
        layout_bytes: length,
        max_charged_bytes: length.checked_add(65535).ok_or(Failure::Limit)?,
        sensitive: true,
    };
    prisena_hdfs_mapped_storage::allocate(claim, 0, |bytes| {
        if ipc {
            partition.ipc(bytes)
        } else {
            partition.bytes(bytes)
        }
        .map_err(|_| prisena_hdfs_mapped_storage::Failure::Funding)
    })
    .map_err(|_| Failure::Limit)
}

struct Native<'a> {
    bootstrap: &'a Bootstrap,
    config: &'a HdfsReaderConfig,
    root: &'a HdfsMountedRootV1,
    path: &'a HdfsAbsolutePath,
    services: &'a ImportedServices<'a, Partition>,
    partition: &'a Partition,
    control: &'a Control<'a>,
    dialer: &'a dial::Dialer<'a>,
}
struct OriginalPrincipals {
    client: krb5::Principal,
    services: [Option<krb5::Principal>; MAX_ENDPOINTS],
}
/// Canonical/components/realm come from the independently supplied source, and
/// the admitted name type comes from that same Host source frame, never from a
/// credential member being imported. The native caller pays before construction.
fn original_principals(config: &HdfsReaderConfig, source: &Source<'_>) -> OriginalPrincipals {
    let principal = |p: &prisena_hdfs_contract::Principal, name_type: u8| {
        krb5::Principal::new(i32::from(name_type), p.components(), p.realm())
    };
    OriginalPrincipals {
        client: principal(config.client_principal(), 1),
        services: std::array::from_fn(|index| {
            if index == 0 {
                Some(principal(
                    config.namenode().principal(),
                    source.namenode_name_type,
                ))
            } else {
                config.datanode_mappings().get(index - 1).map(|mapping| {
                    principal(
                        mapping.service().principal(),
                        source.mappings()[index - 1].service_name_type,
                    )
                })
            }
        }),
    }
}
trait Backend {
    fn observe(
        &self,
        final_control: bool,
        deadline_ns: u64,
    ) -> impl std::future::Future<Output = Result<Closed<'_>>>;
    fn segment(
        &self,
        mapping: usize,
        segment: dn::Segment<'_>,
        funding: &DnFunding,
        until: Instant,
    ) -> impl std::future::Future<Output = dn::Result<dn::SegmentData<Payment>>>;
}
impl Backend for Native<'_> {
    async fn observe(&self, final_control: bool, deadline_ns: u64) -> Result<Closed<'_>> {
        let until = deadline(deadline_ns.min(self.partition_deadline()))?
            .min(Instant::now() + Duration::from_secs(15));
        for attempt in 0..NN_ATTEMPTS_PER_OBSERVATION {
            self.control.check()?;
            if Instant::now() >= until {
                return Err(Failure::Expired);
            }
            let funding = self.partition.nn(final_control, attempt == 0)?;
            let credential = self
                .services
                .credential(0, monotonic_ns()?, self.control.check()?)
                .map_err(|_| Failure::Authentication)?;
            let endpoint = self.bootstrap.endpoints().next().ok_or(Failure::Protocol)?;
            let limits = nn::Limits {
                deadline: until,
                connection: funding.allowance,
                traversal_entries: nn::TraversalEntryCeilings {
                    max_inspected_entries: 0,
                    max_directory_entries: 0,
                },
            };
            let mut nonce = [0; 16];
            let mut hash = Sha256::new();
            hash.update(b"prisena-hdfs-reader-nn-scope-v1\0");
            hash.update(self.bootstrap.correlation().launch_nonce);
            hash.update(self.bootstrap.correlation().source);
            nonce.copy_from_slice(&hash.finalize()[..16]);
            if nonce == [0; 16] {
                return Err(Failure::Protocol);
            }
            let scope = nn::DiscoveryScope {
                id: nn::ScopeId {
                    root_generation: self.bootstrap.correlation().connection_revision,
                    authorization_nonce: nonce,
                },
                mounted_root: self.root,
            };
            let phase = if final_control {
                DialPhase::FinalNameNode
            } else {
                DialPhase::NameNode
            };
            let connecting = nn::NnClient::connect_via(
                nn::NameNodeBinding {
                    config: self.config,
                    numeric: endpoint.address,
                },
                Some(scope),
                credential,
                self.control,
                &funding,
                limits,
                |peer, connect_until| async move {
                    self.dialer
                        .connect(phase, endpoint.ordinal, peer, connect_until)
                        .map_err(nn_dial_error)
                },
            )
            .await;
            let raw = match connecting {
                Ok(mut client) => {
                    let result = client.get_located_file_info(self.path, true).await;
                    let closed = client.close(); // actual stream/context release precedes retry/decode
                    if !closed.stream_owner_released {
                        return Err(Failure::Internal);
                    }
                    result
                }
                Err(error) => Err(error),
            };
            // The connect future, protocol client, GSS context and actual TCP
            // owner have all returned. A failed physical close cannot retire.
            self.dialer.retire(until)?;
            match raw {
                Ok(raw) => {
                    self.control.check()?;
                    if !raw.need_block_token() {
                        return Err(Failure::Protocol);
                    }
                    let request = observation::ObservationRequest::new(
                        self.root,
                        self.path,
                        raw.call_id(),
                        raw.client_id(),
                    )
                    .map_err(|_| Failure::Protocol)?;
                    let length = observation::LogicalLength::check(
                        u32::try_from(raw.logical().len()).map_err(|_| Failure::Limit)?,
                    )
                    .map_err(|_| Failure::Limit)?;
                    // This is the bounded synchronous pass on the one dedicated
                    // Reader process thread; the root producer is owned to return.
                    return match observation::observe(
                        &request,
                        length,
                        raw.logical(),
                        self.config,
                        self.partition,
                        self.control,
                    )
                    .map_err(map_observation)?
                    {
                        observation::LocatedObservation::Absent => Err(Failure::SourceChanged),
                        observation::LocatedObservation::Closed(closed) => Ok(closed),
                    };
                }
                Err(error)
                    if attempt + 1 < NN_ATTEMPTS_PER_OBSERVATION
                        && matches!(
                            error,
                            nn::Failure::Connect | nn::Failure::Io | nn::Failure::Eof
                        ) => {}
                Err(error) => return Err(map_nn(error)),
            }
        }
        Err(Failure::Unavailable)
    }
    async fn segment(
        &self,
        mapping: usize,
        segment: dn::Segment<'_>,
        funding: &DnFunding,
        until: Instant,
    ) -> dn::Result<dn::SegmentData<Payment>> {
        let endpoint = self
            .bootstrap
            .endpoints()
            .nth(mapping + 1)
            .ok_or(dn::Failure::InvalidBinding)?;
        let credential = self
            .services
            .credential(
                mapping + 1,
                monotonic_ns().map_err(|_| dn::Failure::Expired)?,
                self.control.check().map_err(|_| dn::Failure::Canceled)?,
            )
            .map_err(|_| dn::Failure::WrongCredential)?;
        let result = dn::read_segment_via(
            dn::DataNodeBinding {
                config: self.config,
                mapping_ordinal: mapping,
                numeric: endpoint.address,
            },
            segment,
            credential,
            self.control,
            funding,
            dn::Limits {
                deadline: until,
                allowance: funding.allowance,
            },
            |peer, connect_until| async move {
                self.dialer
                    .connect(DialPhase::DataNode, endpoint.ordinal, peer, connect_until)
                    .map_err(dn_dial_error)
            },
        )
        .await;
        self.dialer.retire(until).map_err(dn_dial_error)?;
        result
    }
}

fn nn_dial_error(error: Failure) -> nn::Failure {
    match error {
        Failure::Unavailable => nn::Failure::Connect,
        Failure::Expired => nn::Failure::Deadline,
        Failure::Canceled => nn::Failure::Canceled,
        Failure::Limit => nn::Failure::Funding,
        _ => nn::Failure::InvalidBinding,
    }
}

fn dn_dial_error(error: Failure) -> dn::Failure {
    match error {
        Failure::Unavailable => dn::Failure::Connect,
        Failure::Expired => dn::Failure::Deadline,
        Failure::Canceled => dn::Failure::Canceled,
        Failure::Limit => dn::Failure::Funding,
        _ => dn::Failure::InvalidBinding,
    }
}
impl Native<'_> {
    fn partition_deadline(&self) -> u64 {
        self.bootstrap
            .operation_deadline_ns()
            .min(self.bootstrap.generation_deadline_ns())
    }
}
fn map_nn(error: nn::Failure) -> Failure {
    match error {
        nn::Failure::Canceled | nn::Failure::Revoked => Failure::Canceled,
        nn::Failure::Expired | nn::Failure::Deadline | nn::Failure::Clock => Failure::Expired,
        nn::Failure::NotFound => Failure::SourceChanged,
        nn::Failure::AccessDenied => Failure::Permission,
        nn::Failure::WrongCredential | nn::Failure::Protection => Failure::Authentication,
        nn::Failure::Limit(_) | nn::Failure::Funding => Failure::Limit,
        nn::Failure::Connect | nn::Failure::Io | nn::Failure::Eof => Failure::Unavailable,
        _ => Failure::Protocol,
    }
}
fn map_dn(error: dn::Failure) -> Failure {
    match error {
        dn::Failure::Canceled | dn::Failure::Revoked => Failure::Canceled,
        dn::Failure::Expired | dn::Failure::Deadline | dn::Failure::Clock => Failure::Expired,
        dn::Failure::WrongCredential | dn::Failure::Protection | dn::Failure::AccessToken => {
            Failure::Authentication
        }
        dn::Failure::Funding
        | dn::Failure::PacketHeaderLimit
        | dn::Failure::PacketBodyLimit
        | dn::Failure::StreamLimit
        | dn::Failure::DataLimit
        | dn::Failure::PrivateRecordLimit => Failure::Limit,
        dn::Failure::Connect | dn::Failure::Io | dn::Failure::Eof => Failure::Unavailable,
        _ => Failure::Protocol,
    }
}
fn map_observation(error: observation::Failure) -> Failure {
    match error {
        observation::Failure::Canceled => Failure::Canceled,
        observation::Failure::Funding
        | observation::Failure::Limit
        | observation::Failure::Storage => Failure::Limit,
        _ => Failure::Protocol,
    }
}
fn same_source(source: &Source<'_>, fresh: &Closed<'_>) -> bool {
    let content = fresh.content();
    source.file_id == content.file_id()
        && source.length == content.length()
        && source.modified == content.modification_time()
        && source.block_count() == content.block_count()
        && source.blocks().enumerate().all(|(index, block)| {
            content.block(index).is_some_and(|actual| {
                actual.pool_id == block.pool
                    && actual.block_id == block.id
                    && actual.generation_stamp == block.generation
                    && actual.offset == block.offset
                    && actual.length == block.length
            })
        })
}

async fn read_range<B: Backend>(
    backend: &B,
    initial: &Closed<'_>,
    source: &Source<'_>,
    partition: &Partition,
    control: &Control<'_>,
    request: Header,
) -> Result<Buffer> {
    let mut output = buffer(partition, request.length as usize, true)?;
    let end = request
        .offset
        .checked_add(u64::from(request.length))
        .ok_or(Failure::Protocol)?;
    let range_deadline = deadline(request.deadline_ns)?;
    let mut copied = 0usize;
    for ordinal in 0..initial.content().block_count() {
        control.check()?;
        let block = initial.content().block(ordinal).ok_or(Failure::Protocol)?;
        let block_end = block
            .offset
            .checked_add(block.length)
            .ok_or(Failure::Protocol)?;
        let start = request.offset.max(block.offset);
        let segment_end = end.min(block_end);
        if start >= segment_end {
            continue;
        }
        let access = initial
            .private_access()
            .block(ordinal)
            .ok_or(Failure::Protocol)?;
        if access.replica_count() == 0 {
            return Err(Failure::Unavailable);
        }
        let token = access.token();
        let length = segment_end - start;
        let decoded = length
            .checked_add(2 * (dn::MAX_CHECKSUM_STRIDE as u64 - 1))
            .ok_or(Failure::Limit)?
            .min(block.length);
        let segment = dn::Segment {
            block: dn::Block {
                pool: block.pool_id,
                id: block.block_id,
                generation: block.generation_stamp,
                length: block.length,
            },
            token: dn::BlockToken {
                identifier: token.identifier(),
                password: token.password(),
                kind: token.kind(),
                service: token.service(),
            },
            offset: start - block.offset,
            length,
        };
        let until = range_deadline.min(Instant::now() + Duration::from_secs(15));
        let mut completed = false;
        for attempt in 0..DN_ATTEMPTS_PER_SEGMENT {
            control.check()?;
            if Instant::now() >= until {
                return Err(Failure::Expired);
            }
            let replica = access
                .replica(attempt % access.replica_count())
                .ok_or(Failure::Protocol)?;
            let funding = partition.dn(attempt == 0, decoded)?;
            // A failed attempt returns and releases its actual socket/context
            // before this loop can construct a distinct replacement attempt.
            match backend
                .segment(
                    replica.configured_mapping_ordinal(),
                    segment,
                    &funding,
                    until,
                )
                .await
            {
                Ok(bytes) => {
                    control.check()?;
                    if bytes.as_bytes().len() as u64 != length {
                        return Err(Failure::Protocol);
                    }
                    let next = copied
                        .checked_add(bytes.as_bytes().len())
                        .ok_or(Failure::Limit)?;
                    output
                        .values_mut()
                        .get_mut(copied..next)
                        .ok_or(Failure::Protocol)?
                        .copy_from_slice(bytes.as_bytes());
                    copied = next;
                    completed = true;
                    break;
                }
                Err(error)
                    if attempt + 1 < DN_ATTEMPTS_PER_SEGMENT
                        && matches!(
                            error,
                            dn::Failure::Connect | dn::Failure::Io | dn::Failure::Eof
                        ) => {}
                Err(error) => return Err(map_dn(error)),
            }
        }
        if !completed {
            return Err(Failure::Unavailable);
        }
    }
    if copied != request.length as usize {
        return Err(Failure::Protocol);
    }
    control.check()?;
    #[cfg(feature = "hdfs-reader-test-barriers")]
    control.test_barrier(
        prisena_format_plugin_contract::reader_test_barrier::Phase::AfterData,
        request.request,
    )?;
    let fresh = backend.observe(false, request.deadline_ns).await?;
    if !same_source(source, &fresh) || !initial.content().same_content(fresh.content()) {
        return Err(Failure::SourceChanged);
    }
    control.check()?;
    if Instant::now() >= range_deadline {
        return Err(Failure::Expired);
    }
    Ok(output)
}

#[derive(Clone, Copy)]
struct Terminal {
    request: Header,
    failure: Option<Failure>,
    canceled: bool,
}
async fn serve<B: Backend, S: AsyncRead + AsyncWrite + Unpin>(
    backend: &B,
    source: &Source<'_>,
    grant: Grant,
    bootstrap: &Bootstrap,
    partition: &Partition,
    control: &Control<'_>,
    lane: &mut S,
) -> Result<Terminal> {
    let initial = backend.observe(false, grant.local_deadline_ns).await?;
    if !same_source(source, &initial) {
        return Err(Failure::SourceChanged);
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    control.test_barrier(
        prisena_format_plugin_contract::reader_test_barrier::Phase::AfterInitial,
        0,
    )?;
    let mut sequence = Sequence::new(
        grant.frozen_source(source.length, bootstrap),
        monotonic_ns()?,
    )
    .map_err(|_| Failure::Protocol)?;
    loop {
        let mut encoded = [0; HEADER_BYTES];
        io_read(lane, &mut encoded, control, grant.local_deadline_ns).await?;
        let request = Header::decode(&encoded).map_err(|_| Failure::Protocol)?;
        sequence
            .admit(&request, monotonic_ns()?)
            .map_err(|_| Failure::Protocol)?;
        if request.kind == Kind::Cancel {
            partition.close_payload();
            return Ok(Terminal {
                request,
                failure: None,
                canceled: true,
            });
        }
        if request.kind == Kind::Finish {
            partition.close_payload();
            #[cfg(feature = "hdfs-reader-test-barriers")]
            control.test_barrier(
                prisena_format_plugin_contract::reader_test_barrier::Phase::BeforeFinal,
                request.request,
            )?;
            partition.begin_final()?;
            let fence = backend.observe(true, request.deadline_ns).await;
            let failure = match fence {
                Ok(fresh)
                    if same_source(source, &fresh)
                        && initial.content().same_content(fresh.content()) =>
                {
                    control.check().err()
                }
                Ok(_) => Some(Failure::SourceChanged),
                Err(error) => Some(error),
            };
            return Ok(Terminal {
                request,
                failure,
                canceled: false,
            });
        }
        let result = read_range(backend, &initial, source, partition, control, request).await;
        let output = match result {
            Ok(value) => value,
            Err(failure) => {
                partition.close_payload();
                return Ok(Terminal {
                    request,
                    failure: Some(failure),
                    canceled: false,
                });
            }
        };
        control.check()?;
        let reply = Header {
            kind: Kind::Data,
            body_bytes: request.length,
            ..request
        };
        reply.encode(&mut encoded).map_err(|_| Failure::Protocol)?;
        // Burn the entire outgoing IPC upper before dispatch. On partial IO the
        // unused admitted remainder stays burned; it never becomes a new range.
        partition.admit_ipc(
            encoded
                .len()
                .checked_add(output.values().len())
                .ok_or(Failure::Limit)?,
            true,
        )?;
        io_write(lane, &encoded, control, request.deadline_ns).await?;
        io_write(lane, output.values(), control, request.deadline_ns).await?;
        control.check()?;
        sequence.complete(&request).map_err(|_| Failure::Protocol)?;
    }
}
async fn io_read<S: AsyncRead + Unpin>(
    lane: &mut S,
    mut bytes: &mut [u8],
    control: &Control<'_>,
    until: u64,
) -> Result<()> {
    control.partition.admit_ipc(bytes.len(), false)?;
    while !bytes.is_empty() {
        control.check()?;
        let count = tokio::select! { biased;
            _ = control.changed() => return Err(Failure::Canceled),
            _ = tokio::time::sleep_until(deadline(until)?.into()) => return Err(Failure::Expired),
            result = lane.read(bytes) => result.map_err(|_| Failure::Unavailable)?,
        };
        if count == 0 {
            return Err(Failure::Unavailable);
        }
        control.partition.record_ipc_actual(count, false);
        bytes = &mut bytes[count..];
    }
    control.check().map(|_| ())
}
async fn io_write<S: AsyncWrite + Unpin>(
    lane: &mut S,
    mut bytes: &[u8],
    control: &Control<'_>,
    until: u64,
) -> Result<()> {
    while !bytes.is_empty() {
        control.check()?;
        let count = tokio::select! { biased;
            _ = control.changed() => return Err(Failure::Canceled),
            _ = tokio::time::sleep_until(deadline(until)?.into()) => return Err(Failure::Expired),
            result = lane.write(bytes) => result.map_err(|_| Failure::Unavailable)?,
        };
        if count == 0 {
            return Err(Failure::Unavailable);
        }
        control.partition.record_ipc_actual(count, true);
        bytes = &bytes[count..];
    }
    control.check().map(|_| ())
}

/// Invoked only after actual confinement and an exact Host Start command.
#[cfg(target_os = "macos")]
pub(super) fn run(
    bootstrap: &Bootstrap,
    host: &UnixStream,
    mut private: UnixStream,
    range: UnixStream,
    start_nonce: [u8; 32],
    frames: &mut prisena_format_plugin_contract::hdfs_reader_startup_shape::ReaderPreGrantFrames,
    #[cfg(feature = "hdfs-reader-test-barriers")]
    released_check_fd: &mut super::hdfs_reader_startup::ReleasedStartupCheckFd,
) -> std::result::Result<(), super::hdfs_reader_startup::HdfsReaderStartupError> {
    use super::hdfs_reader_startup::HdfsReaderStartupError as E;
    let until = bootstrap
        .operation_deadline_ns()
        .min(bootstrap.generation_deadline_ns());
    private.set_nonblocking(true).map_err(|_| E::Descriptor)?;
    range.set_nonblocking(true).map_err(|_| E::Descriptor)?;
    // Original Host startup-control payment covers this fixed, non-secret
    // frame. These are measurements, never a request to create extra funding.
    let profile = &mut frames.profile;
    funding::selected_layout_profile()
        .map_err(|_| E::Protocol)?
        .encode(profile, bootstrap, start_nonce)
        .map_err(|_| E::Protocol)?;
    write_control(host, profile, until, || Ok(()), |_| {}).map_err(|_| E::Transport)?;
    let fixed = &mut frames.grant;
    read_private(&mut private, host, fixed, until, || Ok(())).map_err(|_| E::Transport)?;
    let grant = Grant::decode(
        fixed,
        bootstrap,
        monotonic_ns().map_err(|_| E::Deadline)?,
        wall().map_err(|_| E::Deadline)?.seconds(),
    )
    .map_err(|_| E::Protocol)?;
    if grant.supply_nonce != start_nonce {
        return Err(E::Protocol);
    }
    let partition = Partition::from_private_grant(grant, bootstrap).map_err(|_| E::Protocol)?;
    let result = run_imported(
        bootstrap,
        host,
        private,
        range,
        grant,
        &partition,
        #[cfg(feature = "hdfs-reader-test-barriers")]
        frames.test_barrier.take(),
        #[cfg(feature = "hdfs-reader-test-barriers")]
        Some(released_check_fd),
    );
    partition.close_payload();
    // No wrapper counts establish Host retirement: the caller returns to real
    // process exit; the independent Host must observe/reap it under HD-13.
    result.map_err(|error| match error {
        Failure::Expired => E::Deadline,
        Failure::Unavailable => E::Transport,
        _ => E::Protocol,
    })
}

#[cfg(target_os = "macos")]
#[cfg_attr(
    feature = "hdfs-reader-test-barriers",
    expect(
        clippy::too_many_arguments,
        reason = "The independent Bootstrap, Host lane, two owned Unix streams, original Grant/Partition, retained Arm and affine prepaid check-FD ticket keep their distinct custody explicit; runtime_control_bytes visits the existing working owners"
    )
)]
fn run_imported(
    bootstrap: &Bootstrap,
    host: &UnixStream,
    mut private: UnixStream,
    range: UnixStream,
    grant: Grant,
    partition: &Partition,
    #[cfg(feature = "hdfs-reader-test-barriers")] pending_barrier: Option<
        prisena_format_plugin_contract::hdfs_reader_startup_shape::ReaderPendingBarrier,
    >,
    #[cfg(feature = "hdfs-reader-test-barriers")] mut released_check_fd: Option<
        &mut super::hdfs_reader_startup::ReleasedStartupCheckFd,
    >,
) -> Result<()> {
    #[cfg(feature = "hdfs-reader-test-barriers")]
    let barrier_armed = pending_barrier.is_some();
    #[cfg(feature = "hdfs-reader-test-barriers")]
    let probe_arm = pending_barrier.as_ref().map(|pending| pending.arm);
    let _runtime_payment = partition.reserve(Live {
        bytes: source_requirements::runtime_control_bytes(barrier_armed_for_source(
            #[cfg(feature = "hdfs-reader-test-barriers")]
            barrier_armed,
        ))?,
        ipc: source_requirements::runtime_control_ipc_bytes(barrier_armed_for_source(
            #[cfg(feature = "hdfs-reader-test-barriers")]
            barrier_armed,
        ))?,
        tasks: 1,
        queues: 1,
        ..Live::default()
    })?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Failure::Internal)?;
    let control = Control {
        partition,
        host_fd: host.as_raw_fd(),
        last_wall: AtomicU64::new(0),
        #[cfg(feature = "hdfs-reader-test-barriers")]
        barrier: test_barrier::ReaderBarrierSlot::new(test_barrier::activate(
            pending_barrier,
            bootstrap,
            grant,
            partition,
        )?),
    };
    #[cfg(feature = "hdfs-reader-test-barriers")]
    let mut test_observation = if let Some(arm) = probe_arm {
        // A fixed observation transfer is prepaid cumulatively in PAYLOAD
        // phase, before probes. It cannot consume final/report headroom.
        partition.admit_ipc(
            prisena_format_plugin_contract::reader_test_observation::FRAME_BYTES,
            true,
        )?;
        Some(
            prisena_format_plugin_contract::reader_test_observation::Observation::armed(
                grant,
                arm,
                bootstrap,
                monotonic_ns()?,
            )
            .map_err(|_| Failure::Protocol)?,
        )
    } else {
        None
    };
    let mut lane = {
        let _entered = runtime.enter();
        tokio::net::UnixStream::from_std(range).map_err(|_| Failure::Unavailable)?
    };
    let terminal = (|| -> Result<Terminal> {
        let mut source_bytes = buffer(partition, grant.source_bytes as usize, true)?;
        read_private(
            &mut private,
            host,
            source_bytes.values_mut(),
            grant.local_deadline_ns,
            || control.check().map(|_| ()),
        )?;
        let source =
            Source::decode(source_bytes.values(), bootstrap).map_err(|_| Failure::Protocol)?;
        // This source-derived conservative quote covers all simultaneously live
        // bounded config/Principal/inline arrays before any owned parsing. The
        // selected Vec/String growth has at most 2x spare requested capacity; each
        // identity is represented in contract and provider form. Allocator/runtime
        // hidden backing remains the explicit D-H2 residual, not Storage's contract.
        let metadata_bytes = [
            source.realm,
            source.client,
            source.namenode_service,
            source.root,
            source.path,
        ]
        .into_iter()
        .map(str::len)
        .try_fold(0usize, |sum, n| sum.checked_add(n))
        .and_then(|sum| {
            source.mappings().iter().try_fold(sum, |n, mapping| {
                n.checked_add(mapping.advertised_host.len())?
                    .checked_add(mapping.service.len())
            })
        })
        .ok_or(Failure::Limit)?;
        let config_quote = metadata_bytes
            .checked_mul(8)
            .and_then(|v| {
                v.checked_add(
                    (MAX_ENDPOINTS + 1)
                        * (size_of::<krb5::Principal>()
                            + 16 * size_of::<String>()
                            + size_of::<DataNodeMappingInput<'_>>()
                            + 256),
                )
            })
            .and_then(|v| v.checked_add(size_of::<HdfsReaderConfig>()))
            .ok_or(Failure::Limit)?;
        let _config_payment = partition.crypto(config_quote)?;
        let addresses: [String; MAX_ENDPOINTS] = std::array::from_fn(|index| {
            bootstrap
                .endpoints()
                .nth(index)
                .map(|endpoint| endpoint.address.ip().to_string())
                .unwrap_or_default()
        });
        let nn = bootstrap.endpoints().next().ok_or(Failure::Protocol)?;
        let empty = DataNodeMappingInput {
            advertised: EndpointInput { host: "", port: 0 },
            connect: EndpointInput { host: "", port: 0 },
            principal: "",
        };
        let mut mappings = [empty; 64];
        for (index, mapping) in source.mappings().iter().enumerate() {
            let endpoint = bootstrap
                .endpoints()
                .nth(index + 1)
                .ok_or(Failure::Protocol)?;
            mappings[index] = DataNodeMappingInput {
                advertised: EndpointInput {
                    host: mapping.advertised_host,
                    port: mapping.advertised_port,
                },
                connect: EndpointInput {
                    host: &addresses[index + 1],
                    port: endpoint.address.port(),
                },
                principal: mapping.service,
            };
        }
        let config = HdfsReaderConfig::new(
            source.realm,
            source.client,
            ServiceBindingInput {
                endpoint: EndpointInput {
                    host: &addresses[0],
                    port: nn.address.port(),
                },
                principal: source.namenode_service,
            },
            &mappings[..source.mappings().len()],
        )
        .map_err(|_| Failure::Protocol)?;
        let root = HdfsMountedRootV1::new(source.root).map_err(|_| Failure::Protocol)?;
        let path = HdfsAbsolutePath::new(source.path).map_err(|_| Failure::Protocol)?;
        if !root.absolute_path().contains(&path) {
            return Err(Failure::Protocol);
        }
        let OriginalPrincipals { client, services } = original_principals(&config, &source);
        let empty_identity = Identity {
            canonical: source.client,
            principal: &client,
        };
        let mut identities = [empty_identity; MAX_ENDPOINTS];
        for (index, slot) in identities
            .iter_mut()
            .take(source.mappings().len() + 1)
            .enumerate()
        {
            *slot = Identity {
                canonical: if index == 0 {
                    source.namenode_service
                } else {
                    source.mappings()[index - 1].service
                },
                principal: services[index].as_ref().ok_or(Failure::Protocol)?,
            };
        }
        let expected = Expected {
            bootstrap,
            supply_nonce: grant.supply_nonce,
            local_deadline_ns: grant.local_deadline_ns,
            minimum_issuer_endtime: grant.minimum_issuer_endtime,
        };
        let mut frame = SecretFrame::allocate(partition, expected, grant.capsule_bytes as usize)
            .map_err(|_| Failure::Limit)?;
        read_private(
            &mut private,
            host,
            frame.receive_storage(),
            grant.local_deadline_ns,
            || control.check().map(|_| ()),
        )?;
        control.check()?;
        let mut slot = SupplySlot::new(OriginalSupply {
            expected,
            client: Identity {
                canonical: source.client,
                principal: &client,
            },
            services: &identities[..source.mappings().len() + 1],
        })
        .map_err(|_| Failure::Authentication)?;
        let imported = slot
            .import(&frame, partition, monotonic_ns()?, control.check()?)
            .map_err(|_| Failure::Authentication)?;
        drop(frame); // no credential-frame alias survives import
        let dialer = dial::Dialer::new(
            &private,
            &control,
            reader_dial::binding(bootstrap.digest(), grant.supply_nonce),
        )?;
        #[cfg(feature = "hdfs-reader-test-barriers")]
        if let (Some(arm), Some(observation)) = (probe_arm, &mut test_observation) {
            let slot = released_check_fd.as_deref_mut().ok_or(Failure::Internal)?;
            test_probe::run(
                slot,
                &source,
                bootstrap,
                grant,
                &control,
                &dialer,
                arm.phase,
                observation,
            )?;
            use prisena_format_plugin_contract::reader_test_barrier::Phase;
            if arm.phase == Phase::C2Isolation {
                control.test_barrier(Phase::C2Isolation, 0)?;
            }
        }
        let native = Native {
            bootstrap,
            config: &config,
            root: &root,
            path: &path,
            services: &imported,
            partition,
            control: &control,
            dialer: &dialer,
        };
        let _future_payment = partition.reserve(Live {
            bytes: source_requirements::serve_future_layout().size(),
            kerberos: source_requirements::serve_future_layout().size(),
            ipc: HEADER_BYTES,
            ..Live::default()
        })?;
        let future = serve(
            &native, &source, grant, bootstrap, partition, &control, &mut lane,
        );
        runtime.block_on(future)
    })(); // all source mappings, config, observations, sockets and credentials retired
    drop(private);
    partition.close_payload();
    let mut failure = terminal
        .as_ref()
        .err()
        .copied()
        .or_else(|| terminal.as_ref().ok().and_then(|terminal| terminal.failure));
    let canceled = terminal
        .as_ref()
        .ok()
        .is_some_and(|terminal| terminal.canceled);
    if !partition.native_retired() || prisena_hdfs_mapped_storage::release_failed() {
        failure.get_or_insert(Failure::Internal);
    }
    if let Ok(terminal) = terminal {
        let mut bytes = [0; HEADER_BYTES];
        let kind = if failure.is_some() {
            Kind::Failed
        } else if canceled {
            Kind::Closed
        } else {
            Kind::ReaderDone
        };
        Header {
            kind,
            failure: failure.map(Failure::wire),
            body_bytes: 0,
            ..terminal.request
        }
        .encode(&mut bytes)
        .map_err(|_| Failure::Protocol)?;
        let delivered = partition.admit_ipc(bytes.len(), false).and_then(|()| {
            let _io_work = partition.reserve(Live {
                bytes: source_requirements::final_write_future_layout().size(),
                ..Live::default()
            })?;
            runtime.block_on(io_write(
                &mut lane,
                &bytes,
                &control,
                terminal.request.deadline_ns,
            ))
        });
        if let Err(error) = delivered {
            failure.get_or_insert(error);
        }
    }
    drop(lane); // no range socket/IO owner survives the Host report
    let mut report_bytes = [0; READER_REPORT_BYTES];
    #[cfg(feature = "hdfs-reader-test-barriers")]
    if let Some(observation) = &mut test_observation {
        test_probe::fill_snapshot(observation, partition);
        let arm = probe_arm.ok_or(Failure::Internal)?;
        let length = prisena_format_plugin_contract::reader_test_observation::FRAME_BYTES;
        observation
            .encode(
                &mut report_bytes[..length],
                grant,
                arm,
                bootstrap,
                monotonic_ns()?,
            )
            .map_err(|_| Failure::Internal)?;
        // SAME backing and FD204. No new buffer, lane, FD or late funding.
        write_host_report(
            host,
            &report_bytes[..length],
            &control,
            grant.local_deadline_ns,
        )?;
    }
    partition.admit_ipc(READER_REPORT_BYTES, false)?;
    let (_, spent) = partition.snapshot();
    let report = ReaderReport {
        outcome: if failure.is_some() {
            ReaderOutcome::Failed
        } else if canceled {
            ReaderOutcome::Closed
        } else {
            ReaderOutcome::Done
        },
        failure: failure.map(Failure::wire),
        counters: ReaderCounters {
            legacy_nn_connections_assigned: spent.legacy_nn_connections_assigned,
            legacy_nn_calls_assigned: spent.legacy_nn_calls_assigned,
            legacy_nn_stream_assigned: spent.legacy_nn_stream_assigned,
            legacy_nn_logical_assigned: spent.legacy_nn_logical_assigned,
            legacy_nn_logical_admitted: spent.legacy_nn_logical_admitted,
            nn_calls_admitted: spent.nn_calls,
            nn_logical_delivered: spent.logical_delivered,
            nn_stream_sent: spent.nn_sent,
            nn_stream_received: spent.nn_received,
            matching_nn_calls_assigned: spent.matching_nn_calls_assigned,
            matching_nn_attempts_assigned: spent.matching_nn_attempts_assigned,
            matching_nn_stream_assigned: spent.matching_nn_stream_assigned,
            matching_dn_segments_assigned: spent.matching_dn_segments_assigned,
            matching_dn_attempts_assigned: spent.matching_dn_attempts_assigned,
            matching_dn_decoded_assigned: spent.matching_dn_decoded_assigned,
            matching_dn_stream_assigned: spent.matching_dn_stream_assigned,
            dn_attempts_admitted: spent.dn_attempts,
            dn_decoded_admitted: spent.decoded_admitted,
            dn_validated: spent.packet_validated,
            dn_quarantine: spent.dn_quarantine_bytes,
            dn_stream_sent: spent.dn_sent,
            dn_stream_received: spent.dn_received,
            ipc_admitted: spent.ipc_admitted,
            ipc_sent_before_report: spent.ipc_sent,
            ipc_received: spent.ipc_received,
        },
    };
    #[cfg(feature = "hdfs-reader-test-barriers")]
    if let Some(observation) = test_observation {
        observation
            .validate_report(
                report,
                grant,
                probe_arm.ok_or(Failure::Internal)?,
                bootstrap,
                monotonic_ns()?,
            )
            .map_err(|_| Failure::Internal)?;
    }
    report
        .encode(&mut report_bytes, grant)
        .map_err(|_| Failure::Internal)?;
    write_host_report(host, &report_bytes, &control, grant.local_deadline_ns)?;

    drop(runtime);
    if let Some(error) = failure {
        Err(error)
    } else if canceled {
        Err(Failure::Canceled)
    } else {
        Ok(())
    }
}

fn write_host_report(
    host: &UnixStream,
    bytes: &[u8],
    control: &Control<'_>,
    until: u64,
) -> Result<()> {
    write_control(
        host,
        bytes,
        until,
        || control.check().map(|_| ()),
        |n| control.partition.record_ipc_actual(n, true),
    )
}

fn write_control(
    host: &UnixStream,
    mut bytes: &[u8],
    until: u64,
    checkpoint: impl Fn() -> Result<()>,
    record: impl Fn(usize),
) -> Result<()> {
    host.set_nonblocking(true)
        .map_err(|_| Failure::Unavailable)?;
    let mut output = host;
    while !bytes.is_empty() {
        host_open(host.as_raw_fd())?;
        checkpoint()?;
        let remaining = until
            .checked_sub(monotonic_ns()?)
            .filter(|n| *n != 0)
            .ok_or(Failure::Expired)?;
        match std::io::Write::write(&mut output, bytes) {
            Ok(0) => return Err(Failure::Unavailable),
            Ok(n) => {
                record(n);
                bytes = &bytes[n..];
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                let mut fd = libc::pollfd {
                    fd: host.as_raw_fd(),
                    events: libc::POLLIN | libc::POLLOUT,
                    revents: 0,
                };
                // SAFETY: this initialized descriptor borrows the retained Host stream.
                let result =
                    unsafe { libc::poll(&mut fd, 1, remaining.div_ceil(1_000_000).min(20) as i32) };
                if result < 0
                    && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted
                {
                    return Err(Failure::Unavailable);
                }
            }
            Err(_) => return Err(Failure::Unavailable),
        }
    }
    host_open(host.as_raw_fd())?;
    checkpoint()
}

#[cfg(test)]
mod tests;

fn barrier_armed_for_source(#[cfg(feature = "hdfs-reader-test-barriers")] armed: bool) -> bool {
    #[cfg(feature = "hdfs-reader-test-barriers")]
    {
        armed
    }
    #[cfg(not(feature = "hdfs-reader-test-barriers"))]
    {
        false
    }
}
