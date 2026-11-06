//! Fixed reverse use of the same connected descriptor socket (ADR-0255).
//! Syntax/right retirement only: the independent native subscription must bind
//! actual ACK, role, original identity and physical callback retirement.
use prisena_format_plugin_contract::reader_retirement::{
    Message as ControlRetired, RETIREMENT_FRAME_BYTES as CONTROL_RETIRED_BYTES,
};
use rustix::io::Errno;
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, recvmsg};
use std::io::{self, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::unix::net::UnixDatagram;

/// No duplicate descriptor, registration, heap, timer, thread or blocking read.
/// Caller must separately bind the actual channel/native original subscription.
#[cfg(test)]
pub(crate) fn receive(lane: &UnixDatagram) -> io::Result<Option<[u8; CONTROL_RETIRED_BYTES]>> {
    match receive_any(lane)? {
        None => Ok(None),
        Some(ReverseFrame::Retirement(frame)) => Ok(Some(frame)),
        Some(ReverseFrame::Current(_)) => Err(io::Error::from(io::ErrorKind::InvalidData)),
    }
}
pub(crate) enum ReverseFrame {
    Retirement([u8; CONTROL_RETIRED_BYTES]),
    Current([u8; CONTROL_RETIRED_BYTES]),
}
/// The existing Job reader remains the sole reverse descriptor consumer.
pub(crate) fn receive_any(lane: &UnixDatagram) -> io::Result<Option<ReverseFrame>> {
    let mut payload = [0; CONTROL_RETIRED_BYTES + 1];
    let mut ancillary = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(4))];
    let mut control = RecvAncillaryBuffer::new(&mut ancillary);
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
    let mut unexpected = false;
    // A retirement notice has no rights. Drain and physically close ALL
    // delivered rights before any rejection, without growing a Vec for them.
    for message in control.drain() {
        unexpected = true;
        if let RecvAncillaryMessage::ScmRights(rights) = message {
            for right in rights {
                drop(right);
            }
        }
    }
    if unexpected
        || received.bytes != CONTROL_RETIRED_BYTES
        || received
            .flags
            .intersects(ReturnFlags::TRUNC | ReturnFlags::CTRUNC)
    {
        // ErrorKind's simple representation avoids allocating an owned error
        // while rejecting an untrusted packet under the original control quote.
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let mut frame = [0; CONTROL_RETIRED_BYTES];
    frame.copy_from_slice(&payload[..CONTROL_RETIRED_BYTES]);
    if ControlRetired::decode(&frame).is_ok() {
        Ok(Some(ReverseFrame::Retirement(frame)))
    } else if prisena_format_plugin_contract::retained_current::Frame::decode(&frame, 0).is_ok() {
        Ok(Some(ReverseFrame::Current(frame)))
    } else {
        Err(io::Error::from(io::ErrorKind::InvalidData))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
    use std::io::{IoSlice, Read};
    use std::os::fd::AsFd;
    use std::os::unix::net::UnixStream;

    fn frame() -> [u8; CONTROL_RETIRED_BYTES] {
        let mut bytes = [0; CONTROL_RETIRED_BYTES];
        ControlRetired {
            role: prisena_format_plugin_contract::reader_retirement::Role::SourceRoot,
            kind: prisena_format_plugin_contract::reader_retirement::Kind::SourceReleased,
            ordinal: 1,
            job: prisena_format_plugin_contract::reader_retirement::JobBinding::Accepted(
                "job-test",
            ),
            worker_epoch: "worker-test",
            source_reference: "source-test",
            pregrant_nonce: [1; 32],
            role_nonce: [2; 32],
            payload: &[2; 64],
        }
        .encode(&mut bytes)
        .unwrap();
        bytes
    }
    #[test]
    fn exact_reverse_frame_is_borrowed_from_the_original_socket_without_a_right() {
        let (host, worker) = UnixDatagram::pair().unwrap();
        assert!(receive(&host).unwrap().is_none());
        let expected = frame();
        worker.send(&expected).unwrap();
        assert_eq!(receive(&host).unwrap(), Some(expected));
        assert!(receive(&host).unwrap().is_none());
    }
    #[test]
    fn reverse_receiver_rejects_short_long_and_malformed_frames() {
        let (host, worker) = UnixDatagram::pair().unwrap();
        for length in [
            0,
            CONTROL_RETIRED_BYTES - 1,
            CONTROL_RETIRED_BYTES + 1,
            CONTROL_RETIRED_BYTES + 128,
        ] {
            worker.send(&vec![0; length]).unwrap();
            assert_eq!(
                receive(&host).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
        let mut invalid = frame();
        invalid[4] ^= 1;
        worker.send(&invalid).unwrap();
        assert_eq!(
            receive(&host).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
    #[test]
    fn unexpected_rights_are_physically_closed_before_refusal() {
        let (host, worker) = UnixDatagram::pair().unwrap();
        let (mut observer, delivered) = UnixStream::pair().unwrap();
        observer.set_nonblocking(true).unwrap();
        let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(1))];
        {
            let mut control = SendAncillaryBuffer::new(&mut space);
            let rights = [delivered.as_fd()];
            assert!(control.push(SendAncillaryMessage::ScmRights(&rights)));
            sendmsg(
                &worker,
                &[IoSlice::new(&frame())],
                &mut control,
                SendFlags::empty(),
            )
            .unwrap();
        }
        drop(delivered);
        assert_eq!(
            receive(&host).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(observer.read(&mut [0]).unwrap(), 0);
    }
}
