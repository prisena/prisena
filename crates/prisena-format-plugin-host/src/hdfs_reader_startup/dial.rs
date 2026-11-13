//! Same-task supervision of FD 204 and the post-Grant FD 205 dial exchange.
use super::{
    ReaderExecutionAuthority, ReaderProcess, ReaderStartupError, Result, checkpoint, monotonic_ns,
};
use prisena_format_plugin_contract::{
    hdfs_reader::{Bootstrap, EndpointRole},
    reader_dial::{self, Command, FRAME_BYTES, Outcome, Phase, Reply, Request},
};
use rustix::{
    io::Errno,
    net::{
        self, AddressFamily, SendAncillaryBuffer, SendAncillaryMessage, SendFlags, SocketType,
        sockopt,
    },
};
use std::{
    alloc::Layout,
    io::{self, IoSlice, Read},
    mem::MaybeUninit,
    net::{SocketAddr, TcpStream},
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
};

const SOCKET_DIRECTION_REQUEST: usize = 64 * 1024;
const CONNECT_NS: u64 = 5_000_000_000;
const ANCILLARY_BYTES: usize = rustix::cmsg_space!(ScmRights(1));

#[repr(C)]
struct Ancillary {
    _alignment: [libc::cmsghdr; 0],
    bytes: [MaybeUninit<u8>; ANCILLARY_BYTES],
}

impl Ancillary {
    fn new() -> Self {
        Self {
            _alignment: [],
            bytes: [MaybeUninit::uninit(); ANCILLARY_BYTES],
        }
    }
}

struct Attempt<P> {
    sequence: u64,
    ordinal: u8,
    remote_possible: bool,
    _permit: P,
}

struct PendingRight {
    socket: OwnedFd,
    address: SocketAddr,
    slot: usize,
}

enum Progress {
    Read,
    Connect {
        socket: OwnedFd,
        address: SocketAddr,
        deadline: u64,
        slot: usize,
        sequence: u64,
    },
    Reply(Option<PendingRight>),
    Drain,
    Closed,
}

pub(super) struct DialRun<'a, A: ReaderExecutionAuthority> {
    driver: Driver<A::DialPermit>,
    pub(super) process: ReaderProcess<'a, A>,
}

struct Driver<P> {
    progress: Progress,
    active: [Option<Attempt<P>>; 3],
    frame: [u8; FRAME_BYTES],
    binding: [u8; 32],
    sequence: u64,
    offset: usize,
    final_control: bool,
    owned_probe_datanode: Option<u8>,
}

fn allows_probe(owned_datanode: Option<u8>, phase: Phase, ordinal: u8) -> bool {
    match phase {
        Phase::ProbeNameNode => owned_datanode.is_some() && ordinal == 0,
        Phase::ProbeDataNode => owned_datanode == Some(ordinal),
        _ => true,
    }
}

pub(super) fn working_layouts() -> impl IntoIterator<Item = (&'static str, Layout, usize)> {
    [
        (
            "host-reader-dial-poll",
            Layout::new::<[libc::pollfd; 3]>(),
            0,
        ),
        ("host-reader-dial-request", Layout::new::<Request>(), 0),
        ("host-reader-dial-reply", Layout::new::<Reply>(), 0),
        ("host-reader-dial-stage", Layout::new::<Progress>(), 0),
        (
            "host-reader-dial-sockaddr",
            Layout::new::<libc::sockaddr_storage>(),
            0,
        ),
        (
            "host-reader-dial-observed-peer",
            Layout::new::<Option<net::SocketAddrAny>>(),
            0,
        ),
        (
            "host-reader-dial-ancillary",
            Layout::new::<Ancillary>(),
            ANCILLARY_BYTES,
        ),
        (
            "host-reader-dial-right",
            Layout::new::<[BorrowedFd<'static>; 1]>(),
            0,
        ),
        (
            "host-reader-dial-send-control",
            Layout::new::<SendAncillaryBuffer<'static, 'static, 'static>>(),
            0,
        ),
        (
            "host-reader-dial-recv-header",
            Layout::new::<libc::msghdr>(),
            0,
        ),
        ("host-reader-dial-recv-marker", Layout::new::<u8>(), 0),
        (
            "host-reader-dial-send-iov",
            Layout::new::<[IoSlice<'static>; 1]>(),
            0,
        ),
        ("host-reader-dial-recv-iov", Layout::new::<libc::iovec>(), 0),
    ]
}

impl<'a, A: ReaderExecutionAuthority> DialRun<'a, A> {
    pub(super) fn new(
        process: ReaderProcess<'a, A>,
        bootstrap: &Bootstrap,
        nonce: [u8; 32],
        owned_probe_datanode: Option<u8>,
    ) -> Result<Self> {
        sockopt::set_socket_nosigpipe(process.dial_lanes()?.1, true)
            .map_err(|_| ReaderStartupError::Transport)?;
        Ok(Self {
            driver: Driver {
                progress: Progress::Read,
                active: [None, None, None],
                frame: [0; FRAME_BYTES],
                binding: reader_dial::binding(bootstrap.digest(), nonce),
                sequence: 0,
                offset: 0,
                final_control: false,
                owned_probe_datanode,
            },
            process,
        })
    }

    pub(super) fn read_control(
        &mut self,
        mut bytes: &mut [u8],
        bootstrap: &Bootstrap,
        deadline: u64,
    ) -> Result<()> {
        let authority = self.process.authority;
        let correlation = self.process.correlation;
        let (mut control, lane) = self.process.dial_lanes()?;
        while !bytes.is_empty() {
            authority.checkpoint(&correlation)?;
            let now = monotonic_ns()?;
            let remaining = deadline
                .checked_sub(now)
                .filter(|left| *left > 0)
                .ok_or(ReaderStartupError::Deadline)?;
            let (tcp, remaining) = match &self.driver.progress {
                Progress::Connect {
                    socket, deadline, ..
                } => {
                    let left = deadline.saturating_sub(now);
                    (socket.as_raw_fd(), remaining.min(left))
                }
                _ => (-1, remaining),
            };
            let lane_events = match self.driver.progress {
                Progress::Reply(_) => libc::POLLIN | libc::POLLOUT,
                Progress::Closed => 0,
                _ => libc::POLLIN,
            };
            let mut poll = [
                libc::pollfd {
                    fd: control.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: if lane_events == 0 {
                        -1
                    } else {
                        lane.as_raw_fd()
                    },
                    events: lane_events,
                    revents: 0,
                },
                libc::pollfd {
                    fd: tcp,
                    events: libc::POLLOUT,
                    revents: 0,
                },
            ];
            // SAFETY: all three initialized entries are live for the call, and
            // -1 is poll's explicit unused descriptor.
            let ready = unsafe {
                libc::poll(
                    poll.as_mut_ptr(),
                    3,
                    remaining.div_ceil(1_000_000).min(250) as i32,
                )
            };
            if ready < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(ReaderStartupError::Transport);
            }
            // FD 204 always gets the first turn, including EOF, while an
            // unrelated TCP connect or FD 205 send is waiting on the kernel.
            if poll[0].revents != 0 {
                match control.read(bytes) {
                    Ok(0) => return Err(ReaderStartupError::Transport),
                    Ok(n) => bytes = &mut bytes[n..],
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) => {}
                    Err(_) => return Err(ReaderStartupError::Transport),
                }
            }
            if bytes.is_empty() {
                // Classify a complete FD 204 header before any simultaneous
                // FD 205 demand can cross the final-report gate.
                break;
            }
            authority.checkpoint(&correlation)?;
            checkpoint(deadline)?;
            self.driver.advance(
                lane,
                poll[1].revents,
                poll[2].revents,
                bootstrap,
                deadline,
                authority,
            )?;
        }
        Ok(())
    }

    pub(super) fn begin_final_report(&mut self) -> Result<()> {
        self.require_idle()?;
        if matches!(self.driver.progress, Progress::Read) {
            self.driver.progress = Progress::Drain;
        }
        Ok(())
    }

    fn require_idle(&self) -> Result<()> {
        if self.driver.offset != 0
            || !matches!(
                self.driver.progress,
                Progress::Read | Progress::Drain | Progress::Closed
            )
            || self.driver.active.iter().any(Option::is_some)
        {
            return Err(ReaderStartupError::Protocol);
        }
        Ok(())
    }

    pub(super) fn require_eof_after_exit(&mut self) -> Result<()> {
        self.require_idle()?;
        let lane = self.process.dial_lanes()?.1;
        match recv_command(lane, &mut self.driver.frame)? {
            Some(0) => Ok(()),
            _ => Err(ReaderStartupError::Protocol),
        }
    }
}

impl<A: ReaderExecutionAuthority> Drop for DialRun<'_, A> {
    fn drop(&mut self) {
        // Drop any actual Host socket before returning local custody. After
        // a partial SCM send the corresponding slot may still be remote.
        self.driver.progress = Progress::Closed;
        for attempt in &mut self.driver.active {
            if attempt.as_ref().is_some_and(|owner| !owner.remote_possible) {
                *attempt = None;
            }
        }
        if self.driver.active.iter().any(Option::is_some) {
            self.process.close_parent_ends();
            if !self.process.abort_and_reap() {
                self.process.wait_ownership_lost = true;
                for attempt in &mut self.driver.active {
                    std::mem::forget(attempt.take());
                }
            }
        }
    }
}

impl<P> Driver<P> {
    fn advance(
        &mut self,
        lane: &UnixStream,
        lane_ready: i16,
        tcp_ready: i16,
        bootstrap: &Bootstrap,
        deadline: u64,
        authority: &impl ReaderExecutionAuthority<DialPermit = P>,
    ) -> Result<()> {
        if lane_ready & libc::POLLNVAL != 0 {
            return Err(ReaderStartupError::Transport);
        }
        match std::mem::replace(&mut self.progress, Progress::Closed) {
            Progress::Read => {
                self.progress = Progress::Read;
                if lane_ready != 0 {
                    self.receive(lane, bootstrap, deadline, authority)?;
                }
            }
            Progress::Connect {
                socket,
                address,
                deadline,
                slot,
                sequence,
            } => {
                if lane_ready != 0 {
                    return Err(ReaderStartupError::Protocol);
                }
                if monotonic_ns()? >= deadline || (tcp_ready != 0 && !connected(&socket)?) {
                    drop(socket);
                    self.active[slot] = None;
                    self.reply(sequence, Outcome::Refused, None)?;
                } else if tcp_ready != 0 {
                    self.connected_reply(sequence, address, socket, slot)?;
                } else {
                    self.progress = Progress::Connect {
                        socket,
                        address,
                        deadline,
                        slot,
                        sequence,
                    };
                }
            }
            Progress::Reply(mut right) => {
                if lane_ready & (libc::POLLIN | libc::POLLERR | libc::POLLHUP) != 0 {
                    return Err(ReaderStartupError::Protocol);
                }
                if lane_ready & libc::POLLOUT != 0 {
                    let owner = match &right {
                        Some(pending) => {
                            verify_connected_peer(pending)?;
                            let owner = self.active[pending.slot]
                                .as_mut()
                                .ok_or(ReaderStartupError::Protocol)?;
                            // Until sendmsg reports no bytes were accepted,
                            // conservatively retain this attempt as remote.
                            owner.remote_possible = true;
                            Some(owner)
                        }
                        None => None,
                    };
                    match send_reply(
                        lane,
                        &self.frame[self.offset..],
                        right.as_ref().map(|pending| &pending.socket),
                    )? {
                        Some(n) => {
                            // A positive partial send moves ancillary rights
                            // once. Next send carries only ordinary bytes.
                            drop(right.take());
                            self.offset += n;
                        }
                        None => {
                            if let Some(owner) = owner {
                                owner.remote_possible = false;
                            }
                        }
                    }
                }
                if self.offset == FRAME_BYTES {
                    self.offset = 0;
                    self.progress = Progress::Read;
                } else {
                    self.progress = Progress::Reply(right);
                }
            }
            Progress::Drain => {
                self.progress = Progress::Drain;
                if lane_ready != 0 {
                    match recv_command(lane, &mut self.frame)? {
                        Some(0) => self.progress = Progress::Closed,
                        Some(_) => return Err(ReaderStartupError::Protocol),
                        None => {}
                    }
                }
            }
            Progress::Closed => {}
        }
        Ok(())
    }

    fn receive(
        &mut self,
        lane: &UnixStream,
        bootstrap: &Bootstrap,
        deadline: u64,
        authority: &impl ReaderExecutionAuthority<DialPermit = P>,
    ) -> Result<()> {
        let Some(n) = recv_command(lane, &mut self.frame[self.offset..])? else {
            return Ok(());
        };
        if n == 0 {
            if self.offset != 0 || self.active.iter().any(Option::is_some) {
                return Err(ReaderStartupError::Protocol);
            }
            self.progress = Progress::Closed;
            return Ok(());
        }
        self.offset += n;
        if self.offset != FRAME_BYTES {
            return Ok(());
        }
        let request = Request::decode(&self.frame).map_err(|_| ReaderStartupError::Protocol)?;
        if request.binding != self.binding || self.sequence.checked_add(1) != Some(request.sequence)
        {
            return Err(ReaderStartupError::Protocol);
        }
        self.sequence = request.sequence;
        self.offset = 0;
        match request.command {
            Command::Dial { phase, ordinal } => self.start(
                request.sequence,
                phase,
                ordinal,
                bootstrap,
                deadline,
                authority,
            ),
            Command::Retire { attempt } => {
                let slot = self
                    .active
                    .iter_mut()
                    .find(|slot| {
                        slot.as_ref()
                            .is_some_and(|owner| owner.sequence == attempt && owner.remote_possible)
                    })
                    .ok_or(ReaderStartupError::Protocol)?;
                *slot = None;
                self.reply(request.sequence, Outcome::Retired, None)
            }
        }
    }

    fn start(
        &mut self,
        sequence: u64,
        phase: Phase,
        ordinal: u8,
        bootstrap: &Bootstrap,
        deadline: u64,
        authority: &impl ReaderExecutionAuthority<DialPermit = P>,
    ) -> Result<()> {
        if !allows_probe(self.owned_probe_datanode, phase, ordinal) {
            return Err(ReaderStartupError::Authority);
        }
        let role = match phase {
            Phase::NameNode | Phase::FinalNameNode | Phase::ProbeNameNode => EndpointRole::NameNode,
            Phase::DataNode | Phase::ProbeDataNode => EndpointRole::DataNode,
        };
        if self.final_control && phase != Phase::FinalNameNode {
            return Err(ReaderStartupError::Protocol);
        }
        if phase == Phase::FinalNameNode {
            if self.active.iter().any(Option::is_some) {
                return Err(ReaderStartupError::Protocol);
            }
            self.final_control = true;
        }
        let address = bootstrap
            .endpoints()
            .find(|endpoint| endpoint.role == role && endpoint.ordinal == ordinal)
            .ok_or(ReaderStartupError::Authority)?
            .address;
        let slot = match role {
            EndpointRole::NameNode if self.active[0].is_none() => Some(0),
            EndpointRole::NameNode => None,
            EndpointRole::DataNode => {
                let slots = &self.active[1..];
                if slots.iter().flatten().any(|owner| owner.ordinal == ordinal) {
                    None
                } else {
                    slots
                        .iter()
                        .position(Option::is_none)
                        .map(|index| index + 1)
                }
            }
        }
        .ok_or(ReaderStartupError::Protocol)?;

        authority.checkpoint(bootstrap.correlation())?;
        checkpoint(deadline)?;
        let permit = authority.reserve_dial(phase)?;
        self.active[slot] = Some(Attempt {
            sequence,
            ordinal,
            remote_possible: false,
            _permit: permit,
        });
        let connect_deadline = deadline.min(monotonic_ns()?.saturating_add(CONNECT_NS));
        let Some(socket) = prepare_socket(address)? else {
            self.active[slot] = None;
            return self.reply(sequence, Outcome::Refused, None);
        };
        match net::connect(&socket, &address) {
            Ok(()) => self.connected_reply(sequence, address, socket, slot),
            Err(Errno::INPROGRESS | Errno::ALREADY | Errno::INTR) => {
                self.progress = Progress::Connect {
                    socket,
                    address,
                    deadline: connect_deadline,
                    slot,
                    sequence,
                };
                Ok(())
            }
            Err(_) => {
                drop(socket);
                self.active[slot] = None;
                self.reply(sequence, Outcome::Refused, None)
            }
        }
    }

    fn connected_reply(
        &mut self,
        sequence: u64,
        address: SocketAddr,
        socket: OwnedFd,
        slot: usize,
    ) -> Result<()> {
        self.reply(
            sequence,
            Outcome::Connected,
            Some(PendingRight {
                socket,
                address,
                slot,
            }),
        )
    }

    fn reply(
        &mut self,
        sequence: u64,
        outcome: Outcome,
        right: Option<PendingRight>,
    ) -> Result<()> {
        Reply {
            sequence,
            binding: self.binding,
            outcome,
        }
        .encode(&mut self.frame)
        .map_err(|_| ReaderStartupError::Protocol)?;
        self.progress = Progress::Reply(right);
        Ok(())
    }
}

fn verify_connected_peer(right: &PendingRight) -> Result<()> {
    verify_capacities(&right.socket)?;
    let peer = net::getpeername(&right.socket)
        .map_err(|_| ReaderStartupError::Transport)?
        .and_then(|peer| SocketAddr::try_from(peer).ok());
    if peer != Some(right.address) {
        return Err(ReaderStartupError::Authority);
    }
    Ok(())
}

fn recv_command(mut lane: &UnixStream, frame: &mut [u8]) -> Result<Option<usize>> {
    // Darwin may externalize excess SCM_RIGHTS before a destructive recvmsg
    // reports truncation. A non-importing peek detects any control with a
    // single byte and never interprets kernel-private ancillary data.
    let mut marker = 0u8;
    let mut iov = libc::iovec {
        iov_base: frame.as_mut_ptr().cast(),
        iov_len: frame.len(),
    };
    let mut message = libc::msghdr {
        msg_name: std::ptr::null_mut(),
        msg_namelen: 0,
        msg_iov: &mut iov,
        msg_iovlen: 1,
        msg_control: (&mut marker as *mut u8).cast(),
        msg_controllen: 1,
        msg_flags: 0,
    };
    // SAFETY: message points only to the live frame, one iovec and one
    // writable control byte. The private stream stays borrowed for the call.
    let peeked = unsafe {
        libc::recvmsg(
            lane.as_raw_fd(),
            &mut message,
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        )
    };
    if peeked < 0 {
        return match io::Error::last_os_error().kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Ok(None),
            _ => Err(ReaderStartupError::Transport),
        };
    }
    if message.msg_controllen != 0 || message.msg_flags & (libc::MSG_TRUNC | libc::MSG_CTRUNC) != 0
    {
        return Err(ReaderStartupError::Protocol);
    }
    let n = peeked as usize;
    if n == 0 {
        return Ok(Some(0));
    }
    // FD 205 has one Host reader. The peer can only append, so a plain read
    // of this already-inspected prefix cannot cross a newly appended right.
    match lane.read(&mut frame[..n]) {
        Ok(0) => Err(ReaderStartupError::Transport),
        Ok(n) => Ok(Some(n)),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(None)
        }
        Err(_) => Err(ReaderStartupError::Transport),
    }
}

fn send_reply(lane: &UnixStream, frame: &[u8], right: Option<&OwnedFd>) -> Result<Option<usize>> {
    let mut storage = Ancillary::new();
    let mut ancillary = SendAncillaryBuffer::new(&mut storage.bytes);
    let rights = right.map(|socket| [socket.as_fd()]);
    if let Some(rights) = &rights
        && !ancillary.push(SendAncillaryMessage::ScmRights(rights))
    {
        return Err(ReaderStartupError::Protocol);
    }
    match net::sendmsg(
        lane,
        &[IoSlice::new(frame)],
        &mut ancillary,
        SendFlags::DONTWAIT,
    ) {
        Ok(n) if (1..=frame.len()).contains(&n) => Ok(Some(n)),
        Err(Errno::AGAIN) => Ok(None),
        // Once a send may have escaped, the driver keeps the same original
        // slot through actual reap. It never retries an ambiguous right.
        _ => Err(ReaderStartupError::Transport),
    }
}

fn prepare_socket(address: SocketAddr) -> Result<Option<OwnedFd>> {
    verify_default_capacity(c"net.inet.tcp.recvspace")?;
    verify_default_capacity(c"net.inet.tcp.sendspace")?;
    let family = if address.is_ipv4() {
        AddressFamily::INET
    } else {
        AddressFamily::INET6
    };
    let socket = {
        // Contention is a known refusal before construction. Never block the
        // Reader supervisor's deadline/cancellation on an unrelated spawn.
        let Some(_guard) = crate::spawn_fd_gate::Guard::try_acquire() else {
            return Ok(None);
        };
        let Ok(socket) = net::socket(family, SocketType::STREAM, Some(net::ipproto::TCP)) else {
            return Ok(None);
        };
        // On refusal the socket drops before the guard. On success only a
        // CLOEXEC descriptor can leave this critical section.
        rustix::io::fcntl_setfd(&socket, rustix::io::FdFlags::CLOEXEC)
            .map_err(|_| ReaderStartupError::Transport)?;
        socket
    };
    let stream = TcpStream::from(socket);
    stream
        .set_nonblocking(true)
        .map_err(|_| ReaderStartupError::Transport)?;
    verify_capacities(&stream)?;
    sockopt::set_socket_recv_buffer_size(&stream, SOCKET_DIRECTION_REQUEST)
        .map_err(|_| ReaderStartupError::Transport)?;
    sockopt::set_socket_send_buffer_size(&stream, SOCKET_DIRECTION_REQUEST)
        .map_err(|_| ReaderStartupError::Transport)?;
    sockopt::set_socket_nosigpipe(&stream, true).map_err(|_| ReaderStartupError::Transport)?;
    verify_capacities(&stream)?;
    Ok(Some(stream.into()))
}

fn verify_default_capacity(name: &std::ffi::CStr) -> Result<()> {
    let mut capacity: libc::c_int = 0;
    let mut length = std::mem::size_of_val(&capacity);
    // SAFETY: name is NUL terminated and the kernel receives exactly the size
    // of the initialized writable integer; no new sysctl value is provided.
    let result = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&mut capacity as *mut libc::c_int).cast(),
            &mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    if result != 0
        || length != std::mem::size_of_val(&capacity)
        || !usize::try_from(capacity)
            .is_ok_and(|n| (1..=reader_dial::SOCKET_DIRECTION_BYTES as usize).contains(&n))
    {
        return Err(ReaderStartupError::UnsupportedPlatform);
    }
    Ok(())
}

fn verify_capacities(socket: impl AsFd) -> Result<()> {
    let recv =
        sockopt::socket_recv_buffer_size(&socket).map_err(|_| ReaderStartupError::Transport)?;
    let send =
        sockopt::socket_send_buffer_size(&socket).map_err(|_| ReaderStartupError::Transport)?;
    let bounded = 1..=reader_dial::SOCKET_DIRECTION_BYTES as usize;
    if !bounded.contains(&recv) || !bounded.contains(&send) {
        return Err(ReaderStartupError::UnsupportedPlatform);
    }
    Ok(())
}

fn connected(socket: &OwnedFd) -> Result<bool> {
    sockopt::socket_error(socket)
        .map(|result| result.is_ok())
        .map_err(|_| ReaderStartupError::Transport)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        net::{Ipv4Addr, Ipv6Addr, TcpListener},
        os::fd::FromRawFd,
        time::Duration,
    };

    #[test]
    fn probe_permission_binds_the_armed_fixture_and_exact_sparse_ordinal() {
        for phase in [Phase::ProbeNameNode, Phase::ProbeDataNode] {
            assert!(!allows_probe(None, phase, 0));
        }
        assert!(allows_probe(Some(11), Phase::ProbeNameNode, 0));
        assert!(!allows_probe(Some(11), Phase::ProbeNameNode, 11));
        assert!(!allows_probe(Some(11), Phase::ProbeDataNode, 0));
        assert!(!allows_probe(Some(11), Phase::ProbeDataNode, 3));
        assert!(allows_probe(Some(11), Phase::ProbeDataNode, 11));
        assert!(allows_probe(None, Phase::DataNode, 3));
    }

    const IO_TIMEOUT: Duration = Duration::from_secs(2);

    #[test]
    fn dial_reply_moves_one_connected_right_with_exact_ipv4_peer() {
        check_connected_right(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap());
    }

    #[test]
    fn dial_reply_moves_one_connected_right_with_exact_ipv6_peer() {
        check_connected_right(TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).unwrap());
    }

    fn check_connected_right(listener: TcpListener) {
        let address = listener.local_addr().unwrap();
        let tcp = TcpStream::connect_timeout(&address, IO_TIMEOUT).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        peer.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
        peer.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
        sockopt::set_socket_recv_buffer_size(&tcp, SOCKET_DIRECTION_REQUEST).unwrap();
        sockopt::set_socket_send_buffer_size(&tcp, SOCKET_DIRECTION_REQUEST).unwrap();
        let mut pending = PendingRight {
            socket: tcp.into(),
            address,
            slot: 0,
        };
        verify_connected_peer(&pending).unwrap();
        pending.address.set_port(address.port() ^ 1);
        assert!(matches!(
            verify_connected_peer(&pending),
            Err(ReaderStartupError::Authority)
        ));
        pending.address = address;

        let (mut sender, mut receiver) = UnixStream::pair().unwrap();
        sender.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
        receiver.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
        let reply = Reply {
            sequence: 1,
            binding: [7; 32],
            outcome: Outcome::Connected,
        };
        let mut frame = [0; FRAME_BYTES];
        reply.encode(&mut frame).unwrap();
        let sent = send_reply(&sender, &frame, Some(&pending.socket))
            .unwrap()
            .unwrap();
        drop(pending);
        sender.write_all(&frame[sent..]).unwrap();

        let mut bytes = [0; FRAME_BYTES];
        let (received, right) = receive_one_test_right(&receiver, &mut bytes);
        receiver.read_exact(&mut bytes[received..]).unwrap();
        assert_eq!(Reply::decode(&bytes).unwrap(), reply);
        let mut transferred = TcpStream::from(right);
        assert_eq!(transferred.peer_addr().unwrap(), address);
        transferred.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
        transferred.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
        transferred.write_all(b"A").unwrap();
        let mut byte = [0];
        peer.read_exact(&mut byte).unwrap();
        assert_eq!(byte, *b"A");
        peer.write_all(b"B").unwrap();
        transferred.read_exact(&mut byte).unwrap();
        assert_eq!(byte, *b"B");
        drop(transferred);
        assert_eq!(peer.read(&mut byte).unwrap(), 0);
    }

    // The test sender above emitted a single descriptor. Inspect the actual
    // Darwin header directly, without using an ancillary drain on truncation.
    fn receive_one_test_right(receiver: &UnixStream, frame: &mut [u8]) -> (usize, OwnedFd) {
        #[repr(C)]
        struct SingleRight {
            header: libc::cmsghdr,
            descriptor: libc::c_int,
        }
        let mut control = SingleRight {
            header: libc::cmsghdr {
                cmsg_len: 0,
                cmsg_level: 0,
                cmsg_type: 0,
            },
            descriptor: -1,
        };
        let mut iov = libc::iovec {
            iov_base: frame.as_mut_ptr().cast(),
            iov_len: frame.len(),
        };
        let size = std::mem::size_of::<SingleRight>() as libc::socklen_t;
        let mut message = libc::msghdr {
            msg_name: std::ptr::null_mut(),
            msg_namelen: 0,
            msg_iov: &mut iov,
            msg_iovlen: 1,
            msg_control: (&mut control as *mut SingleRight).cast(),
            msg_controllen: size,
            msg_flags: 0,
        };
        // SAFETY: one real iovec and one aligned control slot are writable
        // for their declared lengths, and the actual test lane stays open.
        let received = unsafe { libc::recvmsg(receiver.as_raw_fd(), &mut message, 0) };
        assert!(received > 0);
        assert!(control.descriptor >= 0);
        // SAFETY: this fd was installed by recvmsg from the test's sole
        // SCM_RIGHTS send. No other owner has adopted that installed fd.
        let right = unsafe { OwnedFd::from_raw_fd(control.descriptor) };
        assert_eq!(message.msg_flags & (libc::MSG_TRUNC | libc::MSG_CTRUNC), 0);
        assert_eq!(message.msg_controllen, size);
        assert_eq!(control.header.cmsg_len, size);
        assert_eq!(control.header.cmsg_level, libc::SOL_SOCKET);
        assert_eq!(control.header.cmsg_type, libc::SCM_RIGHTS);
        (received as usize, right)
    }

    #[test]
    fn command_peek_reads_short_bytes_but_keeps_foreign_right_unimported() {
        let (mut sender, receiver) = UnixStream::pair().unwrap();
        receiver.set_nonblocking(true).unwrap();
        let request = Request {
            sequence: 1,
            binding: [7; 32],
            command: Command::Dial {
                phase: Phase::NameNode,
                ordinal: 0,
            },
        };
        let mut frame = [0; FRAME_BYTES];
        request.encode(&mut frame).unwrap();
        let mut bytes = [0; FRAME_BYTES];
        let split = 13;
        sender.write_all(&frame[..split]).unwrap();
        let mut offset = recv_command(&receiver, &mut bytes).unwrap().unwrap();
        assert!((1..=split).contains(&offset));
        sender.write_all(&frame[split..]).unwrap();
        while offset < FRAME_BYTES {
            let read = recv_command(&receiver, &mut bytes[offset..])
                .unwrap()
                .unwrap();
            assert!(read > 0);
            offset += read;
        }
        assert_eq!(Request::decode(&bytes).unwrap(), request);

        let (right, mut peer) = UnixStream::pair().unwrap();
        let right: OwnedFd = right.into();
        assert!(send_reply(&sender, &frame, Some(&right)).unwrap().is_some());
        drop(right);
        assert!(matches!(
            recv_command(&receiver, &mut bytes),
            Err(ReaderStartupError::Protocol)
        ));
        peer.set_nonblocking(true).unwrap();
        let mut byte = [0];
        assert_eq!(
            peer.read(&mut byte).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        // The queued right still keeps its peer open after the rejection.
        // Closing the receiving lane discards the queued right in the kernel.
        drop(receiver);
        let mut pending = libc::pollfd {
            fd: peer.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: the single initialized entry borrows the live peer FD.
        let ready = unsafe { libc::poll(&mut pending, 1, IO_TIMEOUT.as_millis() as i32) };
        assert_eq!(ready, 1);
        assert_eq!(peer.read(&mut byte).unwrap(), 0);
    }
}
