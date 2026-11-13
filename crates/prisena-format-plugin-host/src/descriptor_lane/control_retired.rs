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
        Some(
            ReverseFrame::Current(_)
            | ReverseFrame::Metadata(_)
            | ReverseFrame::Base(_)
            | ReverseFrame::Event(_),
        ) => Err(io::Error::from(io::ErrorKind::InvalidData)),
    }
}
pub(crate) enum ReverseFrame {
    Event([u8; prisena_format_plugin_contract::native_job_event_prelude::FRAME_BYTES]),
    Retirement([u8; CONTROL_RETIRED_BYTES]),
    Current([u8; CONTROL_RETIRED_BYTES]),
    Metadata([u8; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES]),
    Base([u8; prisena_format_plugin_contract::connection_control_base::FRAME_BYTES]),
}
// One SAME receive-control storage, explicitly cmsghdr-aligned so a Darwin
// one-byte view cannot be realigned to an empty slice by rustix. The zero-size
// alignment member owns no extra header/FD/storage and changes no wire extent.
#[repr(C)]
struct ReverseControlStorage {
    _alignment: [libc::cmsghdr; 0],
    bytes: [MaybeUninit<u8>; rustix::cmsg_space!(ScmRights(4))],
}
const _: () =
    assert!(std::mem::size_of::<ReverseControlStorage>() == rustix::cmsg_space!(ScmRights(4)));
/// The existing Job reader remains the sole reverse descriptor consumer.
#[cfg(test)]
pub(crate) fn receive_any(lane: &UnixDatagram) -> io::Result<Option<ReverseFrame>> {
    receive_any_filtered(lane, |_| Err(io::Error::from(io::ErrorKind::InvalidData)))
}
/// Sole existing observer. Peek cannot import/duplicate rights. Darwin uses
/// NONNULL one byte (less than cmsghdr) so XNU reports CTRUNC for rights; its
/// zero-control receive does not. Other targets retain the zero-control path.
/// Formal recv always drains/closes rights before rejection. Only a proven
/// zero-right canonical busy frame waits without consuming its datagram.
pub(crate) fn receive_any_filtered(
    lane: &UnixDatagram,
    mut event_ready: impl FnMut(
        &[u8; prisena_format_plugin_contract::native_job_event_prelude::FRAME_BYTES],
    ) -> io::Result<bool>,
) -> io::Result<Option<ReverseFrame>> {
    let mut payload = [0; CONTROL_RETIRED_BYTES + 1];
    let mut ancillary = ReverseControlStorage {
        _alignment: [],
        bytes: [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(4))],
    };
    #[cfg(target_vendor = "apple")]
    let mut no_control = RecvAncillaryBuffer::new(&mut ancillary.bytes[..1]);
    #[cfg(not(target_vendor = "apple"))]
    let mut no_ancillary = [];
    #[cfg(not(target_vendor = "apple"))]
    let mut no_control = RecvAncillaryBuffer::new(&mut no_ancillary);
    let peek = match recvmsg(
        lane,
        &mut [IoSliceMut::new(&mut payload)],
        &mut no_control,
        RecvFlags::DONTWAIT | RecvFlags::PEEK,
    ) {
        Ok(peek) => peek,
        Err(Errno::AGAIN) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let event = peek.bytes == prisena_format_plugin_contract::native_job_event_prelude::FRAME_BYTES
        && &payload[4..12] == b"PRJBEV01";
    let mut rejected = false;
    if event {
        let frame = (&payload
            [..prisena_format_plugin_contract::native_job_event_prelude::FRAME_BYTES])
            .try_into()
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
        match event_ready(frame) {
            Ok(false)
                if !peek
                    .flags
                    .intersects(ReturnFlags::TRUNC | ReturnFlags::CTRUNC) =>
            {
                return Ok(None);
            }
            Ok(true) => {}
            _ => rejected = true,
        }
    }
    // End the short non-importing peek controller before reusing this SAME
    // aligned storage for the unique formal receive. No second queue or FD.
    drop(no_control);
    let mut control = RecvAncillaryBuffer::new(&mut ancillary.bytes);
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
        || rejected
        || ![
            CONTROL_RETIRED_BYTES,
            prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES,
            prisena_format_plugin_contract::connection_control_base::FRAME_BYTES,
        ]
        .contains(&received.bytes)
        || received
            .flags
            .intersects(ReturnFlags::TRUNC | ReturnFlags::CTRUNC)
    {
        // ErrorKind's simple representation avoids allocating an owned error
        // while rejecting an untrusted packet under the original control quote.
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    if received.bytes == prisena_format_plugin_contract::native_job_event_prelude::FRAME_BYTES
        && &payload[4..12] == b"PRJBEV01"
    {
        let frame: [u8; prisena_format_plugin_contract::native_job_event_prelude::FRAME_BYTES] =
            payload[..prisena_format_plugin_contract::native_job_event_prelude::FRAME_BYTES]
                .try_into()
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
        prisena_format_plugin_contract::native_job_event_prelude::Prelude::decode(&frame)
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
        return Ok(Some(ReverseFrame::Event(frame)));
    }
    if received.bytes == prisena_format_plugin_contract::connection_control_base::FRAME_BYTES {
        let mut frame = [0; prisena_format_plugin_contract::connection_control_base::FRAME_BYTES];
        frame.copy_from_slice(&payload[..received.bytes]);
        let parsed = prisena_format_plugin_contract::connection_control_base::Frame::decode(
            &frame, 0, false,
        )
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
        if parsed.kind == prisena_format_plugin_contract::connection_control_base::Kind::Prepare {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        return Ok(Some(ReverseFrame::Base(frame)));
    }
    if received.bytes == prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES {
        let mut frame = [0; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES];
        frame.copy_from_slice(&payload[..received.bytes]);
        let parsed =
            prisena_format_plugin_contract::reader_pregrant::PregrantFrame::decode(&frame, 0)
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
        if parsed.kind == prisena_format_plugin_contract::reader_pregrant::Kind::Metadata {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        return Ok(Some(ReverseFrame::Metadata(frame)));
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

#[cfg(test)]
mod event_observer_tests {
    use super::*;
    use prisena_format_plugin_contract::{
        native_job_event_prelude::{Kind, Prelude},
        reader_pregrant::{Kind as MetadataKind, PregrantFrame},
    };
    fn event() -> [u8; 1024] {
        let mut metadata = [0; 144];
        PregrantFrame {
            kind: MetadataKind::Metadata,
            ticket: *b"0123456789abcdef0123456789abcdef",
            operation_pregrant: [1; 32],
            header_sha256: [2; 32],
            whole_input_bytes: 4096,
            dispatch_ordinal: 1,
        }
        .encode(&mut metadata)
        .unwrap();
        let mut frame = [0; 1024];
        Prelude {
            kind: Kind::Ack,
            metadata: &metadata,
            connection_epoch: 2,
            event_sequence: 1,
            channel_ordinal: 1,
            request: 3,
            absolute_deadline_ns: 77,
            body_bytes: 9,
            body_sha256: [3; 32],
            worker_epoch: "worker",
            source_reference: "source",
            job: Some("job"),
            source_correlation_epoch: 4,
        }
        .encode(&mut frame)
        .unwrap();
        frame
    }
    #[test]
    fn known_busy_prelude_stays_same_datagram_until_sole_observer_accepts() {
        let (host, worker) = UnixDatagram::pair().unwrap();
        let expected = event();
        worker.send(&expected).unwrap();
        assert!(
            receive_any_filtered(&host, |frame| {
                assert_eq!(frame, &expected);
                Ok(false)
            })
            .unwrap()
            .is_none()
        );
        let Some(ReverseFrame::Event(actual)) = receive_any_filtered(&host, |frame| {
            assert_eq!(frame, &expected);
            Ok(true)
        })
        .unwrap() else {
            panic!("same datagram remains queued")
        };
        assert_eq!(actual, expected);
        assert!(receive_any_filtered(&host, |_| Ok(true)).unwrap().is_none());
    }
    #[test]
    fn right_bearing_busy_prelude_is_drained_and_closed_before_rejection() {
        use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
        use std::{
            io::{IoSlice, Read},
            os::{fd::AsFd, unix::net::UnixStream},
        };
        let (host, worker) = UnixDatagram::pair().unwrap();
        let (mut observer, delivered) = UnixStream::pair().unwrap();
        observer.set_nonblocking(true).unwrap();
        let mut ancillary = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut ancillary);
        let rights = [delivered.as_fd()];
        assert!(control.push(SendAncillaryMessage::ScmRights(&rights)));
        sendmsg(
            &worker,
            &[IoSlice::new(&event())],
            &mut control,
            SendFlags::empty(),
        )
        .unwrap();
        drop(delivered);
        assert_eq!(
            receive_any_filtered(&host, |_| Ok(false))
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(
            observer.read(&mut [0]).unwrap(),
            0,
            "peek did not import and formal rejection closed the delivered right"
        );
    }
}
