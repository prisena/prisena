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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DescriptorClaimError {
    /// This Worker was started without a descriptor lane.
    LaneUnavailable,
    /// No delivered descriptor carries the ticket.
    Unknown,
}

#[derive(Default)]
pub(crate) struct DescriptorInbox {
    lane: Option<UnixDatagram>,
    pending: Mutex<VecDeque<(String, OwnedFd)>>,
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
            lane: Some(lane),
            pending: Mutex::new(VecDeque::new()),
        })
    }

    /// The descriptor delivered under `ticket`, taken out of the inbox.
    pub(crate) fn claim(&self, ticket: &str) -> Result<OwnedFd, DescriptorClaimError> {
        let lane = self
            .lane
            .as_ref()
            .ok_or(DescriptorClaimError::LaneUnavailable)?;
        let mut pending = self
            .pending
            .lock()
            .map_err(|_| DescriptorClaimError::LaneUnavailable)?;
        // A lane error leaves what already arrived to be claimed.
        while let Ok(Some(received)) = receive(lane) {
            if let Some(delivered) = received {
                pending.push_back(delivered);
                while pending.len() > MAX_PENDING_DESCRIPTORS {
                    pending.pop_front();
                }
            }
        }
        let position = pending
            .iter()
            .position(|(delivered, _)| delivered == ticket)
            .ok_or(DescriptorClaimError::Unknown)?;
        pending
            .remove(position)
            .map(|(_, descriptor)| descriptor)
            .ok_or(DescriptorClaimError::Unknown)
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
