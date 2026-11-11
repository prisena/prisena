//! One ordered exchange on the inherited private stream. A known physical
//! socket close and the caller's completed protocol-owner destruction precede
//! a Retire request. An ambiguous exchange or close is left to Reader reap.
use super::{Control, Failure, Result};
use prisena_format_plugin_contract::reader_dial::{
    Command, FRAME_BYTES, Outcome, Phase, Reply, Request, SOCKET_DIRECTION_BYTES,
};
use std::{
    alloc::Layout,
    cell::Cell,
    io::{self, Write},
    mem::size_of,
    net::{Shutdown, SocketAddr},
    os::{
        fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};
use tokio::net::TcpStream;

const RIGHTS_LIMIT: usize = 4;
const FD_BYTES: usize = size_of::<libc::c_int>();
// SAFETY: the fixed sizes are small and fit the target's CMSG arithmetic.
const ANCILLARY_BYTES: usize =
    unsafe { libc::CMSG_SPACE((RIGHTS_LIMIT * FD_BYTES) as libc::c_uint) as usize };
const DATA_OFFSET: usize = unsafe { libc::CMSG_LEN(0) as usize };

#[repr(C)]
struct Ancillary {
    bytes: [u8; ANCILLARY_BYTES],
    _alignment: [libc::cmsghdr; 0],
}
impl Ancillary {
    fn new() -> Self {
        Self {
            bytes: [0; ANCILLARY_BYTES],
            _alignment: [],
        }
    }

    /// A truncated Darwin record can declare a larger cmsg_len than the
    /// copied prefix. Own complete copied SCM_RIGHTS entries only. Anything
    /// beyond that prefix requires actual process exit to establish close.
    ///
    /// SAFETY: extent and truncation flags must be from the successful
    /// recvmsg into this buffer on the inherited Unix stream. Only that
    /// syscall can supply newly installed descriptor numbers.
    unsafe fn collect(
        &self,
        extent: usize,
        control_truncated: bool,
        previous: Option<&OwnedFd>,
    ) -> (KnownRights, bool) {
        let mut rights = KnownRights::default();
        let Some(mut remaining) = self.bytes.get(..extent) else {
            // An impossible returned extent gives no reliable copied prefix.
            return (rights, false);
        };
        let mut valid = !control_truncated;
        while !remaining.is_empty() {
            if remaining.len() < DATA_OFFSET || remaining.len() < size_of::<libc::cmsghdr>() {
                return (rights, false);
            }
            // SAFETY: the complete native header is within the checked
            // extent. No ancillary iterator or header-following macro runs.
            let header = unsafe { remaining.as_ptr().cast::<libc::cmsghdr>().read_unaligned() };
            let Some(length) = as_usize(header.cmsg_len).filter(|length| *length >= DATA_OFFSET)
            else {
                return (rights, false);
            };
            if length > remaining.len() && !control_truncated {
                return (rights, false);
            }
            let copied = length.min(remaining.len());
            if header.cmsg_level == libc::SOL_SOCKET && header.cmsg_type == libc::SCM_RIGHTS {
                let (descriptors, tail) = remaining[DATA_OFFSET..copied].as_chunks::<FD_BYTES>();
                for bytes in descriptors {
                    let fd = libc::c_int::from_ne_bytes(*bytes);
                    // SAFETY: this is a complete kernel-returned right.
                    valid &= unsafe { rights.collect(fd, previous) };
                }
                valid &= length > DATA_OFFSET && tail.is_empty();
            } else {
                // Its declared boundary still lets us close later known
                // rights in this batch. The exchange can never succeed.
                valid = false;
            }
            if length >= remaining.len() {
                return (rights, valid && length == remaining.len());
            }
            // The declared length was bounded by remaining and our fixed
            // capacity. CMSG_SPACE supplies the target ABI's alignment,
            // including Darwin's 4-byte alignment on 64-bit.
            let next = unsafe { libc::CMSG_SPACE((length - DATA_OFFSET) as libc::c_uint) as usize };
            if next < length || next > remaining.len() {
                return (rights, false);
            }
            remaining = &remaining[next..];
        }
        (rights, valid)
    }
}

/// On Darwin peek does not externalize SCM_RIGHTS. Give the kernel only
/// enough space for the header so no ancillary payload can enter this read.
#[cfg(target_os = "macos")]
fn peek_right(
    fd: libc::c_int,
    destination: &mut [u8],
    ancillary: &mut Ancillary,
    may_receive_right: bool,
) -> Result<Option<(usize, bool)>> {
    let received = match receive_once(
        fd,
        destination,
        &mut ancillary.bytes[..DATA_OFFSET],
        libc::MSG_PEEK,
    ) {
        Ok(received) => received,
        Err(error) if retryable(&error) => return Ok(None),
        Err(_) => return Err(Failure::Unavailable),
    };
    if received.flags & libc::MSG_TRUNC != 0 || received.bytes > destination.len() {
        return Err(Failure::Protocol);
    }
    if received.bytes == 0 {
        return Err(Failure::Unavailable);
    }
    let truncated = received.flags & libc::MSG_CTRUNC != 0;
    if received.control == 0 && !truncated {
        return Ok(Some((received.bytes, false)));
    }
    // Header-only capacity truncates even the one expected right. Verify its
    // declared extent without reading payload or adopting any descriptor.
    if !may_receive_right || received.control != DATA_OFFSET || !truncated {
        return Err(Failure::Protocol);
    }
    // SAFETY: this successful Darwin peek returned exactly the initialized
    // header. Read only that header; no descriptor payload was copied.
    let header = unsafe {
        ancillary
            .bytes
            .as_ptr()
            .cast::<libc::cmsghdr>()
            .read_unaligned()
    };
    if header.cmsg_level != libc::SOL_SOCKET
        || header.cmsg_type != libc::SCM_RIGHTS
        || as_usize(header.cmsg_len) != Some(DATA_OFFSET + FD_BYTES)
    {
        return Err(Failure::Protocol);
    }
    Ok(Some((received.bytes, true)))
}

struct Received {
    bytes: usize,
    control: usize,
    flags: libc::c_int,
}

fn receive_once(
    fd: libc::c_int,
    destination: &mut [u8],
    control: &mut [u8],
    flags: libc::c_int,
) -> io::Result<Received> {
    let mut iov = libc::iovec {
        iov_base: destination.as_mut_ptr().cast(),
        iov_len: destination.len(),
    };
    let mut message = libc::msghdr {
        msg_name: std::ptr::null_mut(),
        msg_namelen: 0,
        msg_iov: &mut iov,
        msg_iovlen: 1,
        msg_control: control.as_mut_ptr().cast(),
        msg_controllen: control.len() as _,
        msg_flags: 0,
    };
    // SAFETY: the bounded destination and aligned control buffers are live
    // for this nonblocking recvmsg on the actual inherited descriptor.
    let bytes = unsafe { libc::recvmsg(fd, &mut message, flags | libc::MSG_DONTWAIT) };
    if bytes < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Received {
        bytes: bytes as usize,
        control: as_usize(message.msg_controllen).unwrap_or(usize::MAX),
        flags: message.msg_flags,
    })
}

fn retryable(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
    )
}

#[derive(Default)]
struct KnownRights([Option<OwnedFd>; RIGHTS_LIMIT]);

impl KnownRights {
    /// SAFETY: fd is a complete descriptor number from the actual kernel
    /// receive, rather than an integer decoded from the application frame.
    unsafe fn collect(&mut self, fd: libc::c_int, previous: Option<&OwnedFd>) -> bool {
        if fd < 0
            || previous.is_some_and(|prior| prior.as_raw_fd() == fd)
            || self.0.iter().flatten().any(|prior| prior.as_raw_fd() == fd)
        {
            return false;
        }
        let Some(place) = self.0.iter_mut().find(|place| place.is_none()) else {
            // At most RIGHTS_LIMIT complete integers fit our bounded receive.
            // Refuse and let process exit retire anything unaccounted for.
            return false;
        };
        // SAFETY: the kernel installed this right and we verified there
        // is no other owning slot for its descriptor number.
        *place = Some(unsafe { OwnedFd::from_raw_fd(fd) });
        true
    }

    fn take_single(mut self) -> Result<Option<OwnedFd>> {
        let first = self.0[0].take();
        if self.0.iter().any(Option::is_some) {
            return Err(Failure::Protocol);
        }
        Ok(first)
    }
}

fn as_usize(value: impl TryInto<usize>) -> Option<usize> {
    value.try_into().ok()
}

struct ExchangeWork {
    frame: [u8; FRAME_BYTES],
    ancillary: Ancillary,
    wait: [libc::pollfd; 2],
    right: Option<OwnedFd>,
}

pub(super) struct Dialer<'a> {
    private: &'a UnixStream,
    control: &'a Control<'a>,
    binding: [u8; 32],
    sequence: Cell<u64>,
    active: Cell<Option<(u64, bool)>>,
    fault: Cell<bool>,
    closed: AtomicBool,
}

/// Actual private source spans, paid by the imported original before use.
pub(super) fn working_layouts() -> [(&'static str, Layout, usize); 11] {
    [
        ("dial-controller", Layout::new::<Dialer<'static>>(), 0),
        (
            "dial-exchange",
            Layout::new::<ExchangeWork>(),
            FRAME_BYTES + ANCILLARY_BYTES,
        ),
        ("dial-receive-header", Layout::new::<libc::msghdr>(), 0),
        ("dial-receive-iovec", Layout::new::<libc::iovec>(), 0),
        ("dial-receive-result", Layout::new::<Received>(), 0),
        ("dial-peek-shape", Layout::new::<Option<(usize, bool)>>(), 0),
        ("dial-control-header", Layout::new::<libc::cmsghdr>(), 0),
        ("dial-received-rights", Layout::new::<KnownRights>(), 0),
        ("dial-request", Layout::new::<Request>(), 0),
        ("dial-reply", Layout::new::<Reply>(), 0),
        ("dial-granted-socket", Layout::new::<Granted<'static>>(), 0),
    ]
}

impl<'a> Dialer<'a> {
    pub(super) fn new(
        private: &'a UnixStream,
        control: &'a Control<'a>,
        binding: [u8; 32],
    ) -> Result<Self> {
        if binding == [0; 32] {
            return Err(Failure::Protocol);
        }
        Ok(Self {
            private,
            control,
            binding,
            sequence: Cell::new(0),
            active: Cell::new(None),
            fault: Cell::new(false),
            closed: AtomicBool::new(false),
        })
    }

    pub(super) fn connect(
        &self,
        phase: Phase,
        ordinal: u8,
        peer: SocketAddr,
        until: Instant,
    ) -> Result<Granted<'_>> {
        let (stream, _) = self.receive(phase, ordinal, peer, until)?;
        let stream = TcpStream::from_std(stream).map_err(|_| {
            self.fault.set(true);
            Failure::Unavailable
        })?;
        Ok(Granted {
            stream: Some(stream),
            closed: &self.closed,
        })
    }

    fn receive(
        &self,
        phase: Phase,
        ordinal: u8,
        peer: SocketAddr,
        until: Instant,
    ) -> Result<(std::net::TcpStream, [u32; 2])> {
        if self.active.get().is_some() {
            return Err(Failure::Protocol);
        }
        let payload = phase != Phase::FinalNameNode;
        let (reply, right) = self.exchange(Command::Dial { phase, ordinal }, until, payload)?;
        match (reply.outcome, right) {
            (Outcome::Connected, Some(right)) => {
                let (stream, capacities) =
                    validate(right, peer).inspect_err(|_| self.fault.set(true))?;
                self.closed.store(false, Ordering::Release);
                self.active.set(Some((reply.sequence, payload)));
                Ok((stream, capacities))
            }
            (Outcome::Refused, None) => Err(Failure::Unavailable),
            _ => {
                self.fault.set(true);
                Err(Failure::Protocol)
            }
        }
    }

    #[cfg(all(target_os = "macos", feature = "hdfs-reader-test-barriers"))]
    pub(super) fn probe(
        &self,
        phase: Phase,
        ordinal: u8,
        peer: SocketAddr,
        until: Instant,
        inspect: impl FnOnce(&std::net::TcpStream),
    ) -> Result<([u32; 2], bool)> {
        let (stream, capacities) = self.receive(phase, ordinal, peer, until)?;
        // Borrow the actual connected right for the fixed probe. The borrower
        // cannot take custody; this same owner closes before Retire.
        inspect(&stream);
        let closed = close_socket(stream);
        self.closed.store(closed, Ordering::Release);
        if !closed {
            self.fault.set(true);
            return Err(Failure::Internal);
        }
        self.retire(until)?;
        Ok((capacities, closed))
    }

    /// Call only after the entire synchronous protocol owner has returned.
    pub(super) fn retire(&self, until: Instant) -> Result<()> {
        if self.fault.get() {
            return Err(Failure::Protocol);
        }
        let Some((attempt, payload)) = self.active.get() else {
            return Ok(());
        };
        if !self.closed.load(Ordering::Acquire) {
            self.fault.set(true);
            return Err(Failure::Internal);
        }
        let (reply, right) = self.exchange(Command::Retire { attempt }, until, payload)?;
        if reply.outcome != Outcome::Retired || right.is_some() {
            self.fault.set(true);
            return Err(Failure::Protocol);
        }
        self.active.set(None);
        Ok(())
    }

    fn checkpoint(&self, until: Instant) -> Result<()> {
        self.control.check()?;
        if Instant::now() >= until {
            return Err(Failure::Expired);
        }
        Ok(())
    }

    fn exchange(
        &self,
        command: Command,
        until: Instant,
        payload: bool,
    ) -> Result<(Reply, Option<OwnedFd>)> {
        if self.fault.get() {
            return Err(Failure::Protocol);
        }
        self.checkpoint(until)?;
        self.control
            .partition
            .admit_dial_ipc(2 * FRAME_BYTES, payload)?;
        let sequence = self
            .sequence
            .get()
            .checked_add(1)
            .ok_or(Failure::Protocol)?;
        let request = Request {
            sequence,
            binding: self.binding,
            command,
        };
        let mut work = ExchangeWork {
            frame: [0; FRAME_BYTES],
            ancillary: Ancillary::new(),
            wait: [
                libc::pollfd {
                    fd: self.private.as_raw_fd(),
                    events: 0,
                    revents: 0,
                },
                libc::pollfd {
                    fd: self.control.host_fd,
                    events: libc::POLLIN,
                    revents: 0,
                },
            ],
            right: None,
        };
        request
            .encode(&mut work.frame)
            .map_err(|_| Failure::Protocol)?;
        self.sequence.set(sequence);
        // The sequence is burned before IO. Any failure through reply
        // validation seals this endpoint, even if the right has not arrived.
        self.fault.set(true);
        self.send(&mut work, until)?;
        self.recv(&mut work, until, matches!(command, Command::Dial { .. }))?;
        let reply = Reply::decode(&work.frame).map_err(|_| Failure::Protocol)?;
        if reply.sequence != sequence || reply.binding != self.binding {
            return Err(Failure::Protocol);
        }
        self.checkpoint(until)?;
        self.fault.set(false);
        Ok((reply, work.right.take()))
    }

    fn wait(&self, work: &mut ExchangeWork, events: libc::c_short, until: Instant) -> Result<()> {
        self.checkpoint(until)?;
        work.wait[0].events = events;
        let remaining = until.saturating_duration_since(Instant::now());
        let millis = remaining.as_nanos().div_ceil(1_000_000).clamp(1, 20) as i32;
        // SAFETY: both descriptors are borrowed throughout this initialized,
        // bounded two-FD poll. Neither descriptor is consumed by poll.
        let result = unsafe { libc::poll(work.wait.as_mut_ptr(), 2, millis) };
        if result < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return Err(Failure::Unavailable);
        }
        self.checkpoint(until)
    }

    fn send(&self, work: &mut ExchangeWork, until: Instant) -> Result<()> {
        let mut offset = 0;
        let mut private = self.private;
        while offset < FRAME_BYTES {
            self.checkpoint(until)?;
            match private.write(&work.frame[offset..]) {
                Ok(0) => return Err(Failure::Unavailable),
                Ok(n) => {
                    self.control.partition.record_ipc_actual(n, true);
                    offset += n;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    self.wait(work, libc::POLLOUT, until)?;
                }
                Err(_) => return Err(Failure::Unavailable),
            }
        }
        Ok(())
    }

    fn recv(&self, work: &mut ExchangeWork, until: Instant, dial: bool) -> Result<()> {
        let mut offset = 0;
        while offset < FRAME_BYTES {
            self.checkpoint(until)?;
            let may_receive_right = dial && offset == 0 && work.right.is_none();
            let fd = self.private.as_raw_fd();
            let destination = &mut work.frame[offset..];
            #[cfg(target_os = "macos")]
            let (extent, expected_right) =
                match peek_right(fd, destination, &mut work.ancillary, may_receive_right)? {
                    Some(observed) => observed,
                    None => {
                        self.wait(work, libc::POLLIN, until)?;
                        continue;
                    }
                };
            #[cfg(not(target_os = "macos"))]
            let extent = destination.len();
            // Only the sole Reader actor reads FD 205. On macOS consume no
            // more than the successfully inspected prefix, even if later
            // bytes have since arrived.
            let received =
                match receive_once(fd, &mut destination[..extent], &mut work.ancillary.bytes, 0) {
                    Ok(received) => received,
                    Err(error) if retryable(&error) => {
                        self.wait(work, libc::POLLIN, until)?;
                        continue;
                    }
                    Err(_) => return Err(Failure::Unavailable),
                };
            let control_truncated = received.flags & libc::MSG_CTRUNC != 0;
            // SAFETY: recvmsg succeeded and initialized the reported control
            // extent. The decoder bounds it before reading any header.
            let (rights, valid) = unsafe {
                work.ancillary
                    .collect(received.control, control_truncated, work.right.as_ref())
            };
            if received.bytes > extent {
                return Err(Failure::Protocol);
            }
            self.control
                .partition
                .record_ipc_actual(received.bytes, false);
            if !valid || received.flags & libc::MSG_TRUNC != 0 {
                return Err(Failure::Protocol); // known rights drop here
            }
            if received.bytes == 0 {
                return Err(Failure::Unavailable);
            }
            let right = rights.take_single()?;
            #[cfg(target_os = "macos")]
            if right.is_some() != expected_right {
                return Err(Failure::Protocol);
            }
            if let Some(right) = right {
                if !may_receive_right {
                    return Err(Failure::Protocol);
                }
                work.right = Some(right);
            }
            offset += received.bytes;
        }
        Ok(())
    }
}

fn validate(fd: OwnedFd, peer: SocketAddr) -> Result<(std::net::TcpStream, [u32; 2])> {
    let descriptor = fd.as_raw_fd();
    // SAFETY: the FD is uniquely held throughout; fcntl only reads/writes
    // flags. SCM_RIGHTS need not preserve the sender's descriptor-local flag.
    let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFD) };
    if flags < 0
        || unsafe { libc::fcntl(descriptor, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0
        || !matches!(unsafe { libc::fcntl(descriptor, libc::F_GETFD) }, n if n >= 0 && n & libc::FD_CLOEXEC != 0)
        || !matches!(unsafe { libc::fcntl(descriptor, libc::F_GETFL) }, n if n >= 0 && n & libc::O_NONBLOCK != 0)
        || socket_option(descriptor, libc::SOL_SOCKET, libc::SO_TYPE)? != libc::SOCK_STREAM
    {
        return Err(Failure::Protocol);
    }
    // This option is defined on TCP. Require it before interpreting the
    // descriptor as TCP and the connected peer as an IP socket address.
    socket_option(descriptor, libc::IPPROTO_TCP, libc::TCP_NODELAY)?;
    let capacities = [libc::SO_RCVBUF, libc::SO_SNDBUF].map(|option| {
        let bytes = socket_option(descriptor, libc::SOL_SOCKET, option)?;
        u32::try_from(bytes)
            .ok()
            .filter(|bytes| (1..=SOCKET_DIRECTION_BYTES).contains(bytes))
            .ok_or(Failure::Limit)
    });
    let [rx, tx] = capacities;
    let stream = std::net::TcpStream::from(fd);
    if stream.peer_addr().map_err(|_| Failure::Protocol)? != peer {
        return Err(Failure::Protocol);
    }
    Ok((stream, [rx?, tx?]))
}

fn socket_option(fd: i32, level: i32, option: i32) -> Result<i32> {
    let mut value = 0i32;
    let mut size = std::mem::size_of_val(&value) as libc::socklen_t;
    // SAFETY: exact initialized integer output and a valid size pointer.
    if unsafe {
        libc::getsockopt(
            fd,
            level,
            option,
            (&mut value as *mut i32).cast(),
            &mut size,
        )
    } != 0
        || size as usize != std::mem::size_of_val(&value)
    {
        return Err(Failure::Protocol);
    }
    Ok(value)
}

fn close_socket(stream: std::net::TcpStream) -> bool {
    let fd = stream.into_raw_fd();
    // SAFETY: only this consumed stream owns the FD. An ambiguous close never
    // retries the descriptor number or supplies the Host a retirement fact.
    unsafe { libc::close(fd) == 0 }
}

pub(super) struct Granted<'a> {
    stream: Option<TcpStream>,
    closed: &'a AtomicBool,
}
impl Granted<'_> {
    fn release(&mut self, shutdown: bool) -> bool {
        let Some(stream) = self.stream.take() else {
            return false;
        };
        let Ok(stream) = stream.into_std() else {
            return false;
        };
        let shutdown = shutdown && stream.shutdown(Shutdown::Both).is_ok();
        self.closed.store(close_socket(stream), Ordering::Release);
        shutdown
    }
}
impl Drop for Granted<'_> {
    fn drop(&mut self) {
        self.release(false);
    }
}
impl super::nn::ConnectedTcp for Granted<'_> {
    fn stream(&self) -> &TcpStream {
        self.stream.as_ref().expect("actual granted stream")
    }
    fn stream_mut(&mut self) -> &mut TcpStream {
        self.stream.as_mut().expect("actual granted stream")
    }
    fn close(mut self) -> bool {
        self.release(true)
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
    use std::{
        fs::File,
        io::IoSlice,
        mem::MaybeUninit,
        os::fd::{AsFd, BorrowedFd},
    };

    fn send_rights(lane: &UnixStream, rights: &[BorrowedFd<'_>]) {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(2))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        assert!(control.push(SendAncillaryMessage::ScmRights(rights)));
        assert_eq!(
            sendmsg(
                lane,
                &[IoSlice::new(b"reply")],
                &mut control,
                SendFlags::empty()
            )
            .unwrap(),
            5
        );
    }

    #[test]
    fn darwin_preflight_accepts_one_right_then_consumes_only_its_prefix() {
        let (receiver, sender) = UnixStream::pair().unwrap();
        let file = File::open("/dev/null").unwrap();
        send_rights(&sender, &[file.as_fd()]);
        let mut data = [0; FRAME_BYTES];
        let mut ancillary = Ancillary::new();
        let (extent, expected_right) =
            peek_right(receiver.as_raw_fd(), &mut data, &mut ancillary, true)
                .unwrap()
                .unwrap();
        assert_eq!((extent, expected_right), (5, true));
        let received = receive_once(
            receiver.as_raw_fd(),
            &mut data[..extent],
            &mut ancillary.bytes,
            0,
        )
        .unwrap();
        assert_eq!(received.bytes, extent);
        assert_eq!(&data[..extent], b"reply");
        assert_eq!(received.flags & (libc::MSG_CTRUNC | libc::MSG_TRUNC), 0);
        // SAFETY: these lengths came from the real consume immediately above.
        let (rights, valid) = unsafe { ancillary.collect(received.control, false, None) };
        assert!(valid);
        assert!(rights.take_single().unwrap().is_some());
    }

    #[test]
    fn darwin_preflight_refuses_two_ordinary_rights_without_consuming() {
        let (receiver, sender) = UnixStream::pair().unwrap();
        let first = File::open("/dev/null").unwrap();
        let second = File::open("/dev/null").unwrap();
        send_rights(&sender, &[first.as_fd(), second.as_fd()]);
        let mut data = [0; FRAME_BYTES];
        let mut ancillary = Ancillary::new();
        assert!(matches!(
            peek_right(receiver.as_raw_fd(), &mut data, &mut ancillary, true),
            Err(Failure::Protocol)
        ));
        assert_eq!(&data[..5], b"reply");
        // Peek preserves the same original queue entry. The paired socket
        // owners dispose it without importing any of its rights.
        assert!(matches!(
            peek_right(receiver.as_raw_fd(), &mut data, &mut ancillary, true),
            Err(Failure::Protocol)
        ));
    }
}
