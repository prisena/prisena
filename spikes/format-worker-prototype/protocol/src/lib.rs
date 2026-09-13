//! Throwaway, first-party process protocol. This is not a sandbox or stable SDK.
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub const VERSION: u32 = 1;
pub const MAX_FRAME: usize = 8 * 1024 * 1024;
pub const MAX_RANGE: u64 = 1024 * 1024;
pub const MAX_FILE: u64 = 128 * 1024 * 1024;
pub const MAX_READ_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_READ_CALLS: u64 = 100_000;
pub const MAX_SQL: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Descriptor,
    Proxy,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    pub device: u64,
    pub inode: u64,
    pub bytes: u64,
    pub modified_seconds: i64,
    pub modified_nanos: i64,
    pub changed_seconds: i64,
    pub changed_nanos: i64,
}

pub fn revision(file: &File) -> Result<Revision> {
    let m = file.metadata()?;
    if !m.is_file() || m.len() > MAX_FILE {
        return Err("expected a regular file within 128 MiB".into());
    }
    Ok(Revision {
        device: m.dev(),
        inode: m.ino(),
        bytes: m.len(),
        modified_seconds: m.mtime(),
        modified_nanos: m.mtime_nsec(),
        changed_seconds: m.ctime(),
        changed_nanos: m.ctime_nsec(),
    })
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Reads {
    pub calls: u64,
    pub bytes: u64,
}

impl Reads {
    pub fn check(&self, length: u64) -> Result<()> {
        if length == 0
            || length > MAX_RANGE
            || self.calls >= MAX_READ_CALLS
            || self
                .bytes
                .checked_add(length)
                .is_none_or(|v| v > MAX_READ_BYTES)
        {
            return Err("source read budget exceeded".into());
        }
        Ok(())
    }

    /// Record a fully delivered bounded range after its I/O succeeds. The
    /// single-reader owner checks before I/O, so no reservation can race this.
    pub fn delivered(&mut self, length: u64) -> Result<()> {
        self.check(length)?;
        self.calls += 1;
        self.bytes += length;
        Ok(())
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum HostMessage {
    Open {
        version: u32,
        format: String,
        mode: Mode,
        revision: Revision,
    },
    RowGroups {
        offset: usize,
        limit: usize,
    },
    Query {
        sql: String,
    },
    Range {
        length: u64,
    },
    Shutdown {},
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkerMessage {
    Hello {
        version: u32,
        formats: Vec<String>,
        build: String,
    },
    Opened {
        overview: Value,
        counts: Value,
        reads: Reads,
        elapsed_micros: u64,
    },
    RowGroups {
        page: Value,
        reads: Reads,
        elapsed_micros: u64,
    },
    Query {
        result: Value,
        reads: Reads,
        elapsed_micros: u64,
    },
    Read {
        offset: u64,
        length: u64,
    },
    Error {
        message: String,
    },
    Bye {},
}

pub fn configure(stream: &UnixStream) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    Ok(())
}

struct BoundedBuffer(Vec<u8>);
impl Write for BoundedBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.0.len().saturating_add(bytes.len()) > MAX_FRAME {
            return Err(io::Error::other("protocol frame exceeded 8 MiB"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub fn send<T: Serialize>(stream: &mut UnixStream, value: &T) -> Result<()> {
    let mut out = BoundedBuffer(Vec::new());
    serde_json::to_writer(&mut out, value)?;
    stream.write_all(&(out.0.len() as u32).to_be_bytes())?;
    stream.write_all(&out.0)?;
    Ok(())
}

pub fn receive<T: DeserializeOwned>(stream: &mut UnixStream) -> Result<T> {
    let mut header = [0; 4];
    stream.read_exact(&mut header)?;
    let length = u32::from_be_bytes(header) as usize;
    if length == 0 || length > MAX_FRAME {
        return Err("invalid protocol frame length".into());
    }
    let mut bytes = vec![0; length];
    stream.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn read_bound(file: &File, bound: &Revision, offset: u64, length: u64) -> Result<Vec<u8>> {
    if length == 0
        || length > MAX_RANGE
        || offset
            .checked_add(length)
            .is_none_or(|end| end > bound.bytes)
    {
        return Err("range outside source capability".into());
    }
    if revision(file)? != *bound {
        return Err("source revision changed".into());
    }
    let mut bytes = vec![0; length as usize];
    file.read_exact_at(&mut bytes, offset)?;
    if revision(file)? != *bound {
        return Err("source revision changed during read".into());
    }
    Ok(bytes)
}

/// The marker and one descriptor travel with SCM_RIGHTS, after the Open frame.
/// The receive side deliberately uses no buffered reader that could eat it.
pub fn send_fd(stream: &UnixStream, fd: RawFd) -> Result<()> {
    let mut marker = [b'F'];
    let mut vector = libc::iovec {
        iov_base: marker.as_mut_ptr().cast(),
        iov_len: 1,
    };
    // usize alignment accommodates cmsghdr on both supported Unix targets.
    let mut control = [0usize; 8];
    unsafe {
        let mut msg: libc::msghdr = std::mem::zeroed();
        msg.msg_iov = &mut vector;
        msg.msg_iovlen = 1;
        msg.msg_control = control.as_mut_ptr().cast();
        msg.msg_controllen = libc::CMSG_SPACE(std::mem::size_of::<RawFd>() as _) as _;
        let cmsg = libc::CMSG_FIRSTHDR(&msg);
        (*cmsg).cmsg_level = libc::SOL_SOCKET;
        (*cmsg).cmsg_type = libc::SCM_RIGHTS;
        (*cmsg).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<RawFd>() as _) as _;
        std::ptr::write_unaligned(libc::CMSG_DATA(cmsg).cast::<RawFd>(), fd);
        if libc::sendmsg(stream.as_raw_fd(), &msg, 0) != 1 {
            return Err(io::Error::last_os_error().into());
        }
    }
    Ok(())
}

pub fn receive_fd(stream: &UnixStream) -> Result<File> {
    let mut marker = [0u8];
    let mut vector = libc::iovec {
        iov_base: marker.as_mut_ptr().cast(),
        iov_len: 1,
    };
    let mut control = [0usize; 8];
    unsafe {
        let mut msg: libc::msghdr = std::mem::zeroed();
        msg.msg_iov = &mut vector;
        msg.msg_iovlen = 1;
        msg.msg_control = control.as_mut_ptr().cast();
        msg.msg_controllen = std::mem::size_of_val(&control) as _;
        if libc::recvmsg(stream.as_raw_fd(), &mut msg, 0) != 1 {
            return Err(io::Error::last_os_error().into());
        }
        let mut files = Vec::new();
        let mut cmsg = libc::CMSG_FIRSTHDR(&msg);
        while !cmsg.is_null() {
            if (*cmsg).cmsg_level == libc::SOL_SOCKET && (*cmsg).cmsg_type == libc::SCM_RIGHTS {
                let bytes = ((*cmsg).cmsg_len as usize).saturating_sub(libc::CMSG_LEN(0) as usize);
                for index in 0..bytes / std::mem::size_of::<RawFd>() {
                    let fd =
                        std::ptr::read_unaligned(libc::CMSG_DATA(cmsg).cast::<RawFd>().add(index));
                    files.push(File::from_raw_fd(fd));
                }
            }
            cmsg = libc::CMSG_NXTHDR(&msg, cmsg);
        }
        if marker != [b'F'] || msg.msg_flags & libc::MSG_CTRUNC != 0 || files.len() != 1 {
            return Err("expected exactly one transferred descriptor".into());
        }
        let file = files.pop().ok_or("missing descriptor")?;
        let flags = libc::fcntl(file.as_raw_fd(), libc::F_GETFL);
        if flags < 0 || flags & libc::O_ACCMODE != libc::O_RDONLY {
            return Err("transferred descriptor must be read-only".into());
        }
        if libc::fcntl(file.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) < 0 {
            return Err(io::Error::last_os_error().into());
        }
        Ok(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn fixture() -> (Temp, File) {
        let path = std::env::temp_dir().join(format!(
            "prisena-worker-protocol-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut writable = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .unwrap();
        writable.write_all(b"capability").unwrap();
        (Temp(path), writable)
    }

    #[test]
    fn transfers_read_only_descriptor_and_rejects_writable_descriptor() {
        let (path, writable) = fixture();
        let mut readable = File::open(&path.0).unwrap();
        let (a, b) = UnixStream::pair().unwrap();
        send_fd(&a, readable.as_raw_fd()).unwrap();
        let mut received = receive_fd(&b).unwrap();
        let bound = revision(&readable).unwrap();
        assert_eq!(revision(&received).unwrap(), bound);
        assert_eq!(read_bound(&received, &bound, 0, 10).unwrap(), b"capability");
        assert_eq!(std::io::Seek::stream_position(&mut readable).unwrap(), 0);
        assert_eq!(std::io::Seek::stream_position(&mut received).unwrap(), 0);
        send_fd(&a, writable.as_raw_fd()).unwrap();
        assert!(receive_fd(&b).is_err());
    }

    #[test]
    fn rejects_source_mutation_and_out_of_capability_ranges() {
        let (path, writable) = fixture();
        let readable = File::open(&path.0).unwrap();
        let bound = revision(&readable).unwrap();
        assert!(read_bound(&readable, &bound, 10, 1).is_err());
        assert!(read_bound(&readable, &bound, u64::MAX, 1).is_err());
        writable.set_len(9).unwrap();
        assert!(read_bound(&readable, &bound, 0, 1).is_err());
    }
    #[test]
    fn rejects_unknown_messages_fields_and_oversized_frames() {
        assert!(serde_json::from_str::<HostMessage>(r#"{"type":"write"}"#).is_err());
        assert!(
            serde_json::from_str::<HostMessage>(r#"{"type":"shutdown","path":"/tmp/x"}"#).is_err()
        );
        let (mut a, mut b) = UnixStream::pair().unwrap();
        a.write_all(&((MAX_FRAME + 1) as u32).to_be_bytes())
            .unwrap();
        assert!(receive::<HostMessage>(&mut b).is_err());
    }
    #[test]
    fn caps_ranges_and_cumulative_reads() {
        let mut stats = Reads::default();
        assert!(stats.delivered(0).is_err());
        assert!(stats.delivered(MAX_RANGE + 1).is_err());
        stats.bytes = MAX_READ_BYTES;
        assert!(stats.delivered(1).is_err());
    }
}
