//! Actual shared startup storage, not wire messages, grants or payment proofs.
//!
//! Host and child use these types directly so their source-bound Layout census
//! cannot replace a missing child buffer with a handwritten size. Construction
//! is allocation-free; the actual original Host startup payer must already cover
//! the owner before its containing frame/Box/process is created. These types do
//! not admit dispatch, and carry no new serialized field or private protocol.

use crate::hdfs_reader::{MAX_BOOTSTRAP_FRAME_BYTES, MAX_PROFILE_BYTES, STARTUP_STOP_FRAME_BYTES};
use crate::hdfs_reader_source::{
    GRANT_BYTES, LAYOUT_PROFILE_BYTES, READER_REPORT_BYTES, ReaderLayoutProfile,
};

#[repr(C)]
pub struct HostStartupFrames {
    pub bootstrap: [u8; MAX_BOOTSTRAP_FRAME_BYTES],
    pub exchange: [u8; STARTUP_STOP_FRAME_BYTES],
    pub profile: [u8; LAYOUT_PROFILE_BYTES],
    pub grant: [u8; GRANT_BYTES],
    pub report: [u8; READER_REPORT_BYTES],
}
impl HostStartupFrames {
    pub const fn new() -> Self {
        Self {
            bootstrap: [0; MAX_BOOTSTRAP_FRAME_BYTES],
            exchange: [0; STARTUP_STOP_FRAME_BYTES],
            profile: [0; LAYOUT_PROFILE_BYTES],
            grant: [0; GRANT_BYTES],
            report: [0; READER_REPORT_BYTES],
        }
    }
}
impl Default for HostStartupFrames {
    fn default() -> Self {
        Self::new()
    }
}

/// The outer child owner remains live through Stop or the Reader producer.
/// Its Profile and Grant frames precede the imported Reader partition.
#[repr(C)]
pub struct ReaderPreGrantFrames {
    pub bootstrap: [u8; MAX_BOOTSTRAP_FRAME_BYTES],
    pub seatbelt: [u8; MAX_PROFILE_BYTES + 1],
    pub exchange: [u8; STARTUP_STOP_FRAME_BYTES],
    pub profile: [u8; LAYOUT_PROFILE_BYTES],
    pub grant: [u8; GRANT_BYTES],
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub test_barrier: Option<ReaderPendingBarrier>,
}
#[cfg(feature = "hdfs-reader-test-barriers")]
pub struct ReaderPendingBarrier {
    pub arm: crate::reader_test_barrier::Frame,
    pub received_at_ns: u64,
}
impl ReaderPreGrantFrames {
    pub const fn new() -> Self {
        Self {
            bootstrap: [0; MAX_BOOTSTRAP_FRAME_BYTES],
            seatbelt: [0; MAX_PROFILE_BYTES + 1],
            exchange: [0; STARTUP_STOP_FRAME_BYTES],
            profile: [0; LAYOUT_PROFILE_BYTES],
            grant: [0; GRANT_BYTES],
            #[cfg(feature = "hdfs-reader-test-barriers")]
            test_barrier: None,
        }
    }
}
impl Default for ReaderPreGrantFrames {
    fn default() -> Self {
        Self::new()
    }
}

/// A distinct simultaneous owner inside partition validation. The outer
/// Profile frame is still alive; neither copy may be omitted or called shared.
#[repr(C)]
pub struct ReaderProfileVerificationScratch {
    pub profile: ReaderLayoutProfile,
    pub frame: [u8; LAYOUT_PROFILE_BYTES],
}
impl ReaderProfileVerificationScratch {
    pub const fn new(profile: ReaderLayoutProfile) -> Self {
        Self {
            profile,
            frame: [0; LAYOUT_PROFILE_BYTES],
        }
    }
}

const _: () = {
    assert!(
        std::mem::size_of::<HostStartupFrames>()
            == MAX_BOOTSTRAP_FRAME_BYTES
                + STARTUP_STOP_FRAME_BYTES
                + LAYOUT_PROFILE_BYTES
                + GRANT_BYTES
                + READER_REPORT_BYTES
    );
    #[cfg(not(feature = "hdfs-reader-test-barriers"))]
    assert!(
        std::mem::size_of::<ReaderPreGrantFrames>()
            == MAX_BOOTSTRAP_FRAME_BYTES
                + MAX_PROFILE_BYTES
                + 1
                + STARTUP_STOP_FRAME_BYTES
                + LAYOUT_PROFILE_BYTES
                + GRANT_BYTES
    );
    assert!(
        std::mem::size_of::<ReaderProfileVerificationScratch>()
            >= std::mem::size_of::<ReaderLayoutProfile>() + LAYOUT_PROFILE_BYTES
    );
};
