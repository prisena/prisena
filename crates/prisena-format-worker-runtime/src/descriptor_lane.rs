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

/// Receive one queued datagram without waiting: `Ok(None)` when none is
/// queued, `Ok(Some(None))` for one that is not exactly a ticket and one
/// right, whose rights are closed.
fn receive(lane: &UnixDatagram) -> io::Result<Option<Option<(String, OwnedFd)>>> {
    // One byte more than a ticket, so a longer datagram reads as truncated.
    let mut payload = [0_u8; DESCRIPTOR_TICKET_BYTES + 1];
    // Room for several rights, so a datagram carrying more than one is seen
    // whole and every one of them closed.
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
    let mut rights = Vec::new();
    for message in control.drain() {
        if let RecvAncillaryMessage::ScmRights(descriptors) = message {
            rights.extend(descriptors);
        }
    }
    let truncated = received
        .flags
        .intersects(ReturnFlags::TRUNC | ReturnFlags::CTRUNC);
    let ticket = payload
        .get(..received.bytes)
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .filter(|ticket| valid_descriptor_ticket(ticket))
        .map(str::to_owned);
    match (ticket, truncated, rights.len()) {
        (Some(ticket), false, 1) => {
            let descriptor = rights.pop().expect("one right");
            fcntl_setfd(&descriptor, FdFlags::CLOEXEC)?;
            Ok(Some(Some((ticket, descriptor))))
        }
        _ => Ok(Some(None)),
    }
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
}
