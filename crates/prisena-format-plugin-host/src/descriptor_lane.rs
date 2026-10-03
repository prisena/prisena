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
use std::os::unix::net::UnixDatagram;
use std::path::{Component, Path};
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};

/// How long a send waits for the Worker to drain a full lane.
const SEND_DEADLINE: Duration = Duration::from_secs(2);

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
    let rights = [descriptor];
    let deadline = Instant::now() + SEND_DEADLINE;
    loop {
        let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        if !control.push(SendAncillaryMessage::ScmRights(&rights)) {
            return Err(io::Error::other("descriptor does not fit its message"));
        }
        match sendmsg(
            lane,
            &[IoSlice::new(ticket.as_bytes())],
            &mut control,
            SendFlags::empty(),
        ) {
            Ok(sent) if sent == ticket.len() => return Ok(()),
            Ok(_) => return Err(io::Error::other("descriptor ticket was cut")),
            // A full lane drains as the Worker claims; wait for it briefly.
            Err(Errno::NOBUFS | Errno::AGAIN) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::IoSliceMut;
    use std::os::fd::AsFd;

    use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};

    use super::*;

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
}
