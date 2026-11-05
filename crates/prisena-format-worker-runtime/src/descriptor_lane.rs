//! The Worker's end of the descriptor lane (ADR-0165). The Host delivers the
//! descriptors of local source grants outside the gRPC lanes: one `AF_UNIX`
//! datagram per descriptor, its only bytes the ticket and its only right the
//! descriptor. The Host sends a descriptor before the request that names its
//! ticket, so a claim finds it already queued. Delivered descriptors wait
//! here until the Job naming them claims one; past
//! [`MAX_PENDING_DESCRIPTORS`] the oldest is closed.

use std::collections::VecDeque;
use std::io::{self, IoSliceMut};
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
            }),
        })
    }

    /// The descriptor delivered under `ticket`, taken out of the inbox.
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

    /// Run on the SAME existing control reader task, before the socket poll
    /// and again after Ready-before-copy. Native callback execution never holds
    /// this mutex, and its FD has not passed through String/Vec allocation.
    pub(crate) fn drain_before_control_copy(
        &self,
        mut native: impl FnMut(
            prisena_format_plugin_contract::reader_pregrant::PregrantFrame,
            OwnedFd,
        ) -> io::Result<()>,
    ) -> io::Result<()> {
        loop {
            let received = {
                let mut state = self
                    .state
                    .lock()
                    .map_err(|_| io::Error::other("descriptor state is poisoned"))?;
                let Some(lane) = state.lane.as_ref() else {
                    return Ok(());
                };
                match receive_delivery(lane) {
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error),
                    Ok(None) => return Ok(()),
                    Ok(Some(Some(Delivery::Ordinary(ticket, fd)))) => {
                        let ticket =
                            std::str::from_utf8(&ticket).expect("validated descriptor ticket");
                        if state.pending.iter().any(|(existing, _)| existing == ticket) {
                            continue;
                        }
                        state.pending.push_back((ticket.to_owned(), fd));
                        while state.pending.len() > MAX_PENDING_DESCRIPTORS {
                            state.pending.pop_front();
                        }
                        continue;
                    }
                    Ok(Some(Some(Delivery::Native(frame, fd)))) => Some((frame, fd)),
                    Ok(Some(None)) => None,
                }
            };
            if let Some((frame, descriptor)) = received {
                native(frame, descriptor)?;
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
            .map_err(|_| io::Error::other("descriptor state is poisoned"))?;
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
pub(crate) fn receive_delivery(lane: &UnixDatagram) -> io::Result<Option<Option<Delivery>>> {
    use prisena_format_plugin_contract::reader_pregrant::{
        Kind, PREGRANT_FRAME_BYTES, PregrantFrame,
    };
    let mut payload = [0_u8; PREGRANT_FRAME_BYTES + 1];
    let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(4))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let received = match recvmsg(
        lane,
        &mut [IoSliceMut::new(&mut payload)],
        &mut control,
        RecvFlags::DONTWAIT,
    ) {
        Ok(received) => received,
        Err(Errno::AGAIN) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut first = None;
    let mut count = 0usize;
    for message in control.drain() {
        if let RecvAncillaryMessage::ScmRights(descriptors) = message {
            for descriptor in descriptors {
                count += 1;
                if first.is_none() {
                    first = Some(descriptor);
                }
                // Every later OwnedFd drops immediately, without allocating an
                // auxiliary rights Vec or claiming any retirement fact.
            }
        }
    }
    if received
        .flags
        .intersects(ReturnFlags::TRUNC | ReturnFlags::CTRUNC)
        || count != 1
    {
        return Ok(Some(None));
    }
    let Some(descriptor) = first else {
        return Ok(Some(None));
    };
    fcntl_setfd(&descriptor, FdFlags::CLOEXEC)?;
    let input = &payload[..received.bytes];
    if input.len() == DESCRIPTOR_TICKET_BYTES {
        let valid = std::str::from_utf8(input).is_ok_and(valid_descriptor_ticket);
        if !valid {
            return Ok(Some(None));
        }
        let mut ticket = [0; DESCRIPTOR_TICKET_BYTES];
        ticket.copy_from_slice(input);
        return Ok(Some(Some(Delivery::Ordinary(ticket, descriptor))));
    }
    match PregrantFrame::decode(input, count) {
        Ok(frame) if frame.kind == Kind::Metadata => {
            Ok(Some(Some(Delivery::Native(frame, descriptor))))
        }
        _ => Ok(Some(None)),
    }
}

/// Existing ordinary caller. Unqualified native frames close their actual FD
/// and cannot enter its String/VecDeque path. The configured before-copy native
/// receiver consumes them through receive_delivery instead.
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
    fn native_frame() -> [u8; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES]
    {
        use prisena_format_plugin_contract::reader_pregrant::{
            Kind, PREGRANT_FRAME_BYTES, PregrantFrame,
        };
        let mut bytes = [0; PREGRANT_FRAME_BYTES];
        PregrantFrame {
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
}
