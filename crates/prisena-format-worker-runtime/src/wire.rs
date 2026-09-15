use std::io;
use std::mem;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::ptr;

#[cfg(test)]
fn send_descriptor(stream: &UnixStream, descriptor: RawFd) -> io::Result<()> {
    if unsafe { libc::fcntl(descriptor, libc::F_GETFD) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut marker = b'F';
    let mut iov = libc::iovec {
        iov_base: (&mut marker as *mut u8).cast(),
        iov_len: 1,
    };
    let control_bytes = unsafe { libc::CMSG_SPACE(mem::size_of::<libc::c_int>() as u32) } as usize;
    let mut control = vec![0_usize; control_bytes.div_ceil(mem::size_of::<usize>())];
    let mut message = unsafe { mem::zeroed::<libc::msghdr>() };
    message.msg_iov = &mut iov;
    message.msg_iovlen = 1;
    message.msg_control = control.as_mut_ptr().cast();
    message.msg_controllen = message_control_length(control_bytes)?;
    let header = unsafe { libc::CMSG_FIRSTHDR(&message) };
    if header.is_null() {
        return Err(io::Error::other("descriptor control header unavailable"));
    }
    unsafe {
        (*header).cmsg_level = libc::SOL_SOCKET;
        (*header).cmsg_type = libc::SCM_RIGHTS;
        (*header).cmsg_len = descriptor_control_header_length();
        ptr::write_unaligned(libc::CMSG_DATA(header).cast::<libc::c_int>(), descriptor);
    }
    loop {
        let written = unsafe { libc::sendmsg(stream.as_raw_fd(), &message, libc::MSG_NOSIGNAL) };
        if written == 1 {
            return Ok(());
        }
        if written >= 0 {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "descriptor marker was not written atomically",
            ));
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

pub(crate) fn receive_descriptor(stream: &UnixStream) -> io::Result<OwnedFd> {
    let mut marker = 0_u8;
    let mut iov = libc::iovec {
        iov_base: (&mut marker as *mut u8).cast(),
        iov_len: 1,
    };
    let control_bytes = unsafe { libc::CMSG_SPACE(mem::size_of::<libc::c_int>() as u32) } as usize;
    let mut control = vec![0_usize; control_bytes.div_ceil(mem::size_of::<usize>())];
    let mut message = unsafe { mem::zeroed::<libc::msghdr>() };
    message.msg_iov = &mut iov;
    message.msg_iovlen = 1;
    message.msg_control = control.as_mut_ptr().cast();
    message.msg_controllen = message_control_length(control_bytes)?;
    loop {
        let read = unsafe { libc::recvmsg(stream.as_raw_fd(), &mut message, 0) };
        if read == 1 {
            break;
        }
        if read == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "descriptor sender closed",
            ));
        }
        if read > 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "descriptor marker has the wrong size",
            ));
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
    let mut received = Vec::new();
    let mut malformed = false;
    let mut header = unsafe { libc::CMSG_FIRSTHDR(&message) };
    while !header.is_null() {
        if unsafe {
            (*header).cmsg_level == libc::SOL_SOCKET && (*header).cmsg_type == libc::SCM_RIGHTS
        } {
            let base = unsafe { libc::CMSG_LEN(0) } as usize;
            let claimed = unsafe { (*header).cmsg_len } as usize;
            let control_start = message.msg_control as usize;
            let header_start = header as usize;
            let available = control_start
                .checked_add(message.msg_controllen as usize)
                .and_then(|end| end.checked_sub(header_start))
                .unwrap_or(0);
            let length = claimed.min(available);
            if claimed > available
                || length < base
                || !(length - base).is_multiple_of(mem::size_of::<libc::c_int>())
            {
                malformed = true;
            }
            if length >= base {
                let count = (length - base) / mem::size_of::<libc::c_int>();
                for index in 0..count {
                    let descriptor = unsafe {
                        ptr::read_unaligned(
                            libc::CMSG_DATA(header).cast::<libc::c_int>().add(index),
                        )
                    };
                    if descriptor >= 0 {
                        received.push(descriptor);
                    } else {
                        malformed = true;
                    }
                }
            }
        }
        header = unsafe { libc::CMSG_NXTHDR(&message, header) };
    }
    if marker != b'F'
        || message.msg_flags & (libc::MSG_CTRUNC | libc::MSG_TRUNC) != 0
        || malformed
        || received.len() != 1
    {
        for descriptor in received {
            unsafe { libc::close(descriptor) };
        }
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "descriptor transfer was malformed",
        ));
    }
    let descriptor = received.pop().expect("exactly one descriptor was checked");
    let owned = unsafe { OwnedFd::from_raw_fd(descriptor) };
    let flags = unsafe { libc::fcntl(owned.as_raw_fd(), libc::F_GETFD) };
    if flags < 0
        || unsafe { libc::fcntl(owned.as_raw_fd(), libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(owned)
}

#[cfg(target_vendor = "apple")]
fn message_control_length(bytes: usize) -> io::Result<libc::socklen_t> {
    libc::socklen_t::try_from(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "control buffer too large"))
}

#[cfg(not(target_vendor = "apple"))]
fn message_control_length(bytes: usize) -> io::Result<usize> {
    Ok(bytes)
}

#[cfg(all(test, target_vendor = "apple"))]
fn descriptor_control_header_length() -> libc::socklen_t {
    unsafe { libc::CMSG_LEN(mem::size_of::<libc::c_int>() as u32) }
}

#[cfg(all(test, not(target_vendor = "apple")))]
fn descriptor_control_header_length() -> usize {
    unsafe { libc::CMSG_LEN(mem::size_of::<libc::c_int>() as u32) as usize }
}

pub(crate) fn descriptor_is_read_only(descriptor: RawFd) -> io::Result<bool> {
    let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFL) };
    if flags < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(flags & libc::O_ACCMODE == libc::O_RDONLY)
    }
}

pub(crate) fn streams_are_distinct(left: &UnixStream, right: &UnixStream) -> io::Result<bool> {
    fn identity(descriptor: RawFd) -> io::Result<(libc::dev_t, libc::ino_t, libc::mode_t)> {
        let mut status = mem::MaybeUninit::<libc::stat>::zeroed();
        if unsafe { libc::fstat(descriptor, status.as_mut_ptr()) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let status = unsafe { status.assume_init() };
        Ok((status.st_dev, status.st_ino, status.st_mode))
    }
    let left = identity(left.as_raw_fd())?;
    let right = identity(right.as_raw_fd())?;
    Ok(left.2 & libc::S_IFMT == libc::S_IFSOCK
        && right.2 & libc::S_IFMT == libc::S_IFSOCK
        && (left.0, left.1) != (right.0, right.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_plugin_contract::{
        OperationControlMessageV1, OperationFrameHeaderV1, OperationFrameLaneV1,
        managed_operation_protocol_policy_v1, read_operation_frame, write_operation_frame,
    };
    use std::fs::File;
    use std::io::{Read, Write};
    use std::time::Duration;

    #[test]
    fn descriptor_transfer_sets_cloexec_and_preserves_read_only_access() {
        let temp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(temp.path(), b"descriptor").unwrap();
        let source = File::open(temp.path()).unwrap();
        let (sender, receiver) = UnixStream::pair().unwrap();
        send_descriptor(&sender, source.as_raw_fd()).unwrap();
        let received = receive_descriptor(&receiver).unwrap();
        assert!(descriptor_is_read_only(received.as_raw_fd()).unwrap());
        let flags = unsafe { libc::fcntl(received.as_raw_fd(), libc::F_GETFD) };
        assert_ne!(flags & libc::FD_CLOEXEC, 0);
        let mut received = File::from(received);
        let mut bytes = Vec::new();
        received.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"descriptor");
    }

    #[test]
    fn physical_lanes_reject_two_handles_for_one_socket() {
        let (first, peer) = UnixStream::pair().unwrap();
        let duplicate = first.try_clone().unwrap();
        assert!(!streams_are_distinct(&first, &duplicate).unwrap());
        let (second, _second_peer) = UnixStream::pair().unwrap();
        assert!(streams_are_distinct(&first, &second).unwrap());
        drop(peer);
    }

    #[test]
    fn saturated_data_socket_does_not_consume_control_lane_capacity() {
        let (mut data_sender, data_receiver) = UnixStream::pair().unwrap();
        data_sender
            .set_write_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let blocked = std::thread::spawn(move || {
            let chunk = vec![0_u8; 1024 * 1024];
            while data_sender.write_all(&chunk).is_ok() {}
        });
        let (mut control_sender, mut control_receiver) = UnixStream::pair().unwrap();
        let policy = managed_operation_protocol_policy_v1();
        let payload = serde_json::to_vec(&OperationControlMessageV1::Cancel {
            cancellation_nonce: "cancel-1".into(),
        })
        .unwrap();
        write_operation_frame(
            &mut control_sender,
            OperationFrameHeaderV1::control(1, 9, 0),
            &payload,
            &policy,
        )
        .unwrap();
        let (_, received) = read_operation_frame(
            &mut control_receiver,
            OperationFrameLaneV1::Control,
            1,
            &policy,
        )
        .unwrap();
        assert_eq!(received, payload);
        drop(data_receiver);
        blocked.join().unwrap();
    }
}
