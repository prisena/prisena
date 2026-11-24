use std::ffi::OsString;
use std::fmt;
use std::future::Future;
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::time::Instant;

use crate::{IoContext, SignInPermit};

pub const MAX_DIRECTORY_ENTRIES: u32 = 10_000;
const MAX_LOCATOR_BYTES: usize = 4_096;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct StorageSessionKey {
    pub connection_id: String,
    pub connection_revision: String,
    pub credential_binding: String,
    pub trust_epoch: u64,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct StorageSessionHandle {
    pub(crate) serial: u64,
    pub(crate) vault_admission: crate::session::VaultAdmission,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct OperationId {
    pub(crate) serial: u64,
    pub(crate) deadline: Instant,
}

impl OperationId {
    pub fn deadline(self) -> Instant {
        self.deadline
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequestScope {
    pub session: StorageSessionHandle,
    pub operation: OperationId,
}

/// An address for a backend. Opening this value also requires an admitted
/// operation and, for a range read, a matching file witness.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemoteLocator(Location);

#[derive(Clone, Debug, Eq, PartialEq)]
enum Location {
    Path(PathBuf),
    #[cfg(feature = "s3")]
    S3(crate::s3::S3Location),
}

impl RemoteLocator {
    /// An empty path names the backend's authorized root.
    pub fn relative(path: PathBuf) -> Result<Self, StorageFailure> {
        if path.as_os_str().as_encoded_bytes().len() > MAX_LOCATOR_BYTES {
            return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
        }
        let mut normalized = PathBuf::new();
        for part in path.components() {
            let Component::Normal(name) = part else {
                return Err(StorageFailure::PermissionDenied);
            };
            if name.as_encoded_bytes().contains(&0) {
                return Err(StorageFailure::PermissionDenied);
            }
            normalized.push(name);
        }
        Ok(Self(Location::Path(normalized)))
    }

    pub fn as_path(&self) -> Option<&Path> {
        match &self.0 {
            Location::Path(path) => Some(path),
            #[cfg(feature = "s3")]
            Location::S3(_) => None,
        }
    }

    #[cfg(feature = "s3")]
    pub fn as_s3(&self) -> Option<&crate::s3::S3Location> {
        match &self.0 {
            Location::Path(_) => None,
            Location::S3(location) => Some(location),
        }
    }
}

#[cfg(feature = "s3")]
impl From<crate::s3::S3Location> for RemoteLocator {
    fn from(location: crate::s3::S3Location) -> Self {
        Self(Location::S3(location))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntryKind {
    File,
    Directory,
    Symlink,
    Other,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EntryObservation {
    pub name: OsString,
    pub kind: EntryKind,
    pub hdfs: Option<HdfsEntryFacts>,
    pub attributes: Option<RemoteEntryAttributes>,
    #[cfg(feature = "s3")]
    pub s3: Option<crate::s3::S3EntryFacts>,
}

/// Non-secret metadata and identity returned by a HDFS NameNode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HdfsEntryFacts {
    pub file_id: Option<u64>,
    pub length: u64,
    pub modified_ms: u64,
    pub unsupported_source: Option<UnsupportedSource>,
}

/// File attributes whose absence is separate from zero size or time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RemoteEntryAttributes {
    pub length: Option<u64>,
    pub modified_seconds: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct ListRequest {
    pub scope: RequestScope,
    pub directory: RemoteLocator,
    pub max_entries: u32,
    pub continuation: Option<ListContinuation>,
}

/// Owned continuation for one directory in one admitted operation.
#[derive(Clone, Debug)]
pub struct ListContinuation {
    scope: RequestScope,
    directory: RemoteLocator,
    cursor: Box<[u8]>,
}

impl ListContinuation {
    pub fn for_request(request: &ListRequest, cursor: Box<[u8]>) -> Result<Self, StorageFailure> {
        if cursor.is_empty() || cursor.len() > MAX_LOCATOR_BYTES {
            return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
        }
        Ok(Self {
            scope: request.scope,
            directory: request.directory.clone(),
            cursor,
        })
    }

    pub fn cursor(&self) -> &[u8] {
        &self.cursor
    }

    pub(crate) fn matches(&self, request: &ListRequest) -> bool {
        self.scope == request.scope && self.directory == request.directory
    }
}

#[derive(Debug)]
pub struct DirectoryBatch {
    pub entries: Vec<EntryObservation>,
    pub continuation: Option<ListContinuation>,
    /// An in-connection traversal stopped before it could observe EOF.
    pub partial_limit: Option<LimitAxis>,
    pub inspected_entries: u32,
    #[cfg(feature = "ftps")]
    pub ftps: Option<crate::ftps::DirectoryFacts>,
    /// Rows whose names could not be represented by this backend's locator.
    pub unrepresentable_entries: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StatKind {
    Entry,
    FileWitness,
}

#[derive(Clone, Debug)]
pub struct StatRequest {
    pub scope: RequestScope,
    pub locator: RemoteLocator,
    pub kind: StatKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RevisionWitness {
    Loopback {
        device: u64,
        inode: u64,
        len: u64,
        mtime_seconds: i64,
        mtime_nanoseconds: i64,
        ctime_seconds: i64,
        ctime_nanoseconds: i64,
    },
    #[cfg(feature = "hdfs")]
    Hdfs(crate::hdfs::HdfsFileWitness),
    #[cfg(feature = "s3")]
    S3(crate::s3::S3ObjectWitness),
}

impl RevisionWitness {
    pub(crate) fn range_buffer_bytes(&self, length: u32) -> u32 {
        match self {
            Self::Loopback { .. } => length,
            #[cfg(feature = "hdfs")]
            Self::Hdfs(_) => length + prisena_hdfs_dn::RANGE_TRANSFER_BYTES,
            #[cfg(feature = "s3")]
            Self::S3(_) => length,
        }
    }

    pub fn file_len(&self) -> u64 {
        match self {
            Self::Loopback { len, .. } => *len,
            #[cfg(feature = "hdfs")]
            Self::Hdfs(witness) => witness.file_len(),
            #[cfg(feature = "s3")]
            Self::S3(witness) => witness.file_len(),
        }
    }

    /// Versioned content identity. Each numeric member is big-endian and
    /// the tag distinguishes this backend's witness from other protocols.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        match *self {
            #[cfg(feature = "hdfs")]
            Self::Hdfs(ref witness) => witness.canonical_bytes(),
            #[cfg(feature = "s3")]
            Self::S3(ref witness) => witness.canonical_bytes(),
            Self::Loopback {
                device,
                inode,
                len,
                mtime_seconds,
                mtime_nanoseconds,
                ctime_seconds,
                ctime_nanoseconds,
            } => {
                let mut bytes = Vec::with_capacity(1 + 7 * 8);
                bytes.push(1);
                for field in [
                    device.to_be_bytes(),
                    inode.to_be_bytes(),
                    len.to_be_bytes(),
                    mtime_seconds.to_be_bytes(),
                    mtime_nanoseconds.to_be_bytes(),
                    ctime_seconds.to_be_bytes(),
                    ctime_nanoseconds.to_be_bytes(),
                ] {
                    bytes.extend_from_slice(&field);
                }
                bytes
            }
        }
    }

    pub fn modified_unix_time(&self) -> (i64, i64) {
        match *self {
            #[cfg(feature = "hdfs")]
            Self::Hdfs(ref witness) => witness.modified_unix_time(),
            #[cfg(feature = "s3")]
            Self::S3(ref witness) => (witness.modified_seconds(), 0),
            Self::Loopback {
                mtime_seconds,
                mtime_nanoseconds,
                ..
            } => (mtime_seconds, mtime_nanoseconds),
        }
    }
}

#[derive(Debug)]
pub struct EntryStat {
    pub kind: EntryKind,
    pub witness: Option<RevisionWitness>,
    pub hdfs: Option<HdfsEntryFacts>,
    pub attributes: Option<RemoteEntryAttributes>,
}

#[derive(Clone, Debug)]
pub struct BoundFile {
    pub locator: RemoteLocator,
    pub witness: RevisionWitness,
}

#[derive(Clone, Debug)]
pub struct ReadRangeRequest {
    pub scope: RequestScope,
    pub file: BoundFile,
    pub offset: u64,
    pub length: u32,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct OperationUsage {
    pub logical_requests: u64,
    pub physical_attempts: u64,
    pub sign_ins: u64,
    pub source_bytes: u64,
    pub wire_bytes: u64,
}

#[derive(Debug)]
pub struct Reply<T> {
    pub value: T,
    pub usage: OperationUsage,
    pub negotiated_protection: Option<NegotiatedProtection>,
}

pub type ListReply = Reply<DirectoryBatch>;
pub type StatReply = Reply<EntryStat>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LimitAxis {
    RangeLength,
    LogicalRequests,
    PhysicalAttempts,
    SourceBytes,
    WireBytes,
    JobQueue,
    ProcessQueue,
    SignInAttempts,
    DirectoryEntries,
    ProtocolInput,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnsupportedSource {
    ErasureCoded,
    EncryptionZone,
    Symlink,
    UnderConstruction,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthenticationMethod {
    Simple,
    Kerberos,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Protection {
    None,
    Authentication,
    Integrity,
    Privacy,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DataNodeCipher {
    TripleDes,
    AesCtr,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NegotiatedProtection {
    pub authentication: AuthenticationMethod,
    pub responding_name_node: Option<String>,
    pub service_principal: Option<String>,
    pub ticket_encryption_type: Option<u16>,
    pub name_node: Protection,
    pub data_node: Option<Protection>,
    pub data_node_cipher: Option<DataNodeCipher>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FtpsFailure {
    TlsRefused,
    DataProtectionRefused,
    CertificateKeyNotProven,
    CertificateUnusable,
    CertificateAwaitingReview,
    CertificateObservationCapacity,
    VaultLocked,
    DataCertificateMismatch,
    MachineListingUnavailable,
    ListingInterrupted,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StorageFailure {
    Canceled,
    Deadline,
    EndpointUnavailable,
    SourceChanged,
    Limit(LimitAxis),
    PermissionDenied,
    Unauthorized {
        method_mismatch: bool,
    },
    Protocol,
    Internal,
    CredentialUnavailable,
    Revoked,
    TrustChanged,
    NotFound,
    /// A status that cannot distinguish absence from another path refusal.
    PathIndeterminate,
    UnsupportedPath,
    NotDirectory,
    NotFile,
    CredentialExpired,
    UnsupportedSource(UnsupportedSource),
    ProtectionInsufficient(Option<NegotiatedProtection>),
    UnsupportedConfiguration,
    UnsupportedDataProtection,
    Ftps(FtpsFailure),
    Copy(crate::capture::CopyRefusal),
    Throttled,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StorageError {
    pub reason: StorageFailure,
    pub usage: OperationUsage,
}

impl From<StorageFailure> for StorageError {
    fn from(reason: StorageFailure) -> Self {
        Self {
            reason,
            usage: OperationUsage::default(),
        }
    }
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if matches!(self.reason, StorageFailure::ProtectionInsufficient(_)) {
            return f.write_str("Storage access refused: protection requirement not met");
        }
        match self.reason {
            StorageFailure::UnsupportedConfiguration => {
                return f.write_str("This build cannot honor the Connection configuration");
            }
            StorageFailure::UnsupportedDataProtection => {
                return f.write_str(
                    "This build cannot read from DataNodes that require encrypted transfer",
                );
            }
            _ => {}
        }
        write!(f, "Storage access refused: {:?}", self.reason)
    }
}

impl std::error::Error for StorageError {}

pub type BackendFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, StorageFailure>> + Send + 'a>>;

/// One backend instance belongs to one Storage Session. Requests and results
/// own their data. A dropped future must retire the connection it was using.
/// Successful, clean exchanges may return a connection to this instance.
/// Use the I/O context for operation counters and bounded blocking work.
pub trait Backend: Send + Sync + 'static {
    #[cfg(feature = "sftp")]
    fn prepare_credentials(&self, _io: IoContext) -> BackendFuture<'_, ()> {
        Box::pin(async { Err(StorageFailure::UnsupportedConfiguration) })
    }

    #[cfg(feature = "sftp")]
    fn copy_sftp(
        &self,
        _request: crate::sftp::SftpCopyRequest,
        _io: IoContext,
    ) -> BackendFuture<'_, crate::sftp::SftpCopy> {
        Box::pin(async { Err(StorageFailure::UnsupportedConfiguration) })
    }

    #[cfg(feature = "ftps")]
    fn prepare_ftps_credentials(&self, _io: IoContext) -> BackendFuture<'_, ()> {
        Box::pin(async { Err(StorageFailure::UnsupportedConfiguration) })
    }

    #[cfg(feature = "ftps")]
    fn copy_ftps(
        &self,
        _request: crate::ftps::FtpsCopyRequest,
        _io: IoContext,
    ) -> BackendFuture<'_, crate::ftps::FtpsCopy> {
        Box::pin(async { Err(StorageFailure::UnsupportedConfiguration) })
    }

    #[cfg(feature = "ftps")]
    fn check_ftps_path(
        &self,
        _path: RemoteLocator,
        _io: IoContext,
    ) -> BackendFuture<'_, crate::ftps::CheckedPath> {
        Box::pin(async { Err(StorageFailure::UnsupportedConfiguration) })
    }

    #[cfg(feature = "ftps")]
    fn browse_ftps<'a>(
        &'a self,
        _request: crate::ftps::FtpsBrowseRequest,
        _io: IoContext,
        _admission: &'a dyn crate::ftps::FtpsBrowseAdmission,
    ) -> BackendFuture<'a, crate::ftps::FtpsDirectoryEnd> {
        Box::pin(async { Err(StorageFailure::UnsupportedConfiguration) })
    }

    fn list(&self, request: ListRequest, io: IoContext) -> BackendFuture<'_, DirectoryBatch>;
    fn stat(&self, request: StatRequest, io: IoContext) -> BackendFuture<'_, EntryStat>;
    fn read_range(&self, request: ReadRangeRequest, io: IoContext) -> BackendFuture<'_, Box<[u8]>>;

    /// Perform an explicit Connection Check on its provisional instance, using
    /// the sign-in already counted for this Check.
    fn check<'a>(
        &'a self,
        _io: IoContext,
        _sign_in: &'a SignInPermit,
    ) -> BackendFuture<'a, NegotiatedProtection> {
        Box::pin(async { Err(StorageFailure::UnsupportedConfiguration) })
    }

    /// Drop reusable credentials and idle connections. Stateful backends
    /// must implement this idempotent, synchronous state change without
    /// blocking I/O. Resources lent to an admitted operation stay with it
    /// and are closed when returned instead of reentering the idle pool.
    fn drain(&self) {}
}
