//! The Host's end of the descriptor lane (ADR-0165). Each local source grant
//! an Open carries names a descriptor the Host opened and sent here first:
//! one `AF_UNIX` datagram whose only bytes are a fresh ticket and whose only
//! right is the descriptor. The Worker holds it until the Open claims it.

use std::ffi::CString;
use std::fs::File;
use std::io::{self, IoSlice};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixDatagram;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};

pub(crate) mod control_retired;

/// How long a send waits for the Worker to drain a full lane.
const SEND_DEADLINE: Duration = Duration::from_secs(2);

/// Preserve the native selection's literal basename. Only its parent is
/// canonicalized; the final component is opened no-follow and identity checked.
/// This observation does not acquire a file lease or satisfy a lease policy.
pub fn open_selected_standalone_file(path: &Path) -> io::Result<(PathBuf, File)> {
    open_selected_file_observing(path, || {})
}

fn open_selected_file_observing(
    path: &Path,
    after_observation: impl FnOnce(),
) -> io::Result<(PathBuf, File)> {
    let refused = || io::Error::other("selected source changed or is not a regular file");
    let observed = std::fs::symlink_metadata(path)?;
    if observed.file_type().is_symlink() || !observed.is_file() {
        return Err(refused());
    }
    let name = path.file_name().ok_or_else(refused)?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    after_observation();
    let canonical = parent.canonicalize()?.join(name);
    let descriptor = open_without_links(&canonical, false)?;
    let actual = descriptor.metadata()?;
    if actual.dev() != observed.dev() || actual.ino() != observed.ino() {
        return Err(refused());
    }
    Ok((canonical, descriptor))
}

/// Open the absolute `path` component by component from `/`, following no
/// symbolic link anywhere on it, as a directory or as a regular file. A
/// canonical path has no link, so one met here was put there since the path
/// was resolved, and the open fails instead of following it.
pub fn open_without_links(path: &Path, directory: bool) -> io::Result<File> {
    let refused = || io::Error::new(io::ErrorKind::InvalidInput, "not a canonical path");
    let mut components = path.components();
    if components.next() != Some(Component::RootDir) {
        return Err(refused());
    }
    let names = components
        .map(|component| match component {
            Component::Normal(name) => CString::new(name.as_bytes()).ok(),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(refused)?;
    let root = CString::new("/").expect("static path has no NUL");
    let opened = unsafe {
        libc::open(
            root.as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC | libc::O_DIRECTORY,
        )
    };
    if opened < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut current = unsafe { File::from_raw_fd(opened) };
    for (index, name) in names.iter().enumerate() {
        let last = index + 1 == names.len();
        // A file opens without waiting on a FIFO's writer.
        let kind = if last && !directory {
            libc::O_NONBLOCK
        } else {
            libc::O_DIRECTORY
        };
        let opened = unsafe {
            libc::openat(
                current.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | kind,
            )
        };
        if opened < 0 {
            return Err(io::Error::last_os_error());
        }
        current = unsafe { File::from_raw_fd(opened) };
    }
    let metadata = current.metadata()?;
    if metadata.is_dir() == directory && (directory || metadata.is_file()) {
        Ok(current)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the source is not of its kind",
        ))
    }
}

/// A fresh ticket: 16 random bytes in lowercase hexadecimal.
pub(crate) fn mint_ticket() -> io::Result<String> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| io::Error::other("no randomness"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Send `descriptor` under `ticket`. The kernel holds its own reference
/// from here, so the caller may close its copy at once.
pub(crate) fn send(
    lane: &UnixDatagram,
    ticket: &str,
    descriptor: BorrowedFd<'_>,
) -> io::Result<()> {
    match send_checked(lane, ticket, descriptor, || {
        Ok::<_, std::convert::Infallible>(())
    }) {
        Ok(()) => Ok(()),
        Err(CheckedSendError::Io(error)) => Err(error),
        Err(CheckedSendError::Check(impossible)) => match impossible {},
    }
}

pub(crate) enum CheckedSendError<E> {
    /// No successful send occurred; each earlier attempt returned would-block.
    Check(E),
    /// A transport error or partial result retains the existing epoch fence.
    Io(io::Error),
}

pub(crate) fn send_checked<E>(
    lane: &UnixDatagram,
    ticket: &str,
    descriptor: BorrowedFd<'_>,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<(), CheckedSendError<E>> {
    send_observing(lane, ticket, descriptor, checkpoint, send_once, || {
        std::thread::sleep(Duration::from_millis(5));
    })
}

fn send_once(lane: &UnixDatagram, ticket: &str, descriptor: BorrowedFd<'_>) -> io::Result<usize> {
    let rights = [descriptor];
    let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if !control.push(SendAncillaryMessage::ScmRights(&rights)) {
        return Err(io::Error::other("descriptor does not fit its message"));
    }
    sendmsg(
        lane,
        &[IoSlice::new(ticket.as_bytes())],
        &mut control,
        SendFlags::DONTWAIT,
    )
    .map_err(Into::into)
}

pub(crate) fn send_observing<E>(
    lane: &UnixDatagram,
    ticket: &str,
    descriptor: BorrowedFd<'_>,
    mut checkpoint: impl FnMut() -> Result<(), E>,
    mut attempt: impl FnMut(&UnixDatagram, &str, BorrowedFd<'_>) -> io::Result<usize>,
    mut wait: impl FnMut(),
) -> Result<(), CheckedSendError<E>> {
    let deadline = Instant::now() + SEND_DEADLINE;
    loop {
        // Run after lane-lock acquisition and after every failed attempt/wait.
        // A successful send is terminal, so Check can never hide sent rights.
        checkpoint().map_err(CheckedSendError::Check)?;
        if Instant::now() >= deadline {
            return Err(CheckedSendError::Io(io::Error::new(
                io::ErrorKind::TimedOut,
                "descriptor send deadline",
            )));
        }
        match attempt(lane, ticket, descriptor) {
            Ok(sent) if sent == ticket.len() => return Ok(()),
            Ok(_) => {
                return Err(CheckedSendError::Io(io::Error::other(
                    "descriptor ticket was cut",
                )));
            }
            // A full lane drains as the Worker claims; wait for it briefly.
            Err(error)
                if matches!(error.raw_os_error(), Some(libc::ENOBUFS | libc::EAGAIN))
                    && Instant::now() < deadline =>
            {
                wait();
            }
            Err(error) => return Err(CheckedSendError::Io(error)),
        }
    }
}

pub(crate) fn native_pregrant_send_layouts() -> [std::alloc::Layout; 4] {
    [
        std::alloc::Layout::new::<[BorrowedFd<'static>; 1]>(),
        std::alloc::Layout::new::<[MaybeUninit<u8>; rustix::cmsg_space!(ScmRights(1))]>(),
        std::alloc::Layout::new::<SendAncillaryBuffer<'static, 'static, 'static>>(),
        std::alloc::Layout::new::<[IoSlice<'static>; 1]>(),
    ]
}

pub(crate) fn send_native_pregrant(
    lane: &UnixDatagram,
    frame: &[u8; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES],
    descriptor: BorrowedFd<'_>,
) -> io::Result<()> {
    let rights = [descriptor];
    let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if !control.push(SendAncillaryMessage::ScmRights(&rights)) {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let sent = sendmsg(
        lane,
        &[IoSlice::new(frame)],
        &mut control,
        SendFlags::DONTWAIT,
    )
    .map_err(io::Error::from)?;
    if sent != frame.len() {
        return Err(io::Error::from(io::ErrorKind::WriteZero));
    }
    Ok(())
}

pub(crate) fn native_base_send_layouts() -> [std::alloc::Layout; 2] {
    [
        std::alloc::Layout::new::<SendAncillaryBuffer<'static, 'static, 'static>>(),
        std::alloc::Layout::new::<[IoSlice<'static>; 1]>(),
    ]
}
pub(crate) fn send_native_base(
    lane: &UnixDatagram,
    frame: &[u8; prisena_format_plugin_contract::connection_control_base::FRAME_BYTES],
) -> io::Result<()> {
    let mut empty = [];
    let mut control = SendAncillaryBuffer::new(&mut empty);
    let sent = sendmsg(
        lane,
        &[IoSlice::new(frame)],
        &mut control,
        SendFlags::DONTWAIT,
    )
    .map_err(io::Error::from)?;
    if sent != frame.len() {
        return Err(io::Error::from(io::ErrorKind::WriteZero));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs::File;
    use std::io::IoSliceMut;
    use std::os::fd::AsFd;

    use rustix::io::Errno;
    use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};

    use super::*;

    #[test]
    fn retries_check_the_same_absolute_deadline_before_committing_a_datagram() {
        let (host, receiver) = UnixDatagram::pair().unwrap();
        receiver.set_nonblocking(true).unwrap();
        let file = File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
        let now = Instant::now();
        let deadline = now + Duration::from_secs(1);
        let clock = Cell::new(now);
        let attempts = Cell::new(0);
        let result = send_observing(
            &host,
            "0123456789abcdef0123456789abcdef",
            file.as_fd(),
            || {
                if clock.get() >= deadline {
                    Err("expired")
                } else {
                    Ok(())
                }
            },
            |_, _, _| {
                attempts.set(attempts.get() + 1);
                Err(io::Error::from_raw_os_error(libc::EAGAIN))
            },
            || clock.set(deadline),
        );
        assert!(matches!(result, Err(CheckedSendError::Check("expired"))));
        assert_eq!(attempts.get(), 1);
        assert_eq!(
            receiver.recv(&mut [0; 64]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        // The same lane accepts a later independently admitted delivery.
        send(&host, "fedcba9876543210fedcba9876543210", file.as_fd()).unwrap();
        assert_eq!(receiver.recv(&mut [0; 64]).unwrap(), 32);
    }

    #[test]
    fn a_selected_file_canonicalizes_its_parent_and_never_a_leaf_alias() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        let real = root.join("real");
        std::fs::create_dir(&real).unwrap();
        let selected = real.join("selected.db");
        std::fs::write(&selected, b"selected").unwrap();
        std::os::unix::fs::symlink(&real, root.join("parent-alias")).unwrap();
        let (path, descriptor) =
            open_selected_standalone_file(&root.join("parent-alias/selected.db")).unwrap();
        assert_eq!(path, selected);
        assert_eq!(
            descriptor.metadata().unwrap().ino(),
            selected.metadata().unwrap().ino()
        );
        std::os::unix::fs::symlink(&selected, real.join("leaf-alias.db")).unwrap();
        assert!(open_selected_standalone_file(&real.join("leaf-alias.db")).is_err());
    }

    #[test]
    fn a_selection_race_cannot_launder_a_leaf_alias_or_replacement_basename() {
        for linked in [true, false] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path().canonicalize().unwrap();
            let selected = root.join("selected.db");
            let other = root.join("other.db");
            std::fs::write(&selected, b"selected").unwrap();
            std::fs::write(&other, b"other").unwrap();
            assert!(
                open_selected_file_observing(&selected, || {
                    std::fs::rename(&selected, root.join("previous.db")).unwrap();
                    if linked {
                        std::os::unix::fs::symlink(&other, &selected).unwrap();
                    } else {
                        std::fs::write(&selected, b"replacement").unwrap();
                    }
                })
                .is_err()
            );
            assert_eq!(std::fs::read(&other).unwrap(), b"other");
        }
    }

    #[test]
    fn a_source_opens_only_on_a_path_without_links() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("table")).unwrap();
        std::fs::write(root.join("table/data.parquet"), b"data").unwrap();
        std::os::unix::fs::symlink(root.join("table"), root.join("linked")).unwrap();
        std::os::unix::fs::symlink(root.join("table/data.parquet"), root.join("file-link"))
            .unwrap();
        assert!(open_without_links(&root.join("table/data.parquet"), false).is_ok());
        assert!(open_without_links(&root.join("table"), true).is_ok());
        for (path, directory) in [
            (root.join("linked/data.parquet"), false),
            (root.join("file-link"), false),
            (root.join("linked"), true),
            (root.join("table"), false),
            (root.join("table/data.parquet"), true),
            (root.join("table/../table/data.parquet"), false),
            (Path::new("table/data.parquet").to_owned(), false),
        ] {
            assert!(
                open_without_links(&path, directory).is_err(),
                "{}",
                path.display()
            );
        }
    }

    #[test]
    fn a_delivery_is_its_ticket_and_one_descriptor() {
        let (host, worker) = UnixDatagram::pair().unwrap();
        let ticket = mint_ticket().unwrap();
        assert!(prisena_format_plugin_contract::grpc::valid_descriptor_ticket(&ticket));
        assert_ne!(ticket, mint_ticket().unwrap());
        let file = File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
        send(&host, &ticket, file.as_fd()).unwrap();
        let mut payload = [0_u8; 64];
        let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(2))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let received = recvmsg(
            &worker,
            &mut [IoSliceMut::new(&mut payload)],
            &mut control,
            RecvFlags::empty(),
        )
        .unwrap();
        assert_eq!(&payload[..received.bytes], ticket.as_bytes());
        let rights = control
            .drain()
            .flat_map(|message| match message {
                RecvAncillaryMessage::ScmRights(rights) => rights.collect::<Vec<_>>(),
                _ => Vec::new(),
            })
            .collect::<Vec<_>>();
        assert_eq!(rights.len(), 1);
        let delivered = File::from(rights.into_iter().next().unwrap());
        assert_eq!(
            delivered.metadata().unwrap().len(),
            file.metadata().unwrap().len()
        );
    }

    #[test]
    fn a_blocking_descriptor_lane_has_a_bounded_send_under_real_backpressure() {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "descriptor_lane::tests::blocking_descriptor_lane_backpressure_child",
                "--ignored",
                "--nocapture",
            ])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut timed_out = false;
        let mut wait_error = None;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Ok(None) => {
                    let _ = child.kill();
                    timed_out = true;
                    break;
                }
                Err(error) => {
                    let _ = child.kill();
                    wait_error = Some(error);
                    break;
                }
            }
        }
        let output = child.wait_with_output().unwrap();
        assert!(
            !timed_out && wait_error.is_none() && output.status.success(),
            "descriptor send exceeded watchdog={timed_out}, wait_error={wait_error:?}, status={}\n{}{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    #[ignore = "subprocess fixture for the real blocking descriptor-send watchdog"]
    fn blocking_descriptor_lane_backpressure_child() {
        use std::os::unix::fs::MetadataExt;

        let (host, worker) = UnixDatagram::pair().unwrap();
        let assert_blocking = |lane: &UnixDatagram| {
            let flags = unsafe { libc::fcntl(lane.as_raw_fd(), libc::F_GETFL) };
            assert_ne!(flags, -1);
            assert_eq!(flags & libc::O_NONBLOCK, 0);
        };
        assert_blocking(&host);
        assert_blocking(&worker);

        const FILLER: [u8; 32] = [b'x'; 32];
        let mut fillers = 0;
        loop {
            let mut space = [];
            let mut control = SendAncillaryBuffer::new(&mut space);
            match sendmsg(
                &host,
                &[IoSlice::new(&FILLER)],
                &mut control,
                SendFlags::DONTWAIT,
            ) {
                Ok(sent) => {
                    assert_eq!(sent, FILLER.len());
                    fillers += 1;
                    assert!(fillers < 16_384, "kernel queue did not fill");
                }
                Err(Errno::AGAIN | Errno::NOBUFS) => break,
                Err(error) => panic!("could not fill descriptor lane: {error}"),
            }
        }
        assert!(fillers > 0);
        assert_blocking(&host);
        let source = File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
        let refused_ticket = mint_ticket().unwrap();
        let started = Instant::now();
        let error = send(&host, &refused_ticket, source.as_fd()).unwrap_err();
        assert!(
            error.kind() == io::ErrorKind::TimedOut
                || matches!(error.raw_os_error(), Some(libc::EAGAIN | libc::ENOBUFS)),
            "unexpected bounded-send refusal: {error}"
        );
        assert!(started.elapsed() >= SEND_DEADLINE);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_blocking(&host);

        let receive = || {
            let mut payload = [0_u8; 64];
            let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(2))];
            let mut control = RecvAncillaryBuffer::new(&mut space);
            let received = recvmsg(
                &worker,
                &mut [IoSliceMut::new(&mut payload)],
                &mut control,
                RecvFlags::DONTWAIT,
            )?;
            let rights = control
                .drain()
                .flat_map(|message| match message {
                    RecvAncillaryMessage::ScmRights(rights) => rights.collect::<Vec<_>>(),
                    _ => Vec::new(),
                })
                .collect::<Vec<_>>();
            Ok::<_, Errno>((payload[..received.bytes].to_vec(), rights))
        };
        for _ in 0..fillers {
            let (payload, rights) = receive().unwrap();
            assert_eq!(payload, FILLER);
            assert!(rights.is_empty(), "timed-out send delivered a source right");
        }
        assert!(matches!(receive(), Err(Errno::AGAIN)));
        assert_blocking(&host);
        assert_blocking(&worker);

        let ticket = mint_ticket().unwrap();
        send(&host, &ticket, source.as_fd()).unwrap();
        let (payload, mut rights) = receive().unwrap();
        assert_eq!(payload, ticket.as_bytes());
        assert_eq!(rights.len(), 1);
        let delivered = File::from(rights.pop().unwrap());
        let original = source.metadata().unwrap();
        let received = delivered.metadata().unwrap();
        assert_eq!(
            (received.dev(), received.ino()),
            (original.dev(), original.ino())
        );
        assert!(matches!(receive(), Err(Errno::AGAIN)));
        assert_blocking(&host);
    }
}
