//! Optional engine-free diagnostics. No business transport or Worker authority.
pub mod failure_log;
pub mod worker_memory;

pub use prisena_format_plugin_contract::worker_diagnostics::{
    Edge, Kind, MAX_LEASE_MS, MAX_PACKET, MAX_RECORDS, Packet, Record, Stage,
};
use std::collections::VecDeque;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
#[cfg(test)]
use std::time::Instant;
const BUFFER_BYTES: libc::c_int = 32 * 1024;
const QUEUE_RECORDS: usize = 2048;
const PACKETS_PER_SECOND: u64 = 1000;
/// Records waiting for the diagnostic thread, the only thread that sends them.
const PENDING_RECORDS: usize = 1024;
/// Record packets the diagnostic thread sends in one turn.
const PACKETS_PER_TURN: usize = 8;
const PROBE_RETRY_NS: u64 = 10_000_000;
const PROBE_DELIVERY_NS: u64 = 1_000_000_000;

/// The OS monotonic clock is shared across native processes. Its absolute
/// value is private; the Host requires a round-trip proof and exports offsets.
pub fn monotonic_ns() -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) } != 0 {
        return 0;
    }
    (t.tv_sec as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(t.tv_nsec as u64)
}

pub fn configure(socket: &UnixDatagram) -> io::Result<()> {
    socket.set_nonblocking(true)?;
    for option in [libc::SO_SNDBUF, libc::SO_RCVBUF] {
        let r = unsafe {
            libc::setsockopt(
                socket.as_raw_fd(),
                libc::SOL_SOCKET,
                option,
                (&BUFFER_BYTES as *const libc::c_int).cast(),
                std::mem::size_of_val(&BUFFER_BYTES) as libc::socklen_t,
            )
        };
        if r != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
pub fn pair() -> io::Result<(UnixDatagram, UnixDatagram)> {
    let (a, b) = UnixDatagram::pair()?;
    configure(&a)?;
    configure(&b)?;
    Ok((a, b))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Delivery {
    Sent,
    /// Nothing was written: the peer's buffer or the packet budget is full.
    Full,
    Failed,
}

/// Exactly one nonblocking syscall; there is no retry or wait for capacity.
fn deliver(socket: &UnixDatagram, packet: &Packet) -> Delivery {
    let mut bytes = [0; MAX_PACKET];
    let Ok(n) = packet.encode(&mut bytes) else {
        return Delivery::Failed;
    };
    match socket.send(&bytes[..n]) {
        Ok(sent) if sent == n => Delivery::Sent,
        Err(error)
            if error.kind() == io::ErrorKind::WouldBlock
                || error.raw_os_error() == Some(libc::ENOBUFS) =>
        {
            Delivery::Full
        }
        _ => Delivery::Failed,
    }
}

fn try_send(socket: &UnixDatagram, packet: &Packet) -> bool {
    deliver(socket, packet) == Delivery::Sent
}

/// Ancillary space accepts up to the kernel's maximum rights packet. Every
/// delivered descriptor is closed even when MSG_CTRUNC or MSG_TRUNC is set.
fn receive(socket: &UnixDatagram) -> io::Result<Packet> {
    receive_with_control(socket, 2048)
}
fn receive_with_control(socket: &UnixDatagram, control_capacity: usize) -> io::Result<Packet> {
    if control_capacity < unsafe { libc::CMSG_LEN(0) } as usize {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "diagnostic ancillary capacity",
        ));
    }
    let mut bytes = [0; MAX_PACKET];
    // usize alignment is required for cmsghdr; fixed, no caller allocation.
    let mut ancillary = [0_usize; 256];
    let mut iov = libc::iovec {
        iov_base: bytes.as_mut_ptr().cast(),
        iov_len: bytes.len(),
    };
    let mut message: libc::msghdr = unsafe { std::mem::zeroed() };
    message.msg_iov = &mut iov;
    message.msg_iovlen = 1;
    message.msg_control = ancillary.as_mut_ptr().cast();
    message.msg_controllen = control_capacity.min(std::mem::size_of_val(&ancillary)) as _;
    // XNU externalizes all rights BEFORE truncating control copyout.
    // Its MSG_PEEK path exposes ancillary headers with sanitized rights and
    // installs no descriptors. Reject that packet, then retire the socket,
    // releasing the entire queued rights message in the kernel.
    #[cfg(target_vendor = "apple")]
    let flags = libc::MSG_DONTWAIT | libc::MSG_PEEK;
    #[cfg(not(target_vendor = "apple"))]
    let flags = libc::MSG_DONTWAIT;
    let n = unsafe { libc::recvmsg(socket.as_raw_fd(), &mut message, flags) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut any_ancillary = false;
    unsafe {
        let mut header = libc::CMSG_FIRSTHDR(&message);
        let base = ancillary.as_ptr() as usize;
        let end = base
            + (message.msg_controllen as usize)
                .min(control_capacity)
                .min(std::mem::size_of_val(&ancillary));
        while !header.is_null()
            && (header as usize) >= base
            && (header as usize) + std::mem::size_of::<libc::cmsghdr>() <= end
        {
            any_ancillary = true;
            #[cfg(not(target_vendor = "apple"))]
            if (*header).cmsg_level == libc::SOL_SOCKET && (*header).cmsg_type == libc::SCM_RIGHTS {
                let data_at = libc::CMSG_DATA(header) as usize;
                let length = ((*header).cmsg_len as usize)
                    .saturating_sub(libc::CMSG_LEN(0) as usize)
                    .min(end.saturating_sub(data_at));
                let data = libc::CMSG_DATA(header).cast::<libc::c_int>();
                for i in 0..length / std::mem::size_of::<libc::c_int>() {
                    libc::close(data.add(i).read_unaligned());
                }
            }
            if (*header).cmsg_len < libc::CMSG_LEN(0) as _ {
                break;
            }
            header = libc::CMSG_NXTHDR(&message, header);
        }
    }
    if any_ancillary
        || message.msg_flags & (libc::MSG_TRUNC | libc::MSG_CTRUNC) != 0
        || n as usize > MAX_PACKET
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "diagnostic packet",
        ));
    }
    #[cfg(target_vendor = "apple")]
    {
        // The dedicated receiver is the only consumer; the peeked head cannot
        // be replaced by an appended datagram. This is a single try-receive.
        let consumed = socket.recv(&mut bytes)?;
        if consumed != n as usize {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "diagnostic head",
            ));
        }
    }
    Packet::decode(&bytes[..n as usize])
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "diagnostic packet"))
}

struct Shared {
    socket: Mutex<Option<UnixDatagram>>,
    open: AtomicBool,
    generation: AtomicU64,
    sequence: AtomicU64,
    // Upper bits are a non-reused local incarnation; lower bits are the
    // saturating record count. A stale producer cannot charge a new generation.
    dropped: AtomicU64,
    deadline: AtomicU64,
    clocks: AtomicU64,
    received: AtomicU64,
    send_lock: Mutex<()>,
    next_scope: AtomicU64,
    send_rate: Mutex<(u64, u32)>,
    // Producers enqueue without a lock and never wait; only the diagnostic
    // thread takes records out and sends them, so no producer can collide
    // with a send. A full queue is the only source of producer loss.
    pending: SyncSender<(u64, Record)>,
    queued: Mutex<Receiver<(u64, Record)>>,
    probes: Mutex<VecDeque<(u64, u64)>>,
}
impl Shared {
    fn loss(&self, generation: u64, count: u32) {
        let mut previous = self.dropped.load(Ordering::Acquire);
        let incarnation = previous >> 32;
        for _ in 0..32 {
            if generation == 0
                || self.generation.load(Ordering::Acquire) != generation
                || previous >> 32 != incarnation
            {
                return;
            }
            let next =
                (previous & !(u32::MAX as u64)) | (previous as u32).saturating_add(count) as u64;
            match self.dropped.compare_exchange_weak(
                previous,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return,
                Err(actual) => previous = actual,
            }
        }
        // Exhaustion is diagnostic unavailability, never a wait under a Job lock.
        self.open.store(false, Ordering::Release);
    }
    fn take_loss(&self, generation: u64) -> u32 {
        let previous = self.dropped.load(Ordering::Acquire);
        if self.generation.load(Ordering::Acquire) != generation {
            return 0;
        }
        self.dropped
            .compare_exchange(
                previous,
                previous & !(u32::MAX as u64),
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map_or(0, |n| n as u32)
    }
    fn publish_generation(&self, generation: u64) {
        if self.generation.load(Ordering::Acquire) == generation {
            return;
        }
        self.generation.store(0, Ordering::Release);
        let incarnation = (self.dropped.load(Ordering::Acquire) >> 32).saturating_add(1);
        if incarnation > u32::MAX as u64 {
            self.open.store(false, Ordering::Release);
            return;
        }
        self.dropped.store(incarnation << 32, Ordering::Release);
        self.generation.store(generation, Ordering::Release);
    }

    fn clock(&self) -> u64 {
        if !self.open.load(Ordering::Acquire) {
            return 0;
        }
        self.clocks.fetch_add(1, Ordering::Relaxed);
        monotonic_ns()
    }
    fn send(&self, kind: Kind, generation: u64, lease_ms: u32, records: Vec<Record>) -> bool {
        if !self.open.load(Ordering::Acquire) {
            return false;
        }
        let lost = if kind == Kind::Records {
            records.len() as u32
        } else {
            0
        };
        let Ok(_send) = self.send_lock.try_lock() else {
            self.loss(generation, lost);
            return false;
        };
        if kind == Kind::Records {
            if self.generation.load(Ordering::Acquire) != generation {
                return false;
            }
            let tick = records.last().map_or(0, |r| r.tick);
            let allowed = self.send_rate.try_lock().is_ok_and(|mut rate| {
                if tick.saturating_sub(rate.0) >= 1_000_000_000 {
                    *rate = (tick, 0);
                }
                if rate.1 >= 500 {
                    false
                } else {
                    rate.1 += 1;
                    true
                }
            });
            if !allowed {
                self.loss(generation, lost);
                return false;
            }
        }
        let sequence = self
            .sequence
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        if sequence == u64::MAX {
            self.open.store(false, Ordering::Release);
            return false;
        }
        let dropped = if kind == Kind::Records {
            self.take_loss(generation)
        } else {
            0
        };
        let p = Packet {
            kind,
            generation,
            sequence,
            dropped,
            lease_ms,
            records,
        };
        let sent = self
            .socket
            .try_lock()
            .ok()
            .and_then(|s| s.as_ref().map(|s| try_send(s, &p)))
            .unwrap_or(false);
        if sent {
            true
        } else {
            self.loss(generation, dropped.saturating_add(lost));
            false
        }
    }
    /// Never waits and never touches the socket. An invalid record (such as one
    /// timestamped after closure) is its own loss and never spoils a batch.
    fn enqueue(&self, generation: u64, record: Record) {
        if !record.valid(Kind::Records) || self.pending.try_send((generation, record)).is_err() {
            self.loss(generation, 1);
        }
    }
    /// At most one packet of `generation`'s records, oldest first; queued
    /// records of any other generation are discarded.
    fn take_queued(&self, generation: u64) -> Vec<Record> {
        let Ok(queued) = self.queued.lock() else {
            return vec![];
        };
        let mut records = Vec::new();
        while records.len() < MAX_RECORDS {
            match queued.try_recv() {
                Ok((g, record)) if g == generation => records.push(record),
                Ok(_) => {}
                Err(_) => break,
            }
        }
        records
    }
    fn discard_queued(&self) {
        if let Ok(queued) = self.queued.lock() {
            while queued.try_recv().is_ok() {}
        }
    }
    /// The diagnostic thread's send of one record batch. A full peer buffer or
    /// an exhausted packet budget writes nothing and loses nothing: the caller
    /// keeps the batch for its next turn.
    fn send_records(&self, generation: u64, records: &[Record]) -> Delivery {
        if !self.open.load(Ordering::Acquire)
            || self.generation.load(Ordering::Acquire) != generation
        {
            return Delivery::Failed;
        }
        let now = monotonic_ns();
        let allowed = self.send_rate.lock().is_ok_and(|mut rate| {
            if now.saturating_sub(rate.0) >= 1_000_000_000 {
                *rate = (now, 0);
            }
            if rate.1 >= 500 {
                false
            } else {
                rate.1 += 1;
                true
            }
        });
        if !allowed {
            return Delivery::Full;
        }
        let Ok(_send) = self.send_lock.lock() else {
            return Delivery::Failed;
        };
        let sequence = self
            .sequence
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        if sequence == u64::MAX {
            self.open.store(false, Ordering::Release);
            return Delivery::Failed;
        }
        let dropped = self.take_loss(generation);
        let packet = Packet {
            kind: Kind::Records,
            generation,
            sequence,
            dropped,
            lease_ms: 0,
            records: records.to_vec(),
        };
        let delivery = self
            .socket
            .lock()
            .ok()
            .and_then(|s| s.as_ref().map(|s| deliver(s, &packet)))
            .unwrap_or(Delivery::Failed);
        match delivery {
            Delivery::Sent => {}
            // The loss count rides on the next packet instead.
            Delivery::Full => self.loss(generation, dropped),
            Delivery::Failed => self.loss(
                generation,
                dropped.saturating_add(u32::try_from(records.len()).unwrap_or(u32::MAX)),
            ),
        }
        delivery
    }
    fn close(&self) {
        self.generation.store(0, Ordering::Release);
        self.open.store(false, Ordering::Release);
        if let Ok(mut s) = self.socket.lock() {
            s.take();
        }
    }
    fn receive(&self) -> io::Result<Packet> {
        let socket = self
            .socket
            .lock()
            .map_err(|_| io::Error::other("diagnostic closed"))?;
        let socket = socket
            .as_ref()
            .ok_or_else(|| io::Error::other("diagnostic closed"))?;
        if !self.open.load(Ordering::Acquire) {
            return Err(io::Error::other("diagnostic closed"));
        }
        receive(socket)
    }
    fn fd(&self) -> i32 {
        self.socket
            .lock()
            .ok()
            .and_then(|s| s.as_ref().map(AsRawFd::as_raw_fd))
            .unwrap_or(-1)
    }
}

/// Cloneable sampling handle. Off checks atomics before reading a new clock.
#[derive(Clone)]
pub struct Sampler(Arc<Shared>);
impl Sampler {
    pub fn generation(&self) -> u64 {
        if !self.0.open.load(Ordering::Acquire) {
            return 0;
        }
        let generation = self.0.generation.load(Ordering::Acquire);
        if generation == 0 {
            return 0;
        }
        if self.0.clock() > self.0.deadline.load(Ordering::Acquire) {
            return 0;
        }
        generation
    }
    /// Timestamp now and enqueue: no lock, socket or wake I/O, so it is safe
    /// under business locks. The diagnostic thread sends within its next turn.
    pub fn record(&self, generation: u64, mut record: Record) {
        if generation == 0 || self.generation() != generation {
            return;
        }
        record.tick = self.0.clock();
        self.0.enqueue(generation, record);
    }
    /// A Begin for a scheduler/accounting decision point under business locks.
    pub fn deferred_scope_begin(
        &self,
        job: u64,
        stage: Stage,
        partial: bool,
    ) -> Option<(u64, u64)> {
        let generation = self.generation();
        if generation == 0 {
            return None;
        }
        let scope = self
            .0
            .next_scope
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        self.defer_record(
            generation,
            Record {
                job,
                scope,
                tick: 0,
                value: 0,
                auxiliary: 0,
                stage,
                edge: Edge::Begin,
                flags: u8::from(partial),
            },
        );
        Some((generation, scope))
    }
    /// The same enqueue as `record`, named for call sites under business locks.
    pub fn defer_record(&self, generation: u64, record: Record) {
        self.record(generation, record);
    }
    pub fn bootstrap_span(&self, stage: Stage, start: u64, end: u64) {
        let generation = self.generation();
        if generation == 0 || start == 0 || end < start {
            return;
        }
        let scope = self
            .0
            .next_scope
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        self.record_at(
            generation,
            Record {
                job: 0,
                scope,
                tick: start,
                value: 0,
                auxiliary: 0,
                stage,
                edge: Edge::Begin,
                flags: 0,
            },
        );
        self.record_at(
            generation,
            Record {
                job: 0,
                scope,
                tick: end,
                value: 0,
                auxiliary: 0,
                stage,
                edge: Edge::End,
                flags: 0,
            },
        );
    }
    pub fn record_at(&self, generation: u64, record: Record) {
        if generation != 0 && self.generation() == generation {
            self.0.enqueue(generation, record);
        }
    }
    pub fn end_without_begin(&self, job: u64, stage: Stage) {
        let generation = self.generation();
        if generation == 0 {
            return;
        }
        let scope = self
            .0
            .next_scope
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        self.record(
            generation,
            Record {
                job,
                scope,
                tick: 0,
                value: 0,
                auxiliary: 0,
                stage,
                edge: Edge::End,
                flags: 1,
            },
        );
    }
    pub fn scope(&self, job: u64, stage: Stage) -> Option<Scope> {
        let generation = self.generation();
        if generation == 0 {
            return None;
        }
        let scope = self
            .0
            .next_scope
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        self.record(
            generation,
            Record {
                job,
                scope,
                tick: 0,
                value: 0,
                auxiliary: 0,
                stage,
                edge: Edge::Begin,
                flags: 0,
            },
        );
        Some(Scope {
            sampler: self.clone(),
            generation,
            job,
            scope,
            stage,
            finished: false,
        })
    }
}
pub struct Scope {
    sampler: Sampler,
    generation: u64,
    job: u64,
    scope: u64,
    stage: Stage,
    finished: bool,
}
impl Scope {
    /// Terminal commit occurs under the runtime state lock; like every record,
    /// this only enqueues and the diagnostic thread owns the socket work.
    pub fn defer_finish(mut self, failed: bool, canceled: bool, incomplete: bool) {
        use prisena_format_plugin_contract::worker_diagnostics::{CANCELED, FAILED};
        self.sampler.defer_record(
            self.generation,
            Record {
                job: self.job,
                scope: self.scope,
                tick: 0,
                value: 0,
                auxiliary: 0,
                stage: self.stage,
                edge: Edge::End,
                flags: if canceled {
                    1 | CANCELED
                } else if failed {
                    1 | FAILED
                } else {
                    u8::from(incomplete)
                },
            },
        );
        self.finished = true;
    }
    pub fn is_current(&self) -> bool {
        self.generation != 0 && self.sampler.generation() == self.generation
    }
    pub fn finish(mut self, partial: bool) {
        self.sampler.record(
            self.generation,
            Record {
                job: self.job,
                scope: self.scope,
                tick: 0,
                value: 0,
                auxiliary: 0,
                stage: self.stage,
                edge: Edge::End,
                flags: u8::from(partial),
            },
        );
        self.finished = true;
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        if !self.finished {
            self.sampler.record(
                self.generation,
                Record {
                    job: self.job,
                    scope: self.scope,
                    tick: 0,
                    value: 0,
                    auxiliary: 0,
                    stage: self.stage,
                    edge: Edge::End,
                    flags: 1,
                },
            );
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Counters {
    pub clocks: u64,
    pub received: u64,
    pub dropped: u32,
    pub open: bool,
    pub parked: bool,
    pub queue_dropped: u64,
}
struct Control {
    desired: u64,
    revision: u64,
    applied: u64,
    quit: bool,
    queue: VecDeque<(Packet, u64)>,
    overflow: u64,
}
struct Wake {
    writer: UnixStream,
    control: Mutex<Control>,
    applied: Condvar,
    /// One coalesced Host request; only the receiver stamps and sends a probe.
    probe: AtomicU64,
    #[cfg(test)]
    parked_poll: AtomicBool,
}
/// Owns its dedicated receiver. Host Off polls only the wake stream. Worker
/// Off still receives closed Begin/Stop commands, without sampling clocks.
pub struct Endpoint {
    shared: Arc<Shared>,
    wake: Arc<Wake>,
    thread: Mutex<Option<JoinHandle<()>>>,
    host: bool,
}
impl Endpoint {
    /// Mark diagnostics unavailable with atomics only. Business callers never
    /// wait for socket disposal; the private receiver performs it on exit.
    pub fn unavailable(&self) {
        self.shared.generation.store(0, Ordering::Release);
        self.shared.open.store(false, Ordering::Release);
    }
    pub fn host(socket: UnixDatagram) -> io::Result<Arc<Self>> {
        Self::new(socket, true, 0)
    }
    pub fn worker(socket: UnixDatagram, bootstrap: u64) -> io::Result<Arc<Self>> {
        Self::new(socket, false, bootstrap)
    }
    fn new(socket: UnixDatagram, host: bool, bootstrap: u64) -> io::Result<Arc<Self>> {
        configure(&socket)?;
        let (reader, writer) = UnixStream::pair()?;
        reader.set_nonblocking(true)?;
        writer.set_nonblocking(true)?;
        let (pending, queued) = sync_channel(PENDING_RECORDS);
        let shared = Arc::new(Shared {
            socket: Mutex::new(Some(socket)),
            open: AtomicBool::new(true),
            generation: AtomicU64::new(bootstrap),
            sequence: AtomicU64::new(0),
            dropped: AtomicU64::new(1 << 32),
            deadline: AtomicU64::new(if bootstrap > 0 {
                monotonic_ns().saturating_add(MAX_LEASE_MS as u64 * 1_000_000)
            } else {
                0
            }),
            clocks: AtomicU64::new(0),
            received: AtomicU64::new(0),
            send_lock: Mutex::new(()),
            next_scope: AtomicU64::new(0),
            send_rate: Mutex::new((0, 0)),
            pending,
            queued: Mutex::new(queued),
            probes: Mutex::new(VecDeque::new()),
        });
        let wake = Arc::new(Wake {
            writer,
            control: Mutex::new(Control {
                desired: 0,
                revision: 0,
                applied: 0,
                quit: false,
                queue: VecDeque::new(),
                overflow: 0,
            }),
            applied: Condvar::new(),
            probe: AtomicU64::new(0),
            #[cfg(test)]
            parked_poll: AtomicBool::new(false),
        });
        let a = shared.clone();
        let b = wake.clone();
        let thread = std::thread::Builder::new()
            .name(
                if host {
                    "prisena-diagnostic-host"
                } else {
                    "prisena-diagnostic-worker"
                }
                .into(),
            )
            .spawn(move || receiver(a, b, reader, host))?;
        Ok(Arc::new(Self {
            shared,
            wake,
            thread: Mutex::new(Some(thread)),
            host,
        }))
    }
    pub fn retire(&self) {
        self.shared.close();
        self.wake_receiver();
    }
    fn wake_receiver(&self) {
        let byte = [1u8];
        unsafe {
            libc::write(self.wake.writer.as_raw_fd(), byte.as_ptr().cast(), 1);
        }
    }
    /// Queue a generation-specific Stop before spawn; the child receives it
    /// after confinement. Registry subsequently sends the currently live Begin.
    pub fn stop_bootstrap(&self, generation: u64) {
        if generation != 0 {
            self.shared.send(Kind::Stop, generation, 0, vec![]);
        }
    }
    pub fn verify_clock_reply(&self, generation: u64, r: Record, received: u64) -> Option<u64> {
        let mut probes = self.shared.probes.lock().ok()?;
        let i = probes.iter().position(|p| *p == (generation, r.tick))?;
        probes.remove(i);
        (r.tick > 0
            && r.tick <= r.value
            && r.value <= r.auxiliary
            && r.auxiliary <= received
            && received - r.tick <= 1_000_000_000)
            .then_some(received.saturating_sub(r.tick))
    }
    pub fn sampler(&self) -> Sampler {
        Sampler(self.shared.clone())
    }
    /// Wait for the receiver to apply the new read set. Failure is diagnostic
    /// unavailable only. Begin clears old queued data before acknowledgement;
    /// a closed receiver refuses immediately, leaving its tail for Host drain.
    pub fn set_generation(&self, generation: u64) -> bool {
        if !self.host {
            return false;
        }
        if !self.shared.open.load(Ordering::Acquire) {
            self.retire();
            return false;
        }
        let Ok(mut c) = self.wake.control.lock() else {
            return false;
        };
        if !self.shared.open.load(Ordering::Acquire) {
            drop(c);
            self.retire();
            return false;
        }
        if c.desired == generation && c.applied == c.revision {
            return self.shared.open.load(Ordering::Acquire);
        }
        c.desired = generation;
        c.revision = c.revision.saturating_add(1);
        if generation != 0 {
            c.queue.clear();
        }
        let revision = c.revision;
        self.wake_receiver();
        let result = self
            .wake
            .applied
            .wait_timeout_while(c, Duration::from_secs(1), |c| {
                c.applied < revision && self.shared.open.load(Ordering::Acquire)
            });
        let applied = result.is_ok_and(|(c, _)| c.applied >= revision);
        if !applied {
            self.shared.close();
        }
        applied && self.shared.open.load(Ordering::Acquire)
    }
    pub fn drain(&self) -> Vec<Packet> {
        self.wake
            .control
            .lock()
            .map(|mut c| c.queue.drain(..).map(|(packet, _)| packet).collect())
            .unwrap_or_default()
    }
    pub fn drain_received(&self) -> Vec<(Packet, u64)> {
        self.wake
            .control
            .lock()
            .map(|mut c| c.queue.drain(..).collect())
            .unwrap_or_default()
    }
    pub fn counters(&self) -> Counters {
        let (parked, queue_dropped) = self
            .wake
            .control
            .lock()
            .map(|c| (c.desired == 0 && c.applied == c.revision, c.overflow))
            .unwrap_or((false, 0));
        Counters {
            clocks: self.shared.clocks.load(Ordering::Relaxed),
            received: self.shared.received.load(Ordering::Relaxed),
            dropped: if self.shared.generation.load(Ordering::Acquire) != 0 {
                self.shared.dropped.load(Ordering::Acquire) as u32
            } else {
                0
            },
            open: self.shared.open.load(Ordering::Acquire),
            parked,
            queue_dropped,
        }
    }
    /// Arm one coalesced probe without clock reads, locks or socket delivery on
    /// the caller. The receiver retries an unsent probe within one second.
    /// Success means accepted, not a delivered packet or a completed proof.
    pub fn probe(&self) -> bool {
        let generation = self.shared.generation.load(Ordering::Acquire);
        if !self.host || generation == 0 || !self.shared.open.load(Ordering::Acquire) {
            return false;
        }
        self.wake.probe.store(generation, Ordering::Release);
        self.wake_receiver();
        true
    }
}

struct PendingProbe {
    deadline: u64,
    next_attempt: u64,
}
impl PendingProbe {
    fn new(now: u64) -> Self {
        Self {
            deadline: now.saturating_add(PROBE_DELIVERY_NS),
            next_attempt: now,
        }
    }
    /// Finished after a successful delivery or expiry. No unanswered sent
    /// probe is retransmitted: its ticket stays eligible for a real reply.
    fn deliver(&mut self, shared: &Shared, generation: u64, now: u64) -> bool {
        if now == 0 || now >= self.deadline {
            return true;
        }
        if now < self.next_attempt {
            return false;
        }
        self.next_attempt = now.saturating_add(PROBE_RETRY_NS);
        let tick = shared.clock();
        if !shared.send(
            Kind::Probe,
            generation,
            0,
            vec![Record {
                job: 0,
                scope: 0,
                tick,
                value: 0,
                auxiliary: 0,
                stage: Stage::Lanes,
                edge: Edge::Summary,
                flags: 0,
            }],
        ) {
            return false;
        }
        // This thread cannot receive the reply before installing its ticket.
        // Failed sends never mint tickets or evict outstanding sent probes.
        if let Ok(mut probes) = shared.probes.lock() {
            if probes.len() >= 8 {
                probes.pop_front();
            }
            probes.push_back((generation, tick));
        } else {
            shared.close();
        }
        true
    }
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        if let Ok(mut c) = self.wake.control.lock() {
            c.quit = true;
        }
        let byte = [1u8];
        unsafe {
            libc::write(self.wake.writer.as_raw_fd(), byte.as_ptr().cast(), 1);
        }
        if let Ok(mut t) = self.thread.lock()
            && let Some(t) = t.take()
        {
            let _ = t.join();
        }
        self.shared.close();
    }
}
fn receiver(shared: Arc<Shared>, wake: Arc<Wake>, reader: UnixStream, host: bool) {
    let mut generation = if host {
        0
    } else {
        shared.generation.load(Ordering::Acquire)
    };
    let mut sequence = 0;
    let mut stopped_generation = 0;
    let mut period = 0;
    let mut packets = 0;
    let mut renewed = 0;
    let mut probe: Option<PendingProbe> = None;
    let mut carry: Option<(u64, Vec<Record>)> = None;
    loop {
        let Ok(mut c) = wake.control.lock() else {
            shared.close();
            break;
        };
        if c.quit || !shared.open.load(Ordering::Acquire) {
            break;
        }
        if host && c.revision != c.applied {
            let old = generation;
            generation = c.desired;
            probe = None;
            sequence = 0;
            if generation != 0 {
                c.queue.clear();
            }
            period = 0;
            packets = 0;
            shared.publish_generation(generation);
            if generation == 0 {
                if old != 0 {
                    shared.send(Kind::Stop, old, 0, vec![]);
                }
            } else {
                shared.send(Kind::Begin, generation, MAX_LEASE_MS, vec![]);
                renewed = shared.clock();
                shared.deadline.store(
                    renewed.saturating_add(MAX_LEASE_MS as u64 * 1_000_000),
                    Ordering::Release,
                );
            }
            c.applied = c.revision;
            wake.applied.notify_all();
        }
        let enabled = if host {
            generation != 0
        } else {
            shared.generation.load(Ordering::Acquire) != 0
        };
        drop(c);
        let requested = wake.probe.swap(0, Ordering::AcqRel);
        if enabled {
            let now = shared.clock();
            if host && requested == generation && probe.is_none() {
                probe = Some(PendingProbe::new(now));
            }
            if let Some(pending) = &mut probe
                && pending.deliver(&shared, generation, now)
            {
                probe = None;
            }
            if host && now.saturating_sub(renewed) >= 10_000_000_000 {
                renewed = now;
                shared.deadline.store(
                    now.saturating_add(MAX_LEASE_MS as u64 * 1_000_000),
                    Ordering::Release,
                );
                shared.send(Kind::Begin, generation, MAX_LEASE_MS, vec![]);
            } else if !host && now > shared.deadline.load(Ordering::Acquire) {
                shared.generation.store(0, Ordering::Release);
            }
        }
        if !host && enabled {
            let current = shared.generation.load(Ordering::Acquire);
            flush_records(&shared, current, &mut carry);
        }
        let mut fds = [
            libc::pollfd {
                fd: reader.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: if !host || enabled { shared.fd() } else { -1 },
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        #[cfg(test)]
        wake.parked_poll.store(!enabled, Ordering::Release);
        let result = unsafe {
            libc::poll(
                fds.as_mut_ptr(),
                2,
                if enabled {
                    if host && probe.is_none() { 1000 } else { 10 }
                } else {
                    -1
                },
            )
        };
        #[cfg(test)]
        wake.parked_poll.store(false, Ordering::Release);
        if result < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            shared.close();
            break;
        }
        if fds[0].revents != 0 {
            let mut b = [0u8; 64];
            unsafe {
                libc::read(reader.as_raw_fd(), b.as_mut_ptr().cast(), b.len());
            }
            continue;
        }
        if result == 0 {
            continue;
        }
        if fds[1].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            shared.close();
            break;
        }
        if !shared.open.load(Ordering::Acquire) {
            break;
        }
        let packet = match shared.receive() {
            Ok(p) => p,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            Err(_) => {
                shared.close();
                break;
            }
        };
        shared.received.fetch_add(1, Ordering::Relaxed);
        let now = shared.clock();
        if now.saturating_sub(period) >= 1_000_000_000 {
            period = now;
            packets = 0;
        }
        packets += 1;
        if packets > PACKETS_PER_SECOND {
            shared.close();
            break;
        }
        if host {
            if !matches!(packet.kind, Kind::Ready | Kind::Records | Kind::Clock) {
                shared.close();
                break;
            }
            if packet.generation != generation {
                continue;
            }
            if packet.sequence <= sequence {
                shared.close();
                break;
            }
            sequence = packet.sequence;
            if let Ok(mut c) = wake.control.lock() {
                let count = c
                    .queue
                    .iter()
                    .map(|(p, _)| p.records.len().max(1))
                    .sum::<usize>();
                if c.desired != generation {
                    continue;
                }
                if count + packet.records.len().max(1) <= QUEUE_RECORDS {
                    c.queue.push_back((packet, now))
                } else {
                    c.overflow = c
                        .overflow
                        .saturating_add(packet.records.len() as u64)
                        .saturating_add(packet.dropped as u64);
                }
            }
        } else {
            match packet.kind {
                Kind::Begin => {
                    if packet.generation < generation || packet.generation <= stopped_generation {
                        continue;
                    }
                    if packet.generation == generation && packet.sequence <= sequence {
                        continue;
                    }
                    if generation != packet.generation {
                        if let Ok(mut rate) = shared.send_rate.lock() {
                            *rate = (0, 0);
                        }
                        shared.discard_queued();
                        carry = None;
                    }
                    generation = packet.generation;
                    sequence = packet.sequence;
                    shared.deadline.store(
                        shared
                            .clock()
                            .saturating_add(packet.lease_ms as u64 * 1_000_000),
                        Ordering::Release,
                    );
                    shared.publish_generation(generation);
                    shared.send(Kind::Ready, generation, 0, vec![]);
                }
                Kind::Stop => {
                    if packet.generation == generation && packet.sequence > sequence {
                        sequence = packet.sequence;
                        stopped_generation = generation;
                        shared.generation.store(0, Ordering::Release);
                    }
                }
                Kind::Probe => {
                    if packet.generation != generation
                        || shared.generation.load(Ordering::Acquire) == 0
                    {
                        continue;
                    }
                    if packet.sequence <= sequence {
                        continue;
                    }
                    sequence = packet.sequence;
                    if packet.records.len() != 1 {
                        shared.close();
                        break;
                    }
                    let receive = shared.clock();
                    let mut r = packet.records[0];
                    r.value = receive;
                    r.auxiliary = shared.clock();
                    shared.send(Kind::Clock, generation, 0, vec![r]);
                }
                _ => {
                    shared.close();
                    break;
                }
            }
        }
    }
    if !host {
        // A closing Worker endpoint still sends what its producers queued.
        let current = shared.generation.load(Ordering::Acquire);
        if current != 0 {
            flush_records(&shared, current, &mut carry);
        }
    }
    shared.close();
    if let Ok(mut c) = wake.control.lock() {
        c.applied = c.revision;
        wake.applied.notify_all();
    }
}

/// The diagnostic thread is the only record sender. A batch the peer buffer
/// or packet budget refuses is kept, in order, for the next turn.
fn flush_records(shared: &Shared, generation: u64, carry: &mut Option<(u64, Vec<Record>)>) {
    for _ in 0..PACKETS_PER_TURN {
        let records = match carry.take() {
            Some((g, records)) if g == generation => records,
            _ => {
                let records = shared.take_queued(generation);
                if records.is_empty() {
                    return;
                }
                records
            }
        };
        match shared.send_records(generation, &records) {
            Delivery::Sent => {}
            Delivery::Full => {
                *carry = Some((generation, records));
                return;
            }
            Delivery::Failed => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::{FromRawFd, OwnedFd};
    pub(super) static SERIAL: Mutex<()> = Mutex::new(());
    #[test]
    fn unavailable_off_receiver_releases_its_socket_and_thread_on_consumer_begin() {
        // Endpoint sockets and receiver threads change the process FD count
        // that `all_received_rights_are_closed_even_when_packet_is_malformed`
        // compares; every endpoint test runs under the same serial lock.
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, _peer) = pair().unwrap();
        let endpoint = Endpoint::host(a).unwrap();
        until(|| endpoint.wake.parked_poll.load(Ordering::Acquire));
        assert!(endpoint.counters().parked);
        endpoint.unavailable();
        assert!(endpoint.shared.socket.lock().unwrap().is_some());
        assert!(!endpoint.set_generation(301));
        let deadline = Instant::now() + Duration::from_secs(1);
        while !endpoint
            .thread
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .is_finished()
            && Instant::now() < deadline
        {
            std::thread::yield_now();
        }
        assert!(endpoint.shared.socket.lock().unwrap().is_none());
        assert!(
            endpoint
                .thread
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .is_finished()
        );
    }
    #[test]
    fn retired_receiver_cannot_consume_the_final_segment_drain_window() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, _peer) = pair().unwrap();
        let endpoint = Endpoint::host(a).unwrap();
        assert!(endpoint.set_generation(301));
        endpoint.retire();
        endpoint
            .thread
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .join()
            .unwrap();

        let started = Instant::now();
        assert!(!endpoint.set_generation(0));
        assert!(!endpoint.set_generation(302));
        assert!(
            started.elapsed() < Duration::from_millis(250),
            "a closed receiver cannot acknowledge Off/Begin; never wait out the one-second WebView drain"
        );
    }
    #[test]
    #[ignore = "local release production Worker diagnostic Off microbenchmark"]
    fn observability_worker_off_microbaseline() {
        use prisena_format_plugin_contract::performance_baseline::*;
        use prisena_format_plugin_contract::performance_micro_series as bench;
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (_host, socket) = pair().unwrap();
        let worker = Endpoint::worker(socket, 0).unwrap();
        let sampler = worker.sampler();
        let record = Record {
            job: 1,
            scope: 1,
            tick: 0,
            value: 0,
            auxiliary: 0,
            stage: Stage::OpenSource,
            edge: Edge::Begin,
            flags: 0,
        };
        let before = worker.counters();
        let series = vec![
            bench!(
                PerformanceBaselineProducerV1::Worker,
                PerformanceBaselineMetricV1::WorkerGeneration,
                PerformanceBaselineModeV1::Off,
                100_000,
                || sampler.generation(),
                || 0_u64
            ),
            bench!(
                PerformanceBaselineProducerV1::Worker,
                PerformanceBaselineMetricV1::WorkerScope,
                PerformanceBaselineModeV1::Off,
                100_000,
                || sampler.scope(1, Stage::OpenSource),
                || None::<Scope>
            ),
            bench!(
                PerformanceBaselineProducerV1::Worker,
                PerformanceBaselineMetricV1::WorkerDeferredBegin,
                PerformanceBaselineModeV1::Off,
                100_000,
                || sampler.deferred_scope_begin(1, Stage::OpenSource, false),
                || None::<(u64, u64)>
            ),
            bench!(
                PerformanceBaselineProducerV1::Worker,
                PerformanceBaselineMetricV1::WorkerRecord,
                PerformanceBaselineModeV1::Off,
                100_000,
                || sampler.record(std::hint::black_box(0), record),
                || {
                    let _ = std::hint::black_box(0_u64);
                }
            ),
            bench!(
                PerformanceBaselineProducerV1::Worker,
                PerformanceBaselineMetricV1::WorkerDeferRecord,
                PerformanceBaselineModeV1::Off,
                100_000,
                || sampler.defer_record(std::hint::black_box(0), record),
                || {
                    let _ = std::hint::black_box(0_u64);
                }
            ),
            bench!(
                PerformanceBaselineProducerV1::Worker,
                PerformanceBaselineMetricV1::WorkerEndWithoutBegin,
                PerformanceBaselineModeV1::Off,
                100_000,
                || sampler.end_without_begin(1, Stage::OpenSource),
                || ()
            ),
            bench!(
                PerformanceBaselineProducerV1::Worker,
                PerformanceBaselineMetricV1::WorkerStaleScopeDrop,
                PerformanceBaselineModeV1::Off,
                100_000,
                || drop(Scope {
                    sampler: sampler.clone(),
                    generation: 1,
                    job: 1,
                    scope: 1,
                    stage: Stage::OpenSource,
                    finished: false
                }),
                || drop(sampler.clone())
            ),
        ];
        let after = worker.counters();
        assert_eq!(before.clocks, after.clocks);
        assert_eq!(before.received, after.received);
        assert_eq!(before.dropped, after.dropped);
        println!(
            "prisena-performance-baseline {}",
            baseline_line(series).unwrap()
        );
    }
    fn until(mut predicate: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(2);
        while !predicate() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn p(kind: Kind, generation: u64, sequence: u64) -> Packet {
        Packet {
            kind,
            generation,
            sequence,
            dropped: 0,
            lease_ms: if kind == Kind::Begin { MAX_LEASE_MS } else { 0 },
            records: vec![],
        }
    }
    #[test]
    fn producer_loss_is_only_a_full_queue_never_waits_and_is_incarnation_scoped() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        let worker = Endpoint::worker(b, 0).unwrap();
        assert!(host.set_generation(501));
        let sampler = worker.sampler();
        until(|| sampler.generation() == 501);
        let record = Record {
            job: 1,
            scope: 0,
            tick: 0,
            value: 3,
            auxiliary: 0,
            stage: Stage::SpillRows,
            edge: Edge::Summary,
            flags: 0,
        };
        {
            // Keep the diagnostic thread out of the queue so nothing drains.
            let queued = sampler.0.queued.lock().unwrap();
            let send = sampler.0.send_lock.lock().unwrap();
            let (finished, wait) = std::sync::mpsc::channel();
            let other = sampler.clone();
            let thread = std::thread::spawn(move || {
                for _ in 0..=PENDING_RECORDS {
                    other.defer_record(501, record);
                }
                finished.send(()).unwrap();
            });
            let completed = wait.recv_timeout(Duration::from_secs(1)).is_ok();
            drop(send);
            drop(queued);
            thread.join().unwrap();
            assert!(completed, "a full queue is loss, never a wait");
        }
        // Every queued record arrives; the one beyond capacity is the only loss.
        let (mut delivered, mut dropped) = (0, 0_u64);
        until(|| {
            for packet in host.drain() {
                if packet.kind == Kind::Records {
                    delivered += packet.records.len();
                    dropped += u64::from(packet.dropped);
                }
            }
            delivered == PENDING_RECORDS && dropped == 1
        });
        sampler.0.loss(501, u32::MAX);
        sampler.0.loss(501, 1);
        assert_eq!(sampler.0.take_loss(501), u32::MAX);
        assert!(host.set_generation(0));
        until(|| sampler.generation() == 0);
        assert!(host.set_generation(502));
        until(|| sampler.generation() == 502);
        sampler.0.loss(501, 99);
        assert_eq!(worker.counters().dropped, 0);
    }
    #[test]
    fn producers_never_lose_records_while_the_sender_is_busy() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        let worker = Endpoint::worker(b, 0).unwrap();
        assert!(host.set_generation(31));
        let sampler = worker.sampler();
        until(|| sampler.generation() == 31);
        until(|| host.drain().iter().any(|p| p.kind == Kind::Ready));
        {
            // The diagnostic thread holds these for one send or receive. A
            // producer arriving meanwhile neither waits nor loses its records.
            let send = sampler.0.send_lock.lock().unwrap();
            let socket = sampler.0.socket.lock().unwrap();
            let producer = sampler.clone();
            let (done, finished) = std::sync::mpsc::channel();
            let thread = std::thread::spawn(move || {
                let scope = producer.scope(7, Stage::Job).unwrap();
                producer.defer_record(
                    31,
                    Record {
                        job: 7,
                        scope: 0,
                        tick: 0,
                        value: 1,
                        auxiliary: 0,
                        stage: Stage::SpillRows,
                        edge: Edge::Summary,
                        flags: 0,
                    },
                );
                scope.finish(false);
                done.send(()).unwrap();
            });
            assert!(
                finished.recv_timeout(Duration::from_secs(1)).is_ok(),
                "producers never wait for the sender"
            );
            thread.join().unwrap();
            assert_eq!(
                worker.counters().dropped,
                0,
                "a busy sender is not exhausted capacity"
            );
            drop(socket);
            drop(send);
        }
        let mut records = vec![];
        until(|| {
            for packet in host.drain() {
                if packet.kind == Kind::Records {
                    assert_eq!(packet.dropped, 0);
                    records.extend(packet.records);
                }
            }
            records.len() == 3
        });
        assert_eq!(
            records.iter().map(|r| r.edge).collect::<Vec<_>>(),
            [Edge::Begin, Edge::Summary, Edge::End]
        );
    }
    #[test]
    fn a_full_peer_buffer_delays_records_without_losing_them() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let worker = Endpoint::worker(b, 0).unwrap();
        assert!(try_send(&a, &p(Kind::Begin, 3, 1)));
        until(|| worker.sampler().generation() == 3);
        // The raw Host side does not read yet, so its 32 KiB buffer fills
        // long before these 1,024 records (25 packets) are sent.
        let sampler = worker.sampler();
        for value in 1..=PENDING_RECORDS as u64 {
            sampler.record(
                3,
                Record {
                    job: 1,
                    scope: 0,
                    tick: 0,
                    value,
                    auxiliary: 0,
                    stage: Stage::SpillRows,
                    edge: Edge::Summary,
                    flags: 0,
                },
            );
        }
        std::thread::sleep(Duration::from_millis(100));
        let (mut values, mut dropped) = (vec![], 0_u64);
        let end = Instant::now() + Duration::from_secs(2);
        while values.len() < PENDING_RECORDS {
            assert!(
                Instant::now() < end,
                "only {} records arrived; worker {:?}",
                values.len(),
                worker.counters()
            );
            match receive(&a) {
                Ok(packet) if packet.kind == Kind::Records => {
                    dropped += u64::from(packet.dropped);
                    values.extend(packet.records.iter().map(|r| r.value));
                }
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        assert_eq!(dropped, 0);
        assert_eq!(worker.counters().dropped, 0);
        assert!(
            values.windows(2).all(|w| w[0] < w[1]),
            "records stay in order"
        );
    }
    #[test]
    fn off_parks_immediately_without_reads_clocks_or_next_business_action() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        let worker = Endpoint::worker(b, 0).unwrap();
        assert!(host.set_generation(9));
        until(|| worker.sampler().generation() == 9);
        until(|| host.counters().received > 0);
        assert!(host.probe());
        until(|| host.drain().iter().any(|p| p.kind == Kind::Clock));
        assert!(host.set_generation(0));
        assert!(host.counters().parked);
        until(|| worker.sampler().generation() == 0);
        let before = host.counters();
        std::thread::sleep(Duration::from_millis(40));
        let after = host.counters();
        assert_eq!(before.received, after.received);
        assert_eq!(before.clocks, after.clocks);
        assert!(host.set_generation(10));
        until(|| worker.sampler().generation() == 10);
        assert!(host.drain().iter().all(|p| p.generation == 10));
        assert!(host.set_generation(0));
    }
    #[test]
    fn concurrent_scopes_have_unique_ids_arrive_in_order_and_lose_nothing() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        let worker = Endpoint::worker(b, 0).unwrap();
        assert!(host.set_generation(1));
        until(|| worker.sampler().generation() == 1);
        std::thread::scope(|s| {
            for _ in 0..8 {
                let sample = worker.sampler();
                s.spawn(move || {
                    for _ in 0..8 {
                        drop(sample.scope(1, Stage::Job));
                    }
                });
            }
        });
        let mut begun = std::collections::BTreeSet::new();
        let mut ended = std::collections::BTreeSet::new();
        let mut dropped = 0_u64;
        until(|| {
            for packet in host.drain() {
                dropped += u64::from(packet.dropped);
                for record in packet.records {
                    match record.edge {
                        Edge::Begin => assert!(begun.insert(record.scope)),
                        Edge::End => {
                            assert!(begun.contains(&record.scope), "an End before its Begin");
                            assert!(ended.insert(record.scope));
                        }
                        _ => {}
                    }
                }
            }
            ended.len() == 64
        });
        assert_eq!(begun.len(), 64);
        assert_eq!(dropped, 0);
        assert_eq!(worker.counters().dropped, 0);
        assert!(host.counters().open);
    }
    #[test]
    fn oversized_packet_retires_only_diagnostics_and_full_socket_send_never_waits() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        assert!(host.set_generation(1));
        assert_eq!(b.send(&[0; 2049]).unwrap(), 2049);
        until(|| !host.counters().open);
        let (a, _b) = pair().unwrap();
        let packet = p(Kind::Ready, 1, 1);
        let start = Instant::now();
        let mut full = false;
        for _ in 0..10_000 {
            if !try_send(&a, &packet) {
                full = true;
                break;
            }
        }
        assert!(full);
        assert!(start.elapsed() < Duration::from_secs(1));
    }
    fn fd_count() -> usize {
        (3..4096)
            .filter(|fd| unsafe { libc::fcntl(*fd, libc::F_GETFD) } >= 0)
            .count()
    }
    #[test]
    fn stale_generation_is_discarded_and_sequence_replay_retires_only_endpoint() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        assert!(host.set_generation(2));
        assert!(try_send(&b, &p(Kind::Ready, 1, 99)));
        assert!(try_send(&b, &p(Kind::Ready, 2, 1)));
        until(|| host.counters().received >= 2);
        assert!(host.counters().open);
        assert!(host.drain().iter().all(|p| p.generation == 2));
        assert!(try_send(&b, &p(Kind::Ready, 2, 1)));
        until(|| !host.counters().open);
    }
    #[test]
    fn valid_packet_flood_has_a_bounded_receiver_budget() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        assert!(host.set_generation(1));
        let start = Instant::now();
        for sequence in 1..=PACKETS_PER_SECOND + 1 {
            let packet = p(Kind::Ready, 1, sequence);
            while !try_send(&b, &packet) {
                assert!(start.elapsed() < Duration::from_secs(1));
                std::thread::yield_now();
            }
        }
        until(|| !host.counters().open);
        assert_eq!(host.counters().received, PACKETS_PER_SECOND + 1);
    }
    fn rights(socket: &UnixDatagram, descriptors: &[i32]) {
        let mut data = [0u8; 32];
        let mut iov = libc::iovec {
            iov_base: data.as_mut_ptr().cast(),
            iov_len: data.len(),
        };
        let mut ancillary = [0usize; 256];
        let mut message: libc::msghdr = unsafe { std::mem::zeroed() };
        message.msg_iov = &mut iov;
        message.msg_iovlen = 1;
        message.msg_control = ancillary.as_mut_ptr().cast();
        message.msg_controllen =
            unsafe { libc::CMSG_SPACE(std::mem::size_of_val(descriptors) as u32) } as _;
        unsafe {
            let h = libc::CMSG_FIRSTHDR(&message);
            (*h).cmsg_level = libc::SOL_SOCKET;
            (*h).cmsg_type = libc::SCM_RIGHTS;
            (*h).cmsg_len = libc::CMSG_LEN(std::mem::size_of_val(descriptors) as u32) as _;
            std::ptr::copy_nonoverlapping(
                descriptors.as_ptr(),
                libc::CMSG_DATA(h).cast(),
                descriptors.len(),
            );
            assert!(libc::sendmsg(socket.as_raw_fd(), &message, libc::MSG_DONTWAIT) >= 0);
        }
    }
    #[test]
    fn all_received_rights_are_closed_even_when_packet_is_malformed() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let fd = unsafe { OwnedFd::from_raw_fd(libc::dup(libc::STDERR_FILENO)) };
        let before = fd_count();
        rights(&b, &[fd.as_raw_fd(); 32]);
        assert!(receive(&a).is_err());
        assert_eq!(fd_count(), before);
        rights(&b, &[fd.as_raw_fd(); 32]);
        assert!(receive_with_control(&a, 16).is_err());
        assert_eq!(fd_count(), before);
    }
    #[test]
    fn lease_expires_under_continuous_valid_traffic_without_a_stop() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let worker = Endpoint::worker(b, 0).unwrap();
        let mut begin = p(Kind::Begin, 1, 1);
        begin.lease_ms = 5;
        assert!(try_send(&a, &begin));
        until(|| worker.sampler().generation() == 1);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(25) {
            let mut probe = p(Kind::Probe, 1, 2);
            probe.records.push(Record {
                job: 0,
                scope: 0,
                tick: monotonic_ns(),
                value: 0,
                auxiliary: 0,
                stage: Stage::Lanes,
                edge: Edge::Summary,
                flags: 0,
            });
            try_send(&a, &probe);
            let _ = receive(&a);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(worker.sampler().generation(), 0);
    }
    #[test]
    fn host_probe_request_does_not_wait_for_a_busy_sender() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        let worker = Endpoint::worker(b, 0).unwrap();
        assert!(host.set_generation(81));
        until(|| worker.sampler().generation() == 81);
        until(|| host.drain().iter().any(|p| p.kind == Kind::Ready));
        let send = host.shared.send_lock.lock().unwrap();
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let requester = Arc::clone(&host);
        let request = std::thread::spawn(move || tx.send(requester.probe()).unwrap());
        let accepted = rx.recv_timeout(Duration::from_secs(1));
        drop(send);
        request.join().unwrap();
        assert!(
            accepted.unwrap(),
            "a probe request does not depend on socket delivery"
        );
        let mut reply = None;
        until(|| {
            reply = host
                .drain_received()
                .into_iter()
                .find(|(p, _)| p.kind == Kind::Clock);
            reply.is_some()
        });
        let (packet, received) = reply.unwrap();
        assert!(
            host.verify_clock_reply(81, packet.records[0], received)
                .is_some()
        );
    }

    #[test]
    fn host_probe_that_has_not_been_sent_cannot_mint_a_proof_ticket() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, _b) = pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        assert!(host.set_generation(82));
        let send = host.shared.send_lock.lock().unwrap();
        let _ = host.probe();
        let tickets = host.shared.probes.lock().unwrap().len();
        drop(send);
        assert_eq!(
            tickets, 0,
            "only a delivered probe can authorize an echoed clock"
        );
    }

    #[test]
    fn host_begin_does_not_send_an_immediate_lease_renewal() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        assert!(host.set_generation(83));
        assert!(host.probe());
        let mut packets = Vec::new();
        until(|| {
            if let Ok(packet) = receive(&b) {
                packets.push(packet);
            }
            packets.iter().any(|p| p.kind == Kind::Probe)
        });
        assert_eq!(packets.iter().filter(|p| p.kind == Kind::Begin).count(), 1);
        assert!(packets.iter().all(|p| p.generation == 83));
    }

    #[test]
    fn host_probe_delivery_retries_have_a_fixed_window_and_no_unsent_tickets() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, _b) = pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        let send = host.shared.send_lock.lock().unwrap();
        let before = host.counters().clocks;
        let start = 1;
        let mut pending = PendingProbe::new(start);
        for attempt in 0..100 {
            let now = start + attempt * PROBE_RETRY_NS;
            assert!(!pending.deliver(&host.shared, 84, now));
            // The same time slice never starts a second socket attempt.
            assert!(!pending.deliver(&host.shared, 84, now));
        }
        assert!(pending.deliver(&host.shared, 84, start + PROBE_DELIVERY_NS));
        assert_eq!(host.counters().clocks - before, 100);
        assert!(host.shared.probes.lock().unwrap().is_empty());
        assert!(
            host.counters().open,
            "probe expiry does not retire the endpoint"
        );
        drop(send);
    }

    #[test]
    fn host_off_cancels_an_unsent_probe_before_the_next_generation() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        assert!(host.set_generation(85));
        let send = host.shared.send_lock.lock().unwrap();
        assert!(host.probe());
        assert!(host.set_generation(0));
        assert!(host.counters().parked);
        drop(send);
        assert!(host.set_generation(86));
        assert!(host.probe());
        let mut probes = Vec::new();
        until(|| {
            if let Ok(packet) = receive(&b)
                && packet.kind == Kind::Probe
            {
                probes.push(packet);
            }
            !probes.is_empty()
        });
        assert!(probes.iter().all(|p| p.generation == 86));
        assert!(
            host.shared
                .probes
                .lock()
                .unwrap()
                .iter()
                .all(|(g, _)| *g == 86)
        );
    }

    #[test]
    fn stop_during_spawn_sends_bootstrap_stop_and_proofs_require_sent_ticket() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        let worker = Endpoint::worker(b, 7).unwrap();
        host.stop_bootstrap(7);
        assert!(host.set_generation(0));
        until(|| worker.sampler().generation() == 0);
        assert!(host.set_generation(8));
        until(|| worker.sampler().generation() == 8);
        let forged = Record {
            job: 0,
            scope: 0,
            tick: 1,
            value: 2,
            auxiliary: 3,
            stage: Stage::Lanes,
            edge: Edge::Summary,
            flags: 0,
        };
        assert_eq!(host.verify_clock_reply(8, forged, 4), None);
        assert!(host.probe());
        let mut reply = None;
        until(|| {
            reply = host.drain().into_iter().find(|p| p.kind == Kind::Clock);
            reply.is_some()
        });
        let reply = reply.unwrap();
        assert!(
            host.verify_clock_reply(8, reply.records[0], monotonic_ns())
                .is_some()
        );
        assert_eq!(
            host.verify_clock_reply(8, reply.records[0], monotonic_ns()),
            None
        );
    }
    #[test]
    fn producer_losses_and_old_scopes_cannot_write_a_new_generation() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        let worker = Endpoint::worker(b, 0).unwrap();
        assert!(host.set_generation(1));
        until(|| worker.sampler().generation() == 1);
        until(|| host.drain().iter().any(|p| p.kind == Kind::Ready));
        let sample = worker.sampler();
        let old = sample.scope(1, Stage::Job).unwrap();
        {
            // A queue the diagnostic thread cannot drain fills; one more is loss.
            let queued = sample.0.queued.lock().unwrap();
            for _ in 0..=PENDING_RECORDS {
                sample.defer_record(
                    1,
                    Record {
                        job: 1,
                        scope: 0,
                        tick: 0,
                        value: 1,
                        auxiliary: 0,
                        stage: Stage::SpillRows,
                        edge: Edge::Summary,
                        flags: 0,
                    },
                );
            }
            assert!(worker.counters().dropped >= 1);
            drop(queued);
        }
        assert!(host.set_generation(0));
        until(|| sample.generation() == 0);
        assert!(host.set_generation(2));
        until(|| sample.generation() == 2);
        drop(old);
        sample.defer_record(
            2,
            Record {
                job: 1,
                scope: 0,
                tick: 0,
                value: 2,
                auxiliary: 0,
                stage: Stage::SpillRows,
                edge: Edge::Summary,
                flags: 0,
            },
        );
        let mut records = vec![];
        until(|| {
            records.extend(host.drain().into_iter().filter(|p| p.kind == Kind::Records));
            !records.is_empty()
        });
        assert!(records.iter().all(|p| p.generation == 2 && p.dropped == 0));
        assert!(
            records
                .iter()
                .flat_map(|p| &p.records)
                .all(|r| r.edge != Edge::End)
        );
    }
}

#[cfg(test)]
mod boundary_tests {
    use super::*;
    use std::os::fd::{FromRawFd, OwnedFd};
    #[test]
    fn bootstrap_stop_is_sealed_and_old_probe_cannot_replay() {
        let _serial = super::tests::SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let worker = Endpoint::worker(b, 7).unwrap();
        let send = |kind, generation, sequence, records| {
            try_send(
                &a,
                &Packet {
                    kind,
                    generation,
                    sequence,
                    dropped: 0,
                    lease_ms: if kind == Kind::Begin { MAX_LEASE_MS } else { 0 },
                    records,
                },
            )
        };
        assert!(send(Kind::Stop, 7, 1, vec![]));
        let deadline = Instant::now() + Duration::from_secs(2);
        while worker.sampler().generation() != 0 {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(send(Kind::Begin, 7, 2, vec![]));
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(worker.sampler().generation(), 0);
        assert!(send(Kind::Begin, 8, 3, vec![]));
        while worker.sampler().generation() != 8 {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        let _ = receive(&a);
        let r = Record {
            job: 0,
            scope: 0,
            tick: monotonic_ns(),
            value: 0,
            auxiliary: 0,
            stage: Stage::Lanes,
            edge: Edge::Summary,
            flags: 0,
        };
        assert!(send(Kind::Probe, 8, 4, vec![r]));
        let mut clock = false;
        while !clock {
            clock = receive(&a).is_ok_and(|p| p.kind == Kind::Clock);
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(send(Kind::Probe, 8, 4, vec![r]));
        std::thread::sleep(Duration::from_millis(20));
        assert!(receive(&a).is_err());
    }
    #[cfg(target_vendor = "apple")]
    #[test]
    fn actual_ctrunc_peek_and_retirement_release_all_kernel_rights() {
        let _serial = super::tests::SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = pair().unwrap();
        let mut fds = [0; 2];
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        let reader = unsafe { OwnedFd::from_raw_fd(fds[0]) };
        let writer = unsafe { OwnedFd::from_raw_fd(fds[1]) };
        unsafe {
            libc::fcntl(reader.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK);
        }
        let descriptors = [writer.as_raw_fd(); 32];
        let mut data = [0u8; 32];
        let mut ancillary = [0usize; 256];
        let mut iov = libc::iovec {
            iov_base: data.as_mut_ptr().cast(),
            iov_len: data.len(),
        };
        let mut m: libc::msghdr = unsafe { std::mem::zeroed() };
        m.msg_iov = &mut iov;
        m.msg_iovlen = 1;
        m.msg_control = ancillary.as_mut_ptr().cast();
        m.msg_controllen =
            unsafe { libc::CMSG_SPACE(std::mem::size_of_val(&descriptors) as u32) } as _;
        unsafe {
            let h = libc::CMSG_FIRSTHDR(&m);
            (*h).cmsg_level = libc::SOL_SOCKET;
            (*h).cmsg_type = libc::SCM_RIGHTS;
            (*h).cmsg_len = libc::CMSG_LEN(std::mem::size_of_val(&descriptors) as u32) as _;
            std::ptr::copy_nonoverlapping(descriptors.as_ptr(), libc::CMSG_DATA(h).cast(), 32);
            assert!(libc::sendmsg(b.as_raw_fd(), &m, libc::MSG_DONTWAIT) >= 0);
        }
        drop(writer);
        let mut byte = [0u8; 1];
        assert_eq!(
            unsafe { libc::read(reader.as_raw_fd(), byte.as_mut_ptr().cast(), 1) },
            -1
        );
        assert!(receive_with_control(&a, 16).is_err());
        drop(a);
        assert_eq!(
            unsafe { libc::read(reader.as_raw_fd(), byte.as_mut_ptr().cast(), 1) },
            0,
            "all32 queued writer references released"
        );
    }
}
