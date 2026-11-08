//! The Worker's end of the descriptor lane (ADR-0165). The Host delivers the
//! descriptors of local source grants outside the gRPC lanes: one `AF_UNIX`
//! datagram per descriptor, its only bytes the ticket and its only right the
//! descriptor. The Host sends a descriptor before the request that names its
//! ticket, so a claim finds it already queued. Delivered descriptors wait
//! here until the Job naming them claims one; past
//! [`MAX_PENDING_DESCRIPTORS`] the oldest is closed.

use std::collections::VecDeque;
use std::io::{self, IoSliceMut};
#[cfg(test)]
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::net::UnixDatagram;
use std::sync::Mutex;

use prisena_format_plugin_contract::grpc::{
    DESCRIPTOR_TICKET_BYTES, MAX_PENDING_DESCRIPTORS, valid_descriptor_ticket,
};
use rustix::io::{Errno, FdFlags, fcntl_setfd};
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, recvmsg};

/// Atomic no-delivery backpressure on the existing native datagram. Darwin
/// can report ENOBUFS for a full UnixDatagram queue instead of WouldBlock;
/// neither case consumed the frame. The existing driver supplies bounded
/// pending-only retry/deadline handling, never a busy loop or success resend.
pub(crate) fn retirement_backpressured(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::WouldBlock
        || (cfg!(target_os = "macos") && error.raw_os_error() == Some(libc::ENOBUFS))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DescriptorClaimError {
    /// This Worker was started without a descriptor lane.
    LaneUnavailable,
    /// A configured lane failed and all its queued rights were retired.
    LaneFailed,
    /// No delivered descriptor carries the ticket.
    Unknown,
}

#[derive(Default)]
pub(crate) struct DescriptorInbox {
    state: Mutex<DescriptorState>,
}

#[derive(Default)]
struct DescriptorState {
    lane: Option<UnixDatagram>,
    pending: VecDeque<(String, OwnedFd)>,
    native_pending: usize,
}

impl DescriptorInbox {
    pub(crate) fn new(lane: UnixDatagram) -> io::Result<Self> {
        lane.set_nonblocking(true)?;
        // Room for every pending delivery, so the Host's send does not meet a
        // full buffer before a claim drains it.
        let room: libc::c_int = 256 * 1024;
        unsafe {
            libc::setsockopt(
                lane.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_RCVBUF,
                (&room as *const libc::c_int).cast(),
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        Ok(Self {
            state: Mutex::new(DescriptorState {
                lane: Some(lane),
                pending: VecDeque::new(),
                native_pending: 0,
            }),
        })
    }

    /// The descriptor delivered under `ticket`, taken out of the inbox.
    #[cfg(test)]
    pub(crate) fn claim(&self, ticket: &str) -> Result<OwnedFd, DescriptorClaimError> {
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(poisoned) => {
                let mut state = poisoned.into_inner();
                let retired = std::mem::take(&mut *state);
                drop(state);
                drop(retired);
                return Err(DescriptorClaimError::LaneFailed);
            }
        };
        if state.lane.is_none() {
            return Err(DescriptorClaimError::LaneUnavailable);
        }
        loop {
            let received = receive(state.lane.as_ref().expect("the lane is present"));
            match received {
                Ok(Some(Some(delivered))) => {
                    // A ticket owns at most one pending right. Repeated datagrams
                    // cannot leave a second owner behind after its first claim.
                    if state
                        .pending
                        .iter()
                        .any(|(ticket, _)| *ticket == delivered.0)
                    {
                        continue;
                    }
                    state.pending.push_back(delivered);
                    while state.pending.len() > MAX_PENDING_DESCRIPTORS {
                        state.pending.pop_front();
                    }
                }
                Ok(Some(None)) => {}
                Ok(None) => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => {
                    // A failed receive cannot leave this rejected request's
                    // right queued in the socket for an unspecified lifetime.
                    let retired = std::mem::take(&mut *state);
                    drop(state);
                    drop(retired);
                    return Err(DescriptorClaimError::LaneFailed);
                }
            }
        }
        let position = state
            .pending
            .iter()
            .position(|(delivered, _)| delivered == ticket)
            .ok_or(DescriptorClaimError::Unknown)?;
        state
            .pending
            .remove(position)
            .map(|(_, descriptor)| descriptor)
            .ok_or(DescriptorClaimError::Unknown)
    }

    /// SAME 64 slots as ordinary queued rights; no second pool or eviction.
    pub(crate) fn reserve_native_pending(&self) -> io::Result<()> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| io::Error::from(io::ErrorKind::Other))?;
        if state.lane.is_none()
            || state.pending.len() + state.native_pending >= MAX_PENDING_DESCRIPTORS
        {
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        state.native_pending += 1;
        Ok(())
    }
    pub(crate) fn release_native_pending(&self) -> io::Result<()> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| io::Error::from(io::ErrorKind::Other))?;
        state.native_pending = state
            .native_pending
            .checked_sub(1)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
        Ok(())
    }
    pub(crate) fn send_native_reply(&self, frame: &[u8]) -> io::Result<bool> {
        let state = self
            .state
            .lock()
            .map_err(|_| io::Error::from(io::ErrorKind::Other))?;
        let lane = state
            .lane
            .as_ref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?;
        match lane.send(frame) {
            Ok(n) if n == frame.len() => Ok(true),
            Err(error) if retirement_backpressured(&error) => Ok(false),
            Err(error) => Err(error),
            Ok(_) => Err(io::Error::from(io::ErrorKind::WriteZero)),
        }
    }

    /// Read only an already delivered ordinary ticket. A native-pregrant Node
    /// is a different source owner and can never satisfy this registration.
    pub(crate) fn has_pending_ordinary_ticket(&self, ticket: &str) -> bool {
        valid_descriptor_ticket(ticket)
            && self
                .state
                .lock()
                .is_ok_and(|state| state.pending.iter().any(|(actual, _)| actual == ticket))
    }
    /// Production callers first serialize the native drain under RuntimeState.
    /// This method never receives: it cannot steal a native frame from that drain.
    pub(crate) fn claim_pending_only(&self, ticket: &str) -> Result<OwnedFd, DescriptorClaimError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| DescriptorClaimError::LaneFailed)?;
        if state.lane.is_none() {
            return Err(DescriptorClaimError::LaneUnavailable);
        }
        let position = state
            .pending
            .iter()
            .position(|(delivered, _)| delivered == ticket)
            .ok_or(DescriptorClaimError::Unknown)?;
        state
            .pending
            .remove(position)
            .map(|(_, descriptor)| descriptor)
            .ok_or(DescriptorClaimError::Unknown)
    }

    /// Run on the SAME existing control reader task, before the socket poll
    /// and again after Ready-before-copy. Native callback execution never holds
    /// this mutex, and its FD has not passed through String/Vec allocation.
    #[cfg(test)]
    pub(crate) fn drain_before_control_copy(
        &self,
        mut native: impl FnMut(
            prisena_format_plugin_contract::reader_pregrant::PregrantFrame,
            OwnedFd,
        ) -> io::Result<()>,
    ) -> io::Result<()> {
        self.drain_before_native_copy(|delivery| match delivery {
            NativeDelivery::Metadata(frame, descriptor, _) => native(frame, descriptor),
            NativeDelivery::Current(_, _) | NativeDelivery::ConnectionBase(_, _) => {
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            }
        })
    }
    #[cfg(test)]
    pub(crate) fn drain_before_native_copy(
        &self,
        mut native: impl FnMut(NativeDelivery<'_>) -> io::Result<()>,
    ) -> io::Result<()> {
        self.drain_before_native_copy_until(|delivery| native(delivery).map(|()| true))
    }
    /// The SAME descriptor reader stops before its NEXT receive when its one
    /// existing epilogue slot is occupied. Already received rights still move
    /// once to the actual owner; no userspace queue/staging/FD is added.
    pub(crate) fn drain_before_native_copy_until(
        &self,
        mut native: impl FnMut(NativeDelivery<'_>) -> io::Result<bool>,
    ) -> io::Result<()> {
        loop {
            let mut received = {
                let state = self
                    .state
                    .lock()
                    .map_err(|_| io::Error::from(io::ErrorKind::Other))?;
                let Some(lane) = state.lane.as_ref() else {
                    return Ok(());
                };
                match receive_raw(lane) {
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error),
                    Ok(None) => return Ok(()),
                    Ok(Some(received)) => received,
                }
            }; // no payer callback runs under the descriptor mutex
            if received.truncated {
                continue;
            }
            let bytes = &received.bytes[..received.extent];
            if bytes.len() == prisena_format_plugin_contract::connection_control_base::FRAME_BYTES {
                let frame = prisena_format_plugin_contract::connection_control_base::Frame::decode(
                    bytes,
                    received.rights,
                    false,
                )
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
                if !native(NativeDelivery::ConnectionBase(frame, bytes))? {
                    return Ok(());
                }
                continue;
            }
            if bytes.len() == prisena_format_plugin_contract::retained_current::FRAME_BYTES {
                let frame = prisena_format_plugin_contract::retained_current::Frame::decode(
                    bytes,
                    received.rights,
                )
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
                if !native(NativeDelivery::Current(frame, bytes))? {
                    return Ok(());
                }
                continue;
            }
            let Some(delivery) = native_delivery(&mut received)? else {
                continue;
            };
            match delivery {
                Delivery::Native(frame, fd) => {
                    if !native(NativeDelivery::Metadata(
                        frame,
                        fd,
                        &received.bytes[..received.extent],
                    ))? {
                        return Ok(());
                    }
                }
                Delivery::Ordinary(ticket, fd) => {
                    let ticket = std::str::from_utf8(&ticket).expect("validated descriptor ticket");
                    let mut state = self
                        .state
                        .lock()
                        .map_err(|_| io::Error::from(io::ErrorKind::Other))?;
                    if state.pending.iter().any(|(existing, _)| existing == ticket) {
                        continue;
                    }
                    if state.pending.len() + state.native_pending >= MAX_PENDING_DESCRIPTORS {
                        continue; // reject incoming; retain every admitted owner
                    }
                    state.pending.push_back((ticket.to_owned(), fd));
                }
            }
        }
    }

    /// Exact no-rights reverse frame, without a duplicate descriptor or task.
    /// WouldBlock retains the original sender's frame/ordinal; success is never
    /// retransmitted. A disconnected lane proves no physical process reap.
    pub(crate) fn send_retirement(
        &self,
        frame: &[u8; prisena_format_plugin_contract::reader_retirement::RETIREMENT_FRAME_BYTES],
    ) -> io::Result<bool> {
        let state = self
            .state
            .lock()
            .map_err(|_| io::Error::from(io::ErrorKind::Other))?;
        let lane = state
            .lane
            .as_ref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?;
        match lane.send(frame) {
            Ok(n) if n == frame.len() => Ok(true),
            Err(error) if retirement_backpressured(&error) => Ok(false),
            Err(error) => Err(error),
            Ok(_) => Err(io::Error::from(io::ErrorKind::WriteZero)),
        }
    }

    /// Retire the lane after a fatal channel failure. Closing the socket also
    /// closes rights in unread datagrams, not only the descriptors we received.
    pub(crate) fn close(&self) {
        let retired = std::mem::take(
            &mut *self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        drop(retired);
    }
}

/// Fixed stack ownership through the initial demultiplex. No String/Vec or
/// account is constructed for a native pregrant before its actual caller pays.
pub(crate) enum Delivery {
    Ordinary([u8; DESCRIPTOR_TICKET_BYTES], OwnedFd),
    Native(
        prisena_format_plugin_contract::reader_pregrant::PregrantFrame,
        OwnedFd,
    ),
}

/// Receive without waiting. Every malformed/truncated/extra right physically
/// closes here; native frames cannot masquerade as an ordinary ticket claim.
pub(crate) enum NativeDelivery<'a> {
    Metadata(
        prisena_format_plugin_contract::reader_pregrant::PregrantFrame,
        OwnedFd,
        &'a [u8],
    ),
    Current(
        prisena_format_plugin_contract::retained_current::Frame<'a>,
        &'a [u8],
    ),
    ConnectionBase(
        prisena_format_plugin_contract::connection_control_base::Frame<'a>,
        &'a [u8],
    ),
}
type RawDatagram =
    prisena_format_plugin_contract::reader_preaccount::DescriptorReceiveState<OwnedFd>;
fn native_delivery(received: &mut RawDatagram) -> io::Result<Option<Delivery>> {
    use prisena_format_plugin_contract::reader_pregrant::{Kind, PregrantFrame};
    if received.truncated || received.rights != 1 {
        return Ok(None);
    }
    let Some(descriptor) = received.first.take() else {
        return Ok(None);
    };
    fcntl_setfd(&descriptor, FdFlags::CLOEXEC)?;
    let input = &received.bytes[..received.extent];
    if input.len() == DESCRIPTOR_TICKET_BYTES {
        if !std::str::from_utf8(input).is_ok_and(valid_descriptor_ticket) {
            return Ok(None);
        }
        let mut ticket = [0; DESCRIPTOR_TICKET_BYTES];
        ticket.copy_from_slice(input);
        return Ok(Some(Delivery::Ordinary(ticket, descriptor)));
    }
    match PregrantFrame::decode(input, received.rights) {
        Ok(frame) if frame.kind == Kind::Metadata => Ok(Some(Delivery::Native(frame, descriptor))),
        _ => Ok(None),
    }
}
fn receive_raw(lane: &UnixDatagram) -> io::Result<Option<RawDatagram>> {
    let mut result = RawDatagram::new();
    let mut space = prisena_format_plugin_contract::reader_preaccount::AncillaryStorage::<
        { rustix::cmsg_space!(ScmRights(4)) },
    >::new();
    let mut control = RecvAncillaryBuffer::new(&mut space[..]);
    let received = match recvmsg(
        lane,
        &mut [IoSliceMut::new(&mut result.bytes[..])],
        &mut control,
        RecvFlags::DONTWAIT,
    ) {
        Ok(received) => received,
        Err(Errno::AGAIN) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    result.extent = received.bytes;
    result.truncated = received
        .flags
        .intersects(ReturnFlags::TRUNC | ReturnFlags::CTRUNC);
    for message in control.drain() {
        if let RecvAncillaryMessage::ScmRights(descriptors) = message {
            for descriptor in descriptors {
                result.rights += 1;
                if result.first.is_none() {
                    result.first = Some(descriptor);
                }
            }
        }
    }
    Ok(Some(result))
}
#[cfg(test)]
pub(crate) fn receive_delivery(lane: &UnixDatagram) -> io::Result<Option<Option<Delivery>>> {
    receive_raw(lane)?
        .map(|mut received| native_delivery(&mut received))
        .transpose()
}

/// Existing ordinary caller. Unqualified native frames close their actual FD
/// and cannot enter its String/VecDeque path. The configured before-copy native
/// receiver consumes them through receive_delivery instead.
#[cfg(test)]
fn receive(lane: &UnixDatagram) -> io::Result<Option<Option<(String, OwnedFd)>>> {
    receive_delivery(lane).map(|delivered| {
        delivered.map(|delivered| match delivered {
            Some(Delivery::Ordinary(ticket, descriptor)) => {
                let ticket = std::str::from_utf8(&ticket)
                    .expect("validated descriptor ticket")
                    .to_owned();
                Some((ticket, descriptor))
            }
            Some(Delivery::Native(_, _)) | None => None,
        })
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs::File;
    use std::io::{IoSlice, Read};
    use std::os::fd::{AsFd, BorrowedFd};
    use std::os::unix::net::UnixStream;

    use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};

    use super::*;

    /// Send one datagram of `payload` carrying `rights`, as the Host does.
    pub(crate) fn send(lane: &UnixDatagram, payload: &[u8], rights: &[BorrowedFd<'_>]) {
        let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(4))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        if !rights.is_empty() {
            assert!(control.push(SendAncillaryMessage::ScmRights(rights)));
        }
        sendmsg(
            lane,
            &[IoSlice::new(payload)],
            &mut control,
            SendFlags::empty(),
        )
        .unwrap();
    }

    fn ticket(index: usize) -> String {
        format!("{index:032x}")
    }

    fn manifest() -> File {
        File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap()
    }

    fn observed_right() -> (UnixStream, UnixStream) {
        let (observer, right) = UnixStream::pair().unwrap();
        observer.set_nonblocking(true).unwrap();
        (observer, right)
    }

    fn assert_closed(observer: &mut UnixStream) {
        assert_eq!(observer.read(&mut [0]).unwrap(), 0);
    }

    fn assert_held(observer: &mut UnixStream) {
        assert_eq!(
            observer.read(&mut [0]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
    }

    #[test]
    fn repeated_delivery_cannot_leave_a_second_pending_owner() {
        let (host, worker) = UnixDatagram::pair().unwrap();
        let inbox = DescriptorInbox::new(worker).unwrap();
        let (mut first_observer, first) = observed_right();
        let (mut repeated_observer, repeated) = observed_right();
        send(&host, ticket(1).as_bytes(), &[first.as_fd()]);
        send(&host, ticket(1).as_bytes(), &[repeated.as_fd()]);
        drop((first, repeated));
        let claimed = inbox.claim(&ticket(1)).unwrap();
        assert_held(&mut first_observer);
        assert_closed(&mut repeated_observer);
        assert_eq!(
            inbox.claim(&ticket(1)).unwrap_err(),
            DescriptorClaimError::Unknown
        );
        drop(claimed);
        assert_closed(&mut first_observer);
    }

    #[test]
    fn retiring_the_lane_closes_received_and_unread_rights_but_not_active_claims() {
        let (host, worker) = UnixDatagram::pair().unwrap();
        let inbox = DescriptorInbox::new(worker).unwrap();
        let (mut active_observer, active) = observed_right();
        let (mut pending_observer, pending) = observed_right();
        let (mut queued_observer, queued) = observed_right();
        send(&host, ticket(1).as_bytes(), &[active.as_fd()]);
        send(&host, ticket(2).as_bytes(), &[pending.as_fd()]);
        drop((active, pending));
        let claimed = inbox.claim(&ticket(1)).unwrap();
        send(&host, ticket(3).as_bytes(), &[queued.as_fd()]);
        drop(queued);
        inbox.close();
        inbox.close();
        assert_held(&mut active_observer);
        assert_closed(&mut pending_observer);
        assert_closed(&mut queued_observer);
        assert_eq!(
            inbox.claim(&ticket(2)).unwrap_err(),
            DescriptorClaimError::LaneUnavailable
        );
        drop(claimed);
        assert_closed(&mut active_observer);
    }

    #[test]
    fn a_malformed_datagram_retires_its_actual_right() {
        let (host, worker) = UnixDatagram::pair().unwrap();
        let inbox = DescriptorInbox::new(worker).unwrap();
        let (mut observer, right) = observed_right();
        send(&host, b"malformed", &[right.as_fd()]);
        drop(right);
        assert_eq!(
            inbox.claim(&ticket(1)).unwrap_err(),
            DescriptorClaimError::Unknown
        );
        assert_closed(&mut observer);
    }

    #[test]
    fn a_claim_takes_the_descriptor_its_ticket_names() {
        let (host, worker) = UnixDatagram::pair().unwrap();
        let inbox = DescriptorInbox::new(worker).unwrap();
        let file = manifest();
        send(&host, ticket(1).as_bytes(), &[file.as_fd()]);
        send(&host, ticket(2).as_bytes(), &[file.as_fd()]);
        let mut claimed = File::from(inbox.claim(&ticket(2)).unwrap());
        let mut text = String::new();
        claimed.read_to_string(&mut text).unwrap();
        assert!(text.contains("prisena-format-worker-runtime"));
        assert!(inbox.claim(&ticket(1)).is_ok());
        assert_eq!(
            inbox.claim(&ticket(1)).unwrap_err(),
            DescriptorClaimError::Unknown
        );
        assert_eq!(
            DescriptorInbox::default().claim(&ticket(1)).unwrap_err(),
            DescriptorClaimError::LaneUnavailable
        );
    }

    #[test]
    fn a_malformed_delivery_is_closed_and_the_oldest_gives_way() {
        let (host, worker) = UnixDatagram::pair().unwrap();
        let inbox = DescriptorInbox::new(worker).unwrap();
        let file = manifest();
        // No right, two rights, a short ticket and a long one are refused.
        send(&host, ticket(3).as_bytes(), &[]);
        send(&host, ticket(4).as_bytes(), &[file.as_fd(), file.as_fd()]);
        send(&host, b"short", &[file.as_fd()]);
        send(&host, (ticket(5) + "0").as_bytes(), &[file.as_fd()]);
        for ticket in [ticket(3), ticket(4), ticket(5)] {
            assert_eq!(
                inbox.claim(&ticket).unwrap_err(),
                DescriptorClaimError::Unknown
            );
        }
        for index in 0..=MAX_PENDING_DESCRIPTORS {
            send(&host, ticket(100 + index).as_bytes(), &[file.as_fd()]);
        }
        assert_eq!(
            inbox.claim(&ticket(100)).unwrap_err(),
            DescriptorClaimError::Unknown
        );
        assert!(inbox.claim(&ticket(100 + MAX_PENDING_DESCRIPTORS)).is_ok());
    }
    #[test]
    fn native_and_ordinary_share64_slots_and_full_refusal_retains_admitted_right() {
        let (host, worker) = UnixDatagram::pair().unwrap();
        let inbox = DescriptorInbox::new(worker).unwrap();
        for _ in 0..MAX_PENDING_DESCRIPTORS - 1 {
            inbox.reserve_native_pending().unwrap();
        }
        let (mut admitted_observer, admitted) = observed_right();
        let (mut refused_observer, refused) = observed_right();
        send(&host, ticket(1).as_bytes(), &[admitted.as_fd()]);
        send(&host, ticket(2).as_bytes(), &[refused.as_fd()]);
        drop((admitted, refused));
        inbox
            .drain_before_native_copy(|_| panic!("ordinary only"))
            .unwrap();
        assert_held(&mut admitted_observer);
        assert_closed(&mut refused_observer);
        assert!(inbox.reserve_native_pending().is_err());
        let owned = inbox.claim_pending_only(&ticket(1)).unwrap();
        inbox.reserve_native_pending().unwrap();
        assert!(inbox.reserve_native_pending().is_err());
        drop(owned);
        assert_closed(&mut admitted_observer);
        for _ in 0..MAX_PENDING_DESCRIPTORS {
            inbox.release_native_pending().unwrap();
        }
        assert!(inbox.release_native_pending().is_err());
    }
    #[test]
    fn pending_only_claim_never_receives_a_native_frame() {
        let (host, worker) = UnixDatagram::pair().unwrap();
        let inbox = DescriptorInbox::new(worker).unwrap();
        let (mut observer, right) = observed_right();
        send(&host, &native_frame(), &[right.as_fd()]);
        drop(right);
        assert_eq!(
            inbox.claim_pending_only(&ticket(1)).unwrap_err(),
            DescriptorClaimError::Unknown
        );
        assert_held(&mut observer);
        let mut received = 0;
        inbox
            .drain_before_control_copy(|_, fd| {
                received += 1;
                drop(fd);
                Ok(())
            })
            .unwrap();
        assert_eq!(received, 1);
        assert_closed(&mut observer);
    }
    fn native_frame() -> [u8; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES]
    {
        use prisena_format_plugin_contract::reader_pregrant::{
            Kind, PREGRANT_FRAME_BYTES, PregrantFrame,
        };
        let mut bytes = [0; PREGRANT_FRAME_BYTES];
        PregrantFrame {
            dispatch_ordinal: 1,
            kind: Kind::Metadata,
            ticket: *b"0123456789abcdef0123456789abcdef",
            operation_pregrant: [1; 32],
            header_sha256: [2; 32],
            whole_input_bytes: 4096,
        }
        .encode(&mut bytes)
        .unwrap();
        bytes
    }
    #[test]
    fn native_demux_keeps_actual_right_outside_ordinary_ticket_queue_and_unlocks_before_import() {
        let (host, worker) = UnixDatagram::pair().unwrap();
        let inbox = DescriptorInbox::new(worker).unwrap();
        let (mut observer, right) = observed_right();
        let ordinary = manifest();
        send(&host, ticket(7).as_bytes(), &[ordinary.as_fd()]);
        send(&host, &native_frame(), &[right.as_fd()]);
        drop(right);
        let mut actual = None;
        inbox
            .drain_before_control_copy(|frame, fd| {
                assert!(
                    inbox.state.try_lock().is_ok(),
                    "no payer/caller callback may run under inbox mutex"
                );
                assert_eq!(frame.ticket, *b"0123456789abcdef0123456789abcdef");
                assert!(actual.is_none());
                actual = Some(fd);
                Ok(())
            })
            .unwrap();
        assert_held(&mut observer);
        assert!(inbox.claim(&ticket(7)).is_ok());
        assert_eq!(
            inbox.claim("0123456789abcdef0123456789abcdef").unwrap_err(),
            DescriptorClaimError::Unknown
        );
        drop(actual);
        assert_closed(&mut observer);
    }
    #[test]
    fn native_demux_malformed_extra_rights_and_reverse_kind_close_every_actual_right() {
        use prisena_format_plugin_contract::reader_pregrant::Kind;
        let (host, worker) = UnixDatagram::pair().unwrap();
        let inbox = DescriptorInbox::new(worker).unwrap();
        let (mut first_observer, first) = observed_right();
        let (mut second_observer, second) = observed_right();
        send(&host, &native_frame(), &[first.as_fd(), second.as_fd()]);
        drop((first, second));
        let (mut wrong_observer, wrong) = observed_right();
        let mut reverse = native_frame();
        reverse[14] = Kind::Ready as u8;
        send(&host, &reverse, &[wrong.as_fd()]);
        drop(wrong);
        let mut called = false;
        inbox
            .drain_before_control_copy(|_, _| {
                called = true;
                Ok(())
            })
            .unwrap();
        assert!(!called);
        assert_closed(&mut first_observer);
        assert_closed(&mut second_observer);
        assert_closed(&mut wrong_observer);
    }
    #[test]
    fn unqualified_ordinary_claim_cannot_consume_native_metadata_or_leave_its_right_queued() {
        let (host, worker) = UnixDatagram::pair().unwrap();
        let inbox = DescriptorInbox::new(worker).unwrap();
        let (mut observer, right) = observed_right();
        send(&host, &native_frame(), &[right.as_fd()]);
        drop(right);
        assert_eq!(
            inbox.claim("0123456789abcdef0123456789abcdef").unwrap_err(),
            DescriptorClaimError::Unknown
        );
        assert_closed(&mut observer);
    }
    #[test]
    fn source_free_current_uses_same_native_inbox_without_rights_or_ordinary_ticket_allocation() {
        use prisena_format_plugin_contract::retained_current::{FRAME_BYTES, Frame, Kind};
        let (host, worker) = UnixDatagram::pair().unwrap();
        let inbox = DescriptorInbox::new(worker).unwrap();
        let mut bytes = [0; FRAME_BYTES];
        Frame {
            kind: Kind::Prepare,
            ordinal: 0,
            worker_epoch: "current-worker",
            window: "current-window",
            operation: "retained.outline",
            session: "current-session",
            transfer: "projection-7-1",
            current_nonce: [1; 32],
            current_profile_digest: [2; 32],
            absolute_deadline_ns: 77,
            encoded_request_bytes: 2,
            encoded_request_sha256: [3; 32],
            live_predebited_bytes: 65536,
            ipc_predebited_bytes: 65536,
            connection_epoch: 7,
            reserved_stream_id: 3,
        }
        .encode(&mut bytes)
        .unwrap();
        send(&host, &bytes, &[]);
        let mut seen = 0;
        inbox
            .drain_before_native_copy(|message| {
                assert!(inbox.state.try_lock().is_ok());
                let NativeDelivery::Current(frame, _) = message else {
                    panic!("expected current frame");
                };
                assert_eq!(frame.session, "current-session");
                assert_eq!(frame.current_nonce, [1; 32]);
                assert_eq!(frame.reserved_stream_id, 3);
                seen += 1;
                Ok(())
            })
            .unwrap();
        assert_eq!(seen, 1);
        assert!(inbox.state.lock().unwrap().pending.is_empty());
        let (mut observer, right) = observed_right();
        send(&host, &bytes, &[right.as_fd()]);
        drop(right);
        assert!(
            inbox
                .drain_before_native_copy(|_| panic!("rights must refuse before callback"))
                .is_err()
        );
        assert_closed(&mut observer);
    }
}

#[cfg(test)]
mod retained_pause_tests {
    use super::*;
    use prisena_format_plugin_contract::retained_current::{FRAME_BYTES, Frame, Kind};
    #[test]
    fn actual_same_descriptor_reader_pause_leaves_next_native_frame_in_existing_kernel_queue() {
        let (host, worker) = UnixDatagram::pair().unwrap();
        let inbox = DescriptorInbox::new(worker).unwrap();
        let frame = Frame {
            kind: Kind::Prepare,
            ordinal: 0,
            worker_epoch: "worker",
            window: "window",
            operation: "retained.outline",
            session: "session",
            transfer: "projection-7-1",
            current_nonce: [1; 32],
            current_profile_digest: [2; 32],
            absolute_deadline_ns: 1,
            encoded_request_bytes: 2,
            encoded_request_sha256: [3; 32],
            live_predebited_bytes: 64 * 1024,
            ipc_predebited_bytes: 64 * 1024,
            connection_epoch: 7,
            reserved_stream_id: 3,
        };
        let mut first = [0; FRAME_BYTES];
        frame.encode(&mut first).unwrap();
        host.send(&first).unwrap();
        let mut second_frame = frame;
        second_frame.transfer = "projection-7-2";
        second_frame.reserved_stream_id = 5;
        second_frame.current_nonce = [4; 32];
        let mut second = [0; FRAME_BYTES];
        second_frame.encode(&mut second).unwrap();
        host.send(&second).unwrap();
        let mut seen = 0;
        inbox
            .drain_before_native_copy_until(|delivery| {
                let NativeDelivery::Current(actual, original) = delivery else {
                    panic!("actual native datagram")
                };
                assert_eq!(actual, frame);
                assert_eq!(original, &first);
                seen += 1;
                Ok(false)
            })
            .unwrap();
        assert_eq!(seen, 1);
        inbox
            .drain_before_native_copy(|delivery| {
                let NativeDelivery::Current(actual, original) = delivery else {
                    panic!("actual next datagram")
                };
                assert_eq!(actual, second_frame);
                assert_eq!(original, &second);
                seen += 1;
                Ok(())
            })
            .unwrap();
        assert_eq!(seen, 2);
        assert!(inbox.state.lock().unwrap().pending.is_empty());
    }
}
