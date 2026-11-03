//! Source census only. The native platform qualification gate is still closed.
//!
//! These measured Rust owners are not a complete startup quote or payment.
//! In particular they do not invent a bound for kernel socket queues, loader,
//! posix_spawn internals or the actual owning runner. ADR-0252 evaluation is
//! separate; no public amount, boolean or Budget can construct qualification.

use super::{ReaderExecutionAuthority, ReaderStartupError, Result};
use prisena_format_plugin_contract::hdfs_reader::{
    Bootstrap, MAX_BOOTSTRAP_FRAME_BYTES, MAX_PROFILE_BYTES, STARTUP_STOP_FRAME_BYTES,
};
use prisena_format_plugin_contract::hdfs_reader_source::{
    GRANT_BYTES, Grant, LAYOUT_PROFILE_BYTES, READER_REPORT_BYTES, ReaderLayoutProfile,
    ReaderReport,
};
use std::alloc::Layout;

/// Reporting of known selected Rust fields, never a complete platform bound.
/// The same-binary child startup source is already in contract BUILD_ID.
pub struct SelectedReaderStartupCensus {
    host_rust_bytes: usize,
    child_pregrant_bytes: usize,
    frame_bytes: usize,
    process_payment_layout: Layout,
}
impl SelectedReaderStartupCensus {
    #[cfg(target_os = "macos")]
    pub fn for_authority<A: ReaderExecutionAuthority>() -> Result<Self> {
        if !cfg!(all(target_arch = "aarch64", target_pointer_width = "64")) {
            return Err(ReaderStartupError::UnsupportedPlatform);
        }
        let host_frames = MAX_BOOTSTRAP_FRAME_BYTES
            .checked_add(STARTUP_STOP_FRAME_BYTES)
            .and_then(|v| v.checked_add(LAYOUT_PROFILE_BYTES))
            .and_then(|v| v.checked_add(GRANT_BYTES))
            .and_then(|v| v.checked_add(READER_REPORT_BYTES))
            .ok_or(ReaderStartupError::Funding)?;
        let child_frames = MAX_BOOTSTRAP_FRAME_BYTES
            .checked_add(MAX_PROFILE_BYTES + 1)
            .and_then(|v| v.checked_add(STARTUP_STOP_FRAME_BYTES))
            .and_then(|v| v.checked_add(LAYOUT_PROFILE_BYTES))
            .and_then(|v| v.checked_add(GRANT_BYTES))
            .ok_or(ReaderStartupError::Funding)?;
        // This is a source census of the concrete Host's actual generic types.
        // No instance, process, Runtime, private material or IO is constructed.
        let host = [
            Layout::new::<super::ReaderProcess<'_, A>>(),
            Layout::new::<super::UnspawnedReader<'_, A>>(),
            Layout::new::<Bootstrap>(),
            Layout::new::<super::ConfinedReader<'_>>(),
            Layout::new::<ReaderLayoutProfile>(),
            Layout::new::<Grant>(),
            Layout::new::<ReaderReport>(),
            Layout::new::<super::ReaderExecutionReap<A::Delivery>>(),
            Layout::new::<A::Supply>(),
            Layout::new::<[std::os::unix::net::UnixStream; 6]>(),
            Layout::new::<[std::os::fd::OwnedFd; 3]>(),
            Layout::new::<super::SpawnActions>(),
            Layout::new::<super::SpawnAttributes>(),
            Layout::new::<[std::path::PathBuf; 2]>(),
            Layout::new::<std::ffi::CString>(),
            Layout::new::<[usize; 4]>(),
            Layout::new::<libc::pollfd>(),
            Layout::new::<libc::timespec>(),
        ]
        .into_iter()
        .try_fold(host_frames, |sum, layout| sum.checked_add(layout.size()))
        .ok_or(ReaderStartupError::Funding)?;
        let child = child_frames
            .checked_add(std::mem::size_of::<Bootstrap>())
            .and_then(|v| v.checked_add(std::mem::size_of::<[std::os::unix::net::UnixStream; 3]>()))
            .ok_or(ReaderStartupError::Funding)?;
        Ok(Self {
            host_rust_bytes: host,
            child_pregrant_bytes: child,
            frame_bytes: host_frames
                .checked_add(child_frames)
                .ok_or(ReaderStartupError::Funding)?,
            process_payment_layout: Layout::new::<A::Permit>(),
        })
    }
    #[cfg(not(target_os = "macos"))]
    pub fn for_authority<A: ReaderExecutionAuthority>() -> Result<Self> {
        Err(ReaderStartupError::UnsupportedPlatform)
    }
    pub fn host_rust_bytes(&self) -> usize {
        self.host_rust_bytes
    }
    pub fn child_pregrant_bytes(&self) -> usize {
        self.child_pregrant_bytes
    }
    pub fn frame_bytes(&self) -> usize {
        self.frame_bytes
    }
    pub fn host_owned_startup_fd_slots(&self) -> usize {
        9
    }
    pub fn child_inherited_fd_slots(&self) -> usize {
        3
    }
    pub fn process_payment_layout(&self) -> Layout {
        self.process_payment_layout
    }
}

/// Deliberately unconstructible pending the selected native startup profile.
/// A source census, asserted byte count, decoded Budget or test fixture cannot
/// create this owner. The eventual native constructor must bind measured
/// selected layouts and pins, all fixed child/Host owners and the explicit
/// platform residual; it cannot be an external numeric admission callback.
pub struct SelectedReaderStartupQualification {
    process_payment_layout: Layout,
    process_bytes: usize,
    process_ipc_bytes: usize,
    runner_bytes: usize,
    runner_ipc_bytes: usize,
    settlement_bytes: usize,
    settlement_ipc_bytes: usize,
}
impl SelectedReaderStartupQualification {
    pub fn process_payment_layout(&self) -> Layout {
        self.process_payment_layout
    }
    pub fn process_bytes(&self) -> usize {
        self.process_bytes
    }
    pub fn process_ipc_bytes(&self) -> usize {
        self.process_ipc_bytes
    }
    pub fn runner_bytes(&self) -> usize {
        self.runner_bytes
    }
    pub fn runner_ipc_bytes(&self) -> usize {
        self.runner_ipc_bytes
    }
    pub fn settlement_bytes(&self) -> usize {
        self.settlement_bytes
    }
    pub fn settlement_ipc_bytes(&self) -> usize {
        self.settlement_ipc_bytes
    }
}
