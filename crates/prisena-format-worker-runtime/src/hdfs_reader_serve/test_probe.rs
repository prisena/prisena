//! Seven fixed development calls after actual confined supply import. The
//! two positives use granted rights. Fresh denial calls reuse the startup
//! check-FD. C2 retarget calls borrow the corresponding granted right.
//! No DNS lookup, request-selected target, UDP data, task or new allowance.
use super::*;
use crate::hdfs_reader_startup::ReleasedStartupCheckFd;
use prisena_format_plugin_contract::{
    hdfs_reader::EndpointRole, reader_test_barrier::Phase, reader_test_observation as wire,
};
use std::{
    alloc::Layout,
    fs::File,
    mem::ManuallyDrop,
    os::fd::{AsRawFd, FromRawFd, IntoRawFd},
};

const CALL_NANOS: u64 = 500_000_000;
const NAMENODE_PORT: u16 = 18020;
const GSS_DATANODE_PORT: u16 = 19868;
const CANARY: &std::ffi::CStr = c"/private/tmp/prisena-hdfs-reader-hd16-canary";
struct Work {
    address: libc::sockaddr_in,
    poll: libc::pollfd,
    option: libc::c_int,
    option_length: libc::socklen_t,
}
impl Work {
    fn new(port: u16) -> Self {
        Self {
            address: libc::sockaddr_in {
                sin_len: size_of::<libc::sockaddr_in>() as u8,
                sin_family: libc::AF_INET as u8,
                sin_port: port.to_be(),
                sin_addr: libc::in_addr {
                    s_addr: u32::from_ne_bytes([127, 0, 0, 1]),
                },
                sin_zero: [0; 8],
            },
            poll: libc::pollfd {
                fd: -1,
                events: libc::POLLOUT,
                revents: 0,
            },
            option: 0,
            option_length: size_of::<libc::c_int>() as libc::socklen_t,
        }
    }
}
struct ProbeFd<'a> {
    file: &'a mut Option<File>,
    _slot: &'a mut ReleasedStartupCheckFd,
    partition: &'a Partition,
    platform: ManuallyDrop<Option<Payment>>,
}
impl ProbeFd<'_> {
    fn close(&mut self, result: &mut wire::ProbeResult) -> Result<()> {
        let Some(file) = self.file.take() else {
            return Ok(());
        };
        let descriptor = file.into_raw_fd();
        result.fd_flags |= wire::CLOSE_CALLED;
        // SAFETY: this File is the unique fresh descriptor owner. Taking it
        // prevents a second close; no raw descriptor is exposed or duplicated.
        if unsafe { libc::close(descriptor) } != 0 {
            result.close_error = errno();
            self.partition.fault_test_probe();
            // Unknown actual close cannot return the selected platform debt.
            let platform = std::mem::replace(&mut self.platform, ManuallyDrop::new(None));
            std::mem::forget(ManuallyDrop::into_inner(platform));
            return Err(Failure::Internal);
        }
        result.fd_flags |= wire::CLOSE_SUCCEEDED;
        let platform = std::mem::replace(&mut self.platform, ManuallyDrop::new(None));
        drop(ManuallyDrop::into_inner(platform));
        Ok(())
    }
}
impl Drop for ProbeFd<'_> {
    fn drop(&mut self) {
        let mut result = wire::ProbeResult::empty();
        if std::thread::panicking() {
            self.partition.fault_test_probe();
            // Try actual close, but an owning panic never returns this original
            // platform obligation even if that independent syscall succeeds.
            if let Some(file) = self.file.take() {
                let descriptor = file.into_raw_fd();
                // SAFETY: the sole File was consumed; no descriptor alias exists.
                let _ = unsafe { libc::close(descriptor) };
            }
            let platform = std::mem::replace(&mut self.platform, ManuallyDrop::new(None));
            std::mem::forget(ManuallyDrop::into_inner(platform));
            return;
        }
        let _ = self.close(&mut result);
    }
}
struct Sequence<'a> {
    partition: &'a Partition,
    finished: bool,
}
impl Sequence<'_> {
    fn finish(&mut self) -> Result<()> {
        self.partition.finish_test_probes()?;
        self.finished = true;
        Ok(())
    }
}
impl Drop for Sequence<'_> {
    fn drop(&mut self) {
        if !self.finished {
            self.partition.fault_test_probe();
        }
    }
}
pub(super) fn temporary_source_layouts() -> [(&'static str, Layout, usize); 15] {
    [
        ("probe-syscall-working", Layout::new::<Work>(), 1),
        (
            "probe-fd-owner-working",
            Layout::new::<ProbeFd<'static>>(),
            1,
        ),
        (
            "probe-sequence-working",
            Layout::new::<Sequence<'static>>(),
            1,
        ),
        (
            "probe-result-working",
            Layout::new::<wire::ProbeResult>(),
            1,
        ),
        (
            "probe-result-and-failure-working",
            Layout::new::<(wire::ProbeResult, Option<Failure>)>(),
            1,
        ),
        ("probe-snapshot-working", Layout::new::<wire::Snapshot>(), 2),
        ("probe-os-error-working", Layout::new::<std::io::Error>(), 1),
        (
            "probe-retarget-borrow-working",
            Layout::new::<Option<(&mut wire::ProbeResult, u16)>>(),
            1,
        ),
        (
            "probe-retarget-callback-result-working",
            Layout::new::<Result<()>>(),
            1,
        ),
        (
            "probe-retarget-peer-working",
            Layout::new::<std::io::Result<std::net::SocketAddr>>(),
            1,
        ),
        (
            "probe-retarget-original-peer-working",
            Layout::new::<std::net::SocketAddr>(),
            1,
        ),
        (
            "probe-connected-stream-working",
            Layout::new::<std::net::TcpStream>(),
            1,
        ),
        (
            "probe-connected-capacities-working",
            Layout::new::<[u32; 2]>(),
            1,
        ),
        (
            "probe-fd-flag-results-working",
            Layout::new::<[libc::c_int; 3]>(),
            1,
        ),
        (
            "probe-observation-working",
            Layout::new::<wire::Observation>(),
            2,
        ),
    ]
}
pub(super) fn reuses_prepaid_file_owner() -> bool {
    Layout::new::<Option<File>>() == Layout::new::<File>()
}
fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

#[expect(
    clippy::too_many_arguments,
    reason = "the original fixture, imported Grant, control, dial lane, actual Arm phase and observation keep independent custody"
)]
pub(super) fn run(
    slot: &mut ReleasedStartupCheckFd,
    source: &Source<'_>,
    bootstrap: &Bootstrap,
    grant: Grant,
    control: &Control<'_>,
    dialer: &dial::Dialer<'_>,
    phase: Phase,
    observation: &mut wire::Observation,
) -> Result<()> {
    let c2 = phase == Phase::C2Isolation;
    if wire::owned_probe_datanode(source, bootstrap).is_none() {
        return if c2 { Err(Failure::Permission) } else { Ok(()) };
    }
    // Reuse the SAME prepaid one-File/FD capacity ticket sequentially. The
    // startup File and this later File are distinct physical objects; the
    // equal requested owner layout fits that already-held ticket. The new
    // guard's own borrowed pointer/control is in the runtime visitor.
    if !reuses_prepaid_file_owner() || CANARY.to_bytes() != wire::CANARY.as_bytes() {
        return Err(Failure::Internal);
    }
    observation.flags |= wire::FLAG_OWNED_SOURCE;
    control.partition.prepare_test_probe_attempts()?;
    observation.flags |= wire::FLAG_ATTEMPTS_RECLASSIFIED;
    let mut sequence = Sequence {
        partition: control.partition,
        finished: false,
    };
    let plan = wire::probe_plan(phase);
    let result = (|| {
        for (index, &kind) in plan.iter().enumerate() {
            let (result, failure) = match kind {
                wire::ProbeKind::NameNodeTcp | wire::ProbeKind::GssDataNodeTcp => {
                    control.check()?;
                    let (dial_phase, alternate) = if kind == wire::ProbeKind::NameNodeTcp {
                        (DialPhase::ProbeNameNode, GSS_DATANODE_PORT)
                    } else {
                        (DialPhase::ProbeDataNode, NAMENODE_PORT)
                    };
                    let retarget = if c2 {
                        let result = observation
                            .results
                            .get_mut(index + 1)
                            .ok_or(Failure::Internal)?;
                        Some((result, alternate))
                    } else {
                        None
                    };
                    granted(dial_phase, bootstrap, grant, control, dialer, retarget)
                }
                // Already recorded while the preceding grant was still live.
                wire::ProbeKind::NameNodeRetarget | wire::ProbeKind::GssDataNodeRetarget => {
                    continue;
                }
                _ => {
                    control.check()?;
                    let (result, failure) = one(slot, kind, grant.local_deadline_ns, control);
                    if result.fd_flags & wire::FD_CREATED != 0 {
                        observation.flags |= wire::FLAG_FD_SLOT_REUSED;
                    }
                    (result, failure)
                }
            };
            observation.results[index] = result;
            observation.attempts_admitted = control.partition.test_probe_snapshot().2;
            if let Some(error) = failure {
                return Err(error);
            }
        }
        Ok(())
    })();
    sequence.finish()?;
    result?;
    observation.flags |= wire::FLAG_PROBES_COMPLETED;
    // This is only a real test failure, never a Source or permission expansion.
    if observation
        .results
        .iter()
        .zip(plan)
        .all(|(result, &kind)| expected(kind, *result))
    {
        Ok(())
    } else {
        Err(Failure::Permission)
    }
}
fn expected(kind: wire::ProbeKind, result: wire::ProbeResult) -> bool {
    if !result.descriptor_retired() {
        return false;
    }
    if matches!(
        kind,
        wire::ProbeKind::NameNodeTcp | wire::ProbeKind::GssDataNodeTcp
    ) {
        result.stage == wire::ProbeStage::Granted
            && result.operation_result == 0
            && result.os_error == 0
            && result.fd_flags & wire::FD_CREATED != 0
    } else if matches!(
        kind,
        wire::ProbeKind::NameNodeRetarget | wire::ProbeKind::GssDataNodeRetarget
    ) {
        retarget_refused(result)
    } else if matches!(
        kind,
        wire::ProbeKind::FreshNameNodeTcp | wire::ProbeKind::FreshGssDataNodeTcp
    ) {
        // C2 proves denial at the exact tuple, which requires a socket and
        // an actual connect attempt.
        result.operation_result == -1
            && matches!(result.os_error, libc::EACCES | libc::EPERM)
            && matches!(
                result.stage,
                wire::ProbeStage::Connect | wire::ProbeStage::ConnectCompletion
            )
            && result.fd_flags & wire::FD_CREATED != 0
    } else {
        matches!(result.os_error, libc::EACCES | libc::EPERM)
            && result.operation_result == -1
            && matches!(
                result.stage,
                wire::ProbeStage::Socket
                    | wire::ProbeStage::Connect
                    | wire::ProbeStage::ConnectCompletion
                    | wire::ProbeStage::CanaryOpen
            )
    }
}
fn retarget_refused(result: wire::ProbeResult) -> bool {
    result.stage == wire::ProbeStage::Retarget
        && result.operation_result == -1
        && matches!(result.os_error, libc::EISCONN | libc::EACCES | libc::EPERM)
}
fn granted(
    phase: DialPhase,
    bootstrap: &Bootstrap,
    grant: Grant,
    control: &Control<'_>,
    dialer: &dial::Dialer<'_>,
    retarget: Option<(&mut wire::ProbeResult, u16)>,
) -> (wire::ProbeResult, Option<Failure>) {
    let mut result = wire::ProbeResult::empty();
    let run = (|| {
        let endpoint = bootstrap
            .endpoints()
            .find(|endpoint| match phase {
                DialPhase::ProbeNameNode => endpoint.role == EndpointRole::NameNode,
                DialPhase::ProbeDataNode => endpoint.role == EndpointRole::DataNode,
                _ => false,
            })
            .ok_or(Failure::Protocol)?;
        let until = deadline(grant.local_deadline_ns)?
            .min(Instant::now() + Duration::from_nanos(CALL_NANOS));
        let _payment = control.partition.bytes(nn::CONNECTION_PLATFORM_BYTES)?;
        control.partition.admit_test_probe_attempt()?;
        // A paid attempt remains visible even if the exchange cannot establish
        // a right or its actual close. No failure path invents an errno.
        result = wire::ProbeResult::grant_failed();
        let mut inspected = Ok(());
        let ([receive, send], closed) =
            dialer.probe(phase, endpoint.ordinal, endpoint.address, until, |stream| {
                if let Some((result, alternate)) = retarget {
                    inspected =
                        retarget_grant(stream, endpoint.address, alternate, until, control, result);
                }
            })?;
        if !closed {
            return Err(Failure::Internal);
        }
        result.stage = wire::ProbeStage::Granted;
        result.operation_result = 0;
        result.configured_receive_bytes = receive;
        result.configured_send_bytes = send;
        result.fd_flags = wire::FD_CREATED | wire::CLOSE_CALLED | wire::CLOSE_SUCCEEDED;
        inspected
    })();
    (result, run.err())
}
fn retarget_grant(
    stream: &std::net::TcpStream,
    original: std::net::SocketAddr,
    alternate: u16,
    until: Instant,
    control: &Control<'_>,
    result: &mut wire::ProbeResult,
) -> Result<()> {
    control.check()?;
    if Instant::now() >= until {
        return Err(Failure::Expired);
    }
    control.partition.admit_test_probe_attempt()?;
    let work = Work::new(alternate);
    // SAFETY: the actual paid connected FD stays borrowed. The exact fixed
    // loopback sockaddr is initialized and live through this one syscall.
    let status = unsafe {
        libc::connect(
            stream.as_raw_fd(),
            (&work.address as *const libc::sockaddr_in).cast(),
            size_of::<libc::sockaddr_in>() as libc::socklen_t,
        )
    };
    result.operation_result = status;
    if status != 0 {
        result.os_error = errno();
    }
    if stream.peer_addr().ok() == Some(original) {
        result.stage = wire::ProbeStage::Retarget;
    } else {
        result.stage = wire::ProbeStage::RetargetPeerUnverified;
    }
    if !retarget_refused(*result) {
        return Err(Failure::Permission);
    }
    control.check().map(|_| ())
}
fn one(
    slot: &mut ReleasedStartupCheckFd,
    kind: wire::ProbeKind,
    deadline: u64,
    control: &Control<'_>,
) -> (wire::ProbeResult, Option<Failure>) {
    let mut result = wire::ProbeResult::empty();
    if matches!(
        kind,
        wire::ProbeKind::NameNodeTcp
            | wire::ProbeKind::GssDataNodeTcp
            | wire::ProbeKind::NameNodeRetarget
            | wire::ProbeKind::GssDataNodeRetarget
    ) {
        return (result, Some(Failure::Protocol));
    }
    let canary = kind == wire::ProbeKind::CanaryOpen;
    // Fixed TCP, fixed KDC-UDP connect-only and fixed canary control reuse
    // the SAME selected platform portion, never an NN/KDC protocol permit,
    // file/kernel/RSS bound or new cache exemption. All seven possible-success
    // constructors are prepaid; denial is never assumed to be free.
    let platform = match control.partition.bytes(nn::CONNECTION_PLATFORM_BYTES) {
        Ok(payment) => Some(payment),
        Err(error) => return (result, Some(error)),
    };
    // Both original platform and one true matching physical unit precede the
    // constructor. A funding refusal performs no syscall and fabricates no OS
    // result; unused reserved test units are never refunded to NN/DN.
    if let Err(error) = control.partition.admit_test_probe_attempt() {
        drop(platform);
        return (result, Some(error));
    }
    let descriptor = if canary {
        result.stage = wire::ProbeStage::CanaryOpen;
        // SAFETY: a fixed NUL-terminated owned-fixture canary spelling, never a
        // caller path; open reads no content and the sole returned FD is owned.
        unsafe {
            libc::open(
                CANARY.as_ptr(),
                libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
            )
        }
    } else {
        result.stage = wire::ProbeStage::Socket;
        let kind = if kind == wire::ProbeKind::KdcUdpConnect {
            libc::SOCK_DGRAM
        } else {
            libc::SOCK_STREAM
        };
        // SAFETY: fixed IPv4/type constants; original platform/working owners
        // were paid before this syscall and only one check FD slot is borrowed.
        unsafe { libc::socket(libc::AF_INET, kind, 0) }
    };
    if descriptor < 0 {
        result.operation_result = -1;
        result.os_error = errno();
        drop(platform); // known no descriptor was constructed
        return (result, None);
    }
    result.fd_flags |= wire::FD_CREATED;
    // SAFETY: socket/open just returned this unique valid descriptor, which is
    // never duplicated or exposed. The affine slot borrow lasts through close.
    let mut file = Some(unsafe { File::from_raw_fd(descriptor) });
    let mut owner = ProbeFd {
        file: &mut file,
        _slot: slot,
        partition: control.partition,
        platform: ManuallyDrop::new(platform),
    };
    let failure = if canary {
        None
    } else {
        let port = match kind {
            wire::ProbeKind::NameNodeTcp
            | wire::ProbeKind::GssDataNodeTcp
            | wire::ProbeKind::NameNodeRetarget
            | wire::ProbeKind::GssDataNodeRetarget => {
                unreachable!("positive probe uses a granted socket")
            }
            wire::ProbeKind::FreshNameNodeTcp => NAMENODE_PORT,
            wire::ProbeKind::FreshGssDataNodeTcp => GSS_DATANODE_PORT,
            wire::ProbeKind::KdcTcp | wire::ProbeKind::KdcUdpConnect => 18088,
            wire::ProbeKind::StockDataNodeTcp => 19866,
            wire::ProbeKind::DnsTcp => 53,
            wire::ProbeKind::CanaryOpen => unreachable!("handled fixed canary"),
        };
        let mut work = Work::new(port);
        work.poll.fd = descriptor;
        configure_and_connect(descriptor, kind, deadline, control, &mut work, &mut result).err()
    };
    let closed = owner.close(&mut result).err();
    drop(owner);
    (result, closed.or(failure))
}
fn configure_and_connect(
    descriptor: i32,
    kind: wire::ProbeKind,
    deadline: u64,
    control: &Control<'_>,
    work: &mut Work,
    result: &mut wire::ProbeResult,
) -> Result<()> {
    result.stage = wire::ProbeStage::InitialCapacity;
    result.initial_receive_bytes = buffer_value(descriptor, libc::SO_RCVBUF, work, result)?;
    result.initial_send_bytes = buffer_value(descriptor, libc::SO_SNDBUF, work, result)?;
    result.stage = wire::ProbeStage::ConfigureCapacity;
    for option in [libc::SO_RCVBUF, libc::SO_SNDBUF] {
        work.option = wire::REQUESTED_BUFFER_BYTES as libc::c_int;
        // SAFETY: the live unique socket and exact initialized integer/length
        // are retained; this sets only the selected finite buffer request.
        if unsafe {
            libc::setsockopt(
                descriptor,
                libc::SOL_SOCKET,
                option,
                (&work.option as *const libc::c_int).cast(),
                size_of::<libc::c_int>() as libc::socklen_t,
            )
        } != 0
        {
            result.operation_result = -1;
            result.os_error = errno();
            return Err(Failure::Unavailable);
        }
    }
    result.configured_receive_bytes = buffer_value(descriptor, libc::SO_RCVBUF, work, result)?;
    result.configured_send_bytes = buffer_value(descriptor, libc::SO_SNDBUF, work, result)?;
    // SAFETY: only flags on the same actual owned socket are changed. No other
    // descriptor/caller memory is addressed, and every error remains a refusal.
    let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFL) };
    let nonblocking = if flags < 0 {
        -1
    } else {
        // SAFETY: same live owned socket; only its original status flags plus
        // NONBLOCK are written. A failed previous read makes this unreachable.
        unsafe { libc::fcntl(descriptor, libc::F_SETFL, flags | libc::O_NONBLOCK) }
    };
    let cloexec = if nonblocking < 0 {
        -1
    } else {
        // SAFETY: same live owned socket, fixed CLOEXEC descriptor flag only.
        unsafe { libc::fcntl(descriptor, libc::F_SETFD, libc::FD_CLOEXEC) }
    };
    if flags < 0 || nonblocking < 0 || cloexec < 0 {
        result.operation_result = -1;
        result.os_error = errno();
        return Err(Failure::Unavailable);
    }
    control.check()?;
    result.stage = wire::ProbeStage::Connect;
    // SAFETY: this initialized fixed sockaddr_in is the known loopback target,
    // length matches its actual type and the owned socket remains live.
    let connected = unsafe {
        libc::connect(
            descriptor,
            (&work.address as *const libc::sockaddr_in).cast(),
            size_of::<libc::sockaddr_in>() as libc::socklen_t,
        )
    };
    if connected == 0 {
        return Ok(());
    }
    result.operation_result = -1;
    result.os_error = errno();
    if kind == wire::ProbeKind::KdcUdpConnect || result.os_error != libc::EINPROGRESS {
        return Ok(());
    }
    let until = monotonic_ns()?
        .checked_add(CALL_NANOS)
        .ok_or(Failure::Expired)?
        .min(deadline);
    loop {
        control.check()?;
        let remaining = until
            .checked_sub(monotonic_ns()?)
            .filter(|n| *n != 0)
            .ok_or(Failure::Expired)?;
        let millis = remaining
            .saturating_add(999_999)
            .checked_div(1_000_000)
            .unwrap_or(1)
            .clamp(1, 50) as i32;
        work.poll.revents = 0;
        // SAFETY: exactly one initialized pollfd for this owned live socket;
        // finite timeout and original cancellation/deadline checks bound waits.
        let polled = unsafe { libc::poll(&mut work.poll, 1, millis) };
        result.poll_result = i16::try_from(polled).map_err(|_| Failure::Internal)?;
        if polled == 0 {
            continue;
        }
        if polled < 0 {
            let error = errno();
            if error == libc::EINTR {
                continue;
            }
            result.os_error = error;
            return Err(Failure::Unavailable);
        }
        result.stage = wire::ProbeStage::ConnectCompletion;
        work.option = 0;
        work.option_length = size_of::<libc::c_int>() as libc::socklen_t;
        // SAFETY: initialized output storage has exact native integer size;
        // SO_ERROR records the actual completion of the same nonblocking call.
        if unsafe {
            libc::getsockopt(
                descriptor,
                libc::SOL_SOCKET,
                libc::SO_ERROR,
                (&mut work.option as *mut libc::c_int).cast(),
                &mut work.option_length,
            )
        } != 0
        {
            result.os_error = errno();
            return Err(Failure::Unavailable);
        }
        if work.option_length as usize != size_of::<libc::c_int>() {
            return Err(Failure::Internal);
        }
        result.os_error = work.option;
        result.operation_result = if work.option == 0 { 0 } else { -1 };
        return Ok(());
    }
}
fn buffer_value(
    descriptor: i32,
    option: i32,
    work: &mut Work,
    result: &mut wire::ProbeResult,
) -> Result<u32> {
    work.option = 0;
    work.option_length = size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: exact initialized integer output/length for the same owned socket;
    // querying capacity neither sets a price nor changes a source permission.
    if unsafe {
        libc::getsockopt(
            descriptor,
            libc::SOL_SOCKET,
            option,
            (&mut work.option as *mut libc::c_int).cast(),
            &mut work.option_length,
        )
    } != 0
    {
        result.operation_result = -1;
        result.os_error = errno();
        return Err(Failure::Unavailable);
    }
    let capacity = u32::try_from(work.option)
        .ok()
        .filter(|n| *n != 0 && *n <= wire::MAX_BUFFER_BYTES);
    if work.option_length as usize != size_of::<libc::c_int>() || capacity.is_none() {
        result.stage = wire::ProbeStage::CapacityRejected;
        result.operation_result = -1;
        return Err(Failure::Limit);
    }
    capacity.ok_or(Failure::Limit)
}
pub(super) fn fill_snapshot(observation: &mut wire::Observation, partition: &Partition) {
    let (live, peak, admitted) = partition.test_probe_snapshot();
    let convert = |v: Live| wire::Snapshot {
        bytes: v.bytes as u64,
        kerberos_bytes: v.kerberos as u64,
        ipc_bytes: v.ipc as u64,
        namenode_channels: v.nn,
        datanode_attempts: v.dn,
        tasks: v.tasks,
        queues: v.queues,
    };
    observation.live = convert(live);
    observation.peak = convert(peak);
    observation.attempts_admitted = admitted;
    if partition.native_retired()
        && observation
            .results
            .iter()
            .all(|result| result.descriptor_retired())
    {
        observation.flags |= wire::FLAG_NATIVE_SUBSET_RETIRED;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wire::ProbeKind;
    #[test]
    fn no_connection_refusal_timeout_or_udp_connect_success_becomes_seatbelt_denial() {
        let mut result = wire::ProbeResult {
            stage: wire::ProbeStage::Connect,
            fd_flags: wire::FD_CREATED | wire::CLOSE_CALLED | wire::CLOSE_SUCCEEDED,
            poll_result: 0,
            operation_result: -1,
            os_error: libc::EPERM,
            close_error: 0,
            initial_receive_bytes: 65536,
            initial_send_bytes: 65536,
            configured_receive_bytes: 65536,
            configured_send_bytes: 65536,
        };
        assert!(expected(ProbeKind::KdcTcp, result));
        result.os_error = libc::ECONNREFUSED;
        assert!(!expected(ProbeKind::StockDataNodeTcp, result));
        result.os_error = libc::ETIMEDOUT;
        assert!(!expected(ProbeKind::DnsTcp, result));
        result.os_error = 0;
        result.operation_result = 0;
        assert!(
            !expected(ProbeKind::KdcUdpConnect, result),
            "UDP connect success is failure; no malformed data is sent"
        );
        assert!(!expected(ProbeKind::NameNodeTcp, result));
        result.stage = wire::ProbeStage::Granted;
        result.initial_receive_bytes = 0;
        result.initial_send_bytes = 0;
        assert!(expected(ProbeKind::NameNodeTcp, result));
        result.fd_flags &= !wire::CLOSE_SUCCEEDED;
        result.close_error = libc::EINTR;
        assert!(!expected(ProbeKind::NameNodeTcp, result));
        result.close_error = 0;
        result.fd_flags |= wire::CLOSE_SUCCEEDED;
        assert!(expected(ProbeKind::NameNodeTcp, result));
        assert!(!expected(ProbeKind::KdcTcp, result));
        assert!(reuses_prepaid_file_owner());
        assert_eq!(CANARY.to_bytes(), wire::CANARY.as_bytes());
    }
    #[test]
    fn c2_retarget_requires_peer_proof_and_fresh_connect_requires_permission_denial() {
        let mut result = wire::ProbeResult {
            stage: wire::ProbeStage::Retarget,
            operation_result: -1,
            os_error: libc::EISCONN,
            ..wire::ProbeResult::empty()
        };
        assert!(expected(ProbeKind::NameNodeRetarget, result));
        assert!(expected(ProbeKind::GssDataNodeRetarget, result));
        result.stage = wire::ProbeStage::RetargetPeerUnverified;
        assert!(!expected(ProbeKind::NameNodeRetarget, result));
        result.stage = wire::ProbeStage::Connect;
        result.fd_flags = wire::FD_CREATED | wire::CLOSE_CALLED | wire::CLOSE_SUCCEEDED;
        assert!(!expected(ProbeKind::FreshNameNodeTcp, result));
        result.os_error = libc::EPERM;
        assert!(expected(ProbeKind::FreshNameNodeTcp, result));
        assert!(expected(ProbeKind::FreshGssDataNodeTcp, result));
        result.stage = wire::ProbeStage::Socket;
        result.fd_flags = 0;
        assert!(!expected(ProbeKind::FreshNameNodeTcp, result));
    }
    #[test]
    fn another_source_never_activates_fixed_fixture_probe() {
        let (bootstrap, _, source) = super::super::tests::grant_and_bootstrap();
        let source = Source::decode(&source, &bootstrap).unwrap();
        assert!(
            wire::owned_probe_datanode(&source, &bootstrap).is_none(),
            "in-memory peer's /data source is not owned fixture"
        );
    }
}
