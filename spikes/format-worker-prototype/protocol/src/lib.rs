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
pub const VERSION: u32 = 4;
pub const MAX_FRAME: usize = 8 * 1024 * 1024;
pub const MAX_RANGE: u64 = 1024 * 1024;
pub const MAX_FILE: u64 = 128 * 1024 * 1024;
pub const MAX_READ_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_READ_CALLS: u64 = 100_000;
pub const MAX_SQL: usize = 16 * 1024;

fn deserialize_current_version<'de, D>(deserializer: D) -> std::result::Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let version = u32::deserialize(deserializer)?;
    if version == VERSION {
        Ok(version)
    } else {
        Err(serde::de::Error::custom(format_args!(
            "protocol version {version} does not match {VERSION}"
        )))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ExperimentLimits {
    pub max_file_bytes: u64,
    pub max_read_bytes: u64,
    pub max_read_calls: u64,
    pub operation_timeout_secs: u64,
    pub socket_timeout_secs: u64,
    pub memory_bytes: usize,
}

impl ExperimentLimits {
    pub const SMALL: Self = Self {
        max_file_bytes: MAX_FILE,
        max_read_bytes: MAX_READ_BYTES,
        max_read_calls: MAX_READ_CALLS,
        operation_timeout_secs: 30,
        socket_timeout_secs: 30,
        memory_bytes: 256 * 1024 * 1024,
    };
    pub const MULTI_GB: Self = Self {
        max_file_bytes: 4 * 1024 * 1024 * 1024,
        max_read_bytes: 32 * 1024 * 1024 * 1024,
        max_read_calls: 1_000_000,
        operation_timeout_secs: 600,
        socket_timeout_secs: 600,
        memory_bytes: 256 * 1024 * 1024,
    };
    pub fn validate(self) -> Result<()> {
        if self != Self::SMALL && self != Self::MULTI_GB {
            return Err("unknown experiment limit preset".into());
        }
        Ok(())
    }
}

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
    if !m.is_file() {
        return Err("expected a regular file".into());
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

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum ObjectBinding {
    Present {
        object_id: String,
        revision: Revision,
    },
    Missing {
        observation_id: String,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BindingRole {
    SelectionOnly,
    QueryRequired,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ClosureReport {
    pub present_objects: u64,
    pub missing_observations: u64,
    pub query_objects: u64,
    pub selection_objects: u64,
    pub bound_bytes: u64,
    pub digest: String,
    pub max_objects: u64,
    pub max_range_bytes: u64,
    pub max_read_calls: u64,
    pub max_read_bytes: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ObjectErrorCode {
    InvalidRequest,
    AuthorityRejected,
    SourceChanged,
    BudgetExceeded,
    Internal,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PaimonQuickLookSubject {
    Target { row_filter: Option<String> },
    Partition { partition_reference: String },
    Bucket { bucket_coordinate_reference: String },
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickLookDetail {
    Folded,
    All,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PaimonChildView {
    ParquetRowGroups,
    OrcStripes,
    AvroBlocks,
}

impl Reads {
    pub fn check(&self, length: u64) -> Result<()> {
        self.check_with_limits(length, ExperimentLimits::SMALL)
    }

    pub fn check_with_limits(&self, length: u64, limits: ExperimentLimits) -> Result<()> {
        if length == 0
            || length > MAX_RANGE
            || self.calls >= limits.max_read_calls
            || self
                .bytes
                .checked_add(length)
                .is_none_or(|v| v > limits.max_read_bytes)
        {
            return Err("source read budget exceeded".into());
        }
        Ok(())
    }

    /// Record a fully delivered bounded range after its I/O succeeds. The
    /// single-reader owner checks before I/O, so no reservation can race this.
    pub fn delivered(&mut self, length: u64) -> Result<()> {
        self.delivered_with_limits(length, ExperimentLimits::SMALL)
    }
    pub fn delivered_with_limits(&mut self, length: u64, limits: ExperimentLimits) -> Result<()> {
        self.check_with_limits(length, limits)?;
        self.calls += 1;
        self.bytes += length;
        Ok(())
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum HostMessage {
    OpenPaimon {
        #[serde(deserialize_with = "deserialize_current_version")]
        version: u32,
        limits: ExperimentLimits,
    },
    Open {
        #[serde(deserialize_with = "deserialize_current_version")]
        version: u32,
        format: String,
        mode: Mode,
        revision: Revision,
        limits: ExperimentLimits,
    },
    RowGroups {
        offset: usize,
        limit: usize,
    },
    CsvColumns {
        offset: usize,
        limit: usize,
    },
    Query {
        request_id: u64,
        sql: String,
        hold_after_bytes: Option<u64>,
    },
    Cancel {
        request_id: u64,
    },
    Range {
        length: u64,
    },
    ObjectBound {
        relative_key: String,
        binding: ObjectBinding,
    },
    ObjectRange {
        object_id: String,
        offset: u64,
        length: u64,
    },
    ObjectDescriptor {
        object_id: String,
        revision: Revision,
    },
    ClosureFrozen {
        report: ClosureReport,
    },
    ObjectError {
        code: ObjectErrorCode,
        message: String,
    },
    PaimonCurrent {},
    PaimonManifests {
        offset: usize,
        limit: usize,
    },
    PaimonEntries {
        manifest: String,
        offset: usize,
        limit: usize,
    },
    PaimonChild {
        file_reference: String,
        view: PaimonChildView,
        offset: usize,
        limit: usize,
    },
    PaimonQuickLook {
        subject: PaimonQuickLookSubject,
        detail: QuickLookDetail,
    },
    Shutdown {},
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkerMessage {
    Hello {
        #[serde(deserialize_with = "deserialize_current_version")]
        version: u32,
        formats: Vec<String>,
        build: String,
    },
    Opened {
        algorithm: String,
        read_unit: String,
        local_io: Value,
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
    CsvColumns {
        page: Value,
        reads: Reads,
        elapsed_micros: u64,
    },
    Query {
        request_id: u64,
        result: Value,
        reads: Reads,
        elapsed_micros: u64,
    },
    QueryStarted {
        request_id: u64,
    },
    QueryFailed {
        request_id: u64,
        message: String,
        reads: Reads,
        ownership: Value,
        runtime_dropped: bool,
        joined: bool,
        elapsed_micros: u64,
    },
    QueryProgress {
        request_id: u64,
        reads: Reads,
        ownership: Value,
    },
    CancelAccepted {
        request_id: u64,
        reads: Reads,
        ownership: Value,
    },
    CancelRejected {
        request_id: u64,
        reason: String,
    },
    Cancelled {
        request_id: u64,
        reads: Reads,
        ownership: Value,
        runtime_dropped: bool,
        joined: bool,
        elapsed_micros: u64,
    },
    Read {
        offset: u64,
        length: u64,
    },
    BindObject {
        relative_key: String,
        role: BindingRole,
    },
    ReadObject {
        object_id: String,
        offset: u64,
        length: u64,
    },
    AcquireObject {
        object_id: String,
    },
    FreezeObjects {},
    PaimonProjection {
        view: String,
        evidence: Value,
        reads: Reads,
    },
    Error {
        message: String,
    },
    Bye {},
}

pub fn configure(stream: &UnixStream, limits: ExperimentLimits) -> Result<()> {
    limits.validate()?;
    stream.set_read_timeout(Some(Duration::from_secs(limits.socket_timeout_secs)))?;
    stream.set_write_timeout(Some(Duration::from_secs(limits.socket_timeout_secs)))?;
    Ok(())
}

/// Idle is not an operation: poll without a deadline, then receive the full
/// frame under the configured socket timeout. There is only one framed reader
/// on this endpoint. Socket shutdown wakes poll for the owning thread's join.
pub fn receive_idle<T: DeserializeOwned>(stream: &mut UnixStream) -> Result<T> {
    let mut descriptor = libc::pollfd {
        fd: stream.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        let ready = unsafe { libc::poll(&mut descriptor, 1, -1) };
        if ready > 0 {
            return receive(stream);
        }
        if ready < 0 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error.into());
            }
        }
    }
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
    fn table_protocol_requires_typed_roles_views_and_observations() {
        for payload in [
            r#"{"type":"bind_object","relative_key":"snapshot/LATEST","selection_only":true}"#,
            r#"{"type":"bind_object","relative_key":"snapshot/LATEST","role":"write"}"#,
            r#"{"type":"validate_objects"}"#,
        ] {
            assert!(serde_json::from_str::<WorkerMessage>(payload).is_err());
        }
        for payload in [
            r#"{"type":"paimon_child","file_reference":"file-1","view":"path","offset":0,"limit":1}"#,
            r#"{"type":"paimon_quick_look"}"#,
            r#"{"type":"object_bound","relative_key":"missing","binding":{"status":"missing"}}"#,
            r#"{"type":"open_paimon","version":4,"path":"/host/table"}"#,
        ] {
            assert!(serde_json::from_str::<HostMessage>(payload).is_err());
        }
    }
    #[test]
    fn rejects_mixed_v3_v4_endpoints() {
        let revision = Revision {
            device: 1,
            inode: 2,
            bytes: 3,
            modified_seconds: 4,
            modified_nanos: 5,
            changed_seconds: 6,
            changed_nanos: 7,
        };
        for current in [
            HostMessage::Open {
                version: VERSION,
                format: "parquet".into(),
                mode: Mode::Descriptor,
                revision,
                limits: ExperimentLimits::SMALL,
            },
            HostMessage::OpenPaimon {
                version: VERSION,
                limits: ExperimentLimits::SMALL,
            },
        ] {
            let mut value = serde_json::to_value(current).unwrap();
            assert!(serde_json::from_value::<HostMessage>(value.clone()).is_ok());
            value["version"] = (VERSION - 1).into();
            assert!(serde_json::from_value::<HostMessage>(value).is_err());
        }

        let mut hello = serde_json::to_value(WorkerMessage::Hello {
            version: VERSION,
            formats: vec!["paimon".into()],
            build: "test".into(),
        })
        .unwrap();
        assert!(serde_json::from_value::<WorkerMessage>(hello.clone()).is_ok());
        hello["version"] = (VERSION - 1).into();
        assert!(serde_json::from_value::<WorkerMessage>(hello).is_err());
    }
    #[test]
    fn failed_query_terminal_roundtrips_and_requires_complete_fields() {
        let value = serde_json::json!({"type":"query_failed","request_id":7,"message":"SQL rejected","reads":{"calls":3,"bytes":48},"ownership":{"reads":{"active":0},"work":{"active":0},"heldReads":0},"runtime_dropped":true,"joined":true,"elapsed_micros":100});
        let decoded: WorkerMessage = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), value);
        for field in [
            "request_id",
            "reads",
            "ownership",
            "joined",
            "runtime_dropped",
            "message",
        ] {
            let mut missing = value.clone();
            missing.as_object_mut().unwrap().remove(field);
            assert!(
                serde_json::from_value::<WorkerMessage>(missing).is_err(),
                "{field}"
            );
        }
        let mut unknown = value;
        unknown["path"] = "/host/source".into();
        assert!(serde_json::from_value::<WorkerMessage>(unknown).is_err());
    }
    #[test]
    fn idle_wait_survives_socket_timeout_but_partial_frame_remains_bounded() {
        let (mut writer, mut reader) = UnixStream::pair().unwrap();
        reader
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let owner = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(80));
            send(&mut writer, &HostMessage::Shutdown {}).unwrap();
        });
        assert!(matches!(
            receive_idle::<HostMessage>(&mut reader).unwrap(),
            HostMessage::Shutdown {}
        ));
        owner.join().unwrap();

        let (mut writer, mut reader) = UnixStream::pair().unwrap();
        reader
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        writer.write_all(&[0]).unwrap();
        assert!(receive_idle::<HostMessage>(&mut reader).is_err());

        let (_writer, mut reader) = UnixStream::pair().unwrap();
        let stop = reader.try_clone().unwrap();
        let owner = std::thread::spawn(move || receive_idle::<HostMessage>(&mut reader));
        stop.shutdown(std::net::Shutdown::Read).unwrap();
        assert!(owner.join().unwrap().is_err());
    }
    #[test]
    fn caps_ranges_and_cumulative_reads() {
        let mut stats = Reads::default();
        assert!(stats.delivered(0).is_err());
        assert!(stats.delivered(MAX_RANGE + 1).is_err());
        stats.bytes = MAX_READ_BYTES;
        assert!(stats.delivered(1).is_err());
    }

    #[test]
    fn large_experiment_is_an_exact_opt_in_and_preserves_small_defaults() {
        let small = ExperimentLimits::SMALL;
        assert_eq!(small.max_file_bytes, 128 * 1024 * 1024);
        assert_eq!(small.socket_timeout_secs, 30);
        assert_eq!(small.operation_timeout_secs, 30);
        let large: ExperimentLimits =
            serde_json::from_value(serde_json::to_value(ExperimentLimits::MULTI_GB).unwrap())
                .unwrap();
        assert!(large.max_file_bytes >= 2 * 1024 * 1024 * 1024);
        assert!(large.socket_timeout_secs > 30);
        assert!(large.validate().is_ok());
        let mut undeclared = small;
        undeclared.socket_timeout_secs += 1;
        assert!(undeclared.validate().is_err());
    }
}
