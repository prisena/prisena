//! Destination ownership for a finite Host-captured file.

use std::fs::File;
use std::sync::Arc;

pub const MAX_CAPTURE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CopyRefusal {
    Busy,
    Quota,
    DiskSpace,
    StorageUnavailable,
    SizeLimit,
    MissingSize,
    MissingModified,
    EarlyEnd,
    TlsNotQualified,
}

/// Owned by the Storage Operation until the last I/O task exits. Reserving
/// the destination after source observation precedes the first body request.
pub trait CopyDestination: Send + Sync + 'static {
    fn reserve(&self, bytes: u64) -> Result<Box<dyn CopyWriter>, CopyRefusal>;

    fn progress(&self, _written: u64, _expected: Option<u64>) {}
}

pub trait CopyWriter: Send + 'static {
    fn append(&mut self, bytes: &[u8]) -> Result<(), CopyRefusal>;

    /// Close the writable descriptor and retain the byte quota with the
    /// read-only, unnamed twin returned to the Host.
    fn seal(self: Box<Self>, bytes: u64) -> Result<CapturedFile, CopyRefusal>;
}

pub struct CapturedFile {
    pub descriptor: File,
    /// A separately opened descriptor for confirming that the delivered
    /// open-file description and every alias have closed.
    pub release_witness: File,
    pub size: u64,
    pub sha256: [u8; 32],
    pub quota: Arc<dyn Send + Sync>,
}

impl std::fmt::Debug for CapturedFile {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CapturedFile")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}
