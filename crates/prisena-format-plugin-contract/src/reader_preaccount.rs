//! Shared ACTUAL fixed native reader staging, with no source/payment authority.
//! Host measures these same storage types before original FD delivery; Worker
//! actually owns them at raw receive/header/control staging. Layout or contents
//! never construct an account, source, grant, deadline or retirement fact.
use std::{
    mem::MaybeUninit,
    ops::{Deref, DerefMut},
};

pub const DESCRIPTOR_STORAGE_BYTES: usize = crate::retained_current::FRAME_BYTES + 1;
pub const CONTROL_READ_STORAGE_BYTES: usize = 4096;

macro_rules! bytes_storage {
    ($name:ident, $length:expr) => {
        #[repr(transparent)]
        pub struct $name([u8; $length]);
        impl $name {
            pub const fn new() -> Self {
                Self([0; $length])
            }
        }
        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
        impl Deref for $name {
            type Target = [u8; $length];
            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }
        impl DerefMut for $name {
            fn deref_mut(&mut self) -> &mut Self::Target {
                &mut self.0
            }
        }
    };
}
bytes_storage!(DescriptorFrameStorage, DESCRIPTOR_STORAGE_BYTES);
bytes_storage!(
    HeaderStorage,
    crate::reader_metadata_header::MAX_HEADER_BYTES
);
bytes_storage!(
    PregrantWireStorage,
    crate::reader_pregrant::PREGRANT_FRAME_BYTES
);
bytes_storage!(ControlReadStorage, CONTROL_READ_STORAGE_BYTES);

/// Actual descriptive fields held before account import as
/// ReaderMetadataInfo<&str>, and after import with separately paid Strings.
/// This DATA type has no account, issuer, scope, financial admission or materializer.
pub struct ReaderMetadataInfo<T = String> {
    pub source_reference: T,
    pub connection_revision: T,
    pub connection_id: T,
    pub credential_binding_id: T,
    pub source_correlation_epoch: u64,
    pub window: T,
    pub worker_epoch: T,
    pub metadata_bytes: usize,
    pub witness_fingerprint: [u8; 32],
    pub source_readiness: [u8; 32],
    pub release_nonce: [u8; 32],
    pub initial_pregrant_nonce: [u8; 32],
    pub pregrant_nonce: [u8; 32],
    pub operation_deadline_ns: u64,
    pub metadata_profile_digest: [u8; 32],
    pub witness_predebited_bytes: usize,
    pub open_control_predebited_bytes: usize,
    pub bootstrap_values_predebited_bytes: usize,
    pub bootstrap_ipc_predebited_bytes: usize,
    pub display_name: T,
    pub display_path: T,
}

/// The ACTUAL receive control value, including its Rust handle slot and exact
/// padding. Fd is storage only: Worker uses OwnedFd and remains sole owner;
/// measuring this value prices no OS file description/kernel/native backing.
/// This type creates, clones, reads and validates no descriptor or authority.
pub struct DescriptorReceiveState<Fd> {
    pub bytes: DescriptorFrameStorage,
    pub extent: usize,
    pub first: Option<Fd>,
    pub rights: usize,
    pub truncated: bool,
}
impl<Fd> DescriptorReceiveState<Fd> {
    pub fn new() -> Self {
        Self {
            bytes: DescriptorFrameStorage::new(),
            extent: 0,
            first: None,
            rights: 0,
            truncated: false,
        }
    }
}
impl<Fd> Default for DescriptorReceiveState<Fd> {
    fn default() -> Self {
        Self::new()
    }
}

/// This is the actual receiver's stack byte storage, not an ancillary owner or
/// a descriptor/native backing quote. N is the same locked rustix source macro
/// `cmsg_space!(ScmRights(4))` at both actual Host and Worker source call sites.
/// The unique OwnedFd and its 64-slot admission stay in the Worker transport.
#[repr(transparent)]
pub struct AncillaryStorage<const N: usize>([MaybeUninit<u8>; N]);
impl<const N: usize> AncillaryStorage<N> {
    pub const fn new() -> Self {
        Self([MaybeUninit::uninit(); N])
    }
}
impl<const N: usize> Default for AncillaryStorage<N> {
    fn default() -> Self {
        Self::new()
    }
}
impl<const N: usize> Deref for AncillaryStorage<N> {
    type Target = [MaybeUninit<u8>; N];
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl<const N: usize> DerefMut for AncillaryStorage<N> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Non-financial backing-capacity view for static control text bounds only.
pub trait MetadataText: AsRef<str> {
    fn backing_capacity(&self) -> usize;
}
impl MetadataText for String {
    fn backing_capacity(&self) -> usize {
        self.capacity()
    }
}
impl MetadataText for &str {
    fn backing_capacity(&self) -> usize {
        self.len()
    }
}

impl<T: MetadataText> ReaderMetadataInfo<T> {
    pub fn validate_capacities(
        &self,
    ) -> Result<(), crate::reader_open_requirements::DescriptionError> {
        crate::reader_open_requirements::validate_source_capacities([
            self.source_reference.backing_capacity(),
            self.connection_revision.backing_capacity(),
            self.connection_id.backing_capacity(),
            self.credential_binding_id.backing_capacity(),
            self.window.backing_capacity(),
            self.worker_epoch.backing_capacity(),
            self.display_name.backing_capacity(),
            self.display_path.backing_capacity(),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_fixed_buffers_have_exact_existing_array_layouts_and_no_grant_state() {
        use std::alloc::Layout;
        assert_eq!(
            Layout::new::<HeaderStorage>(),
            Layout::new::<[u8; crate::reader_metadata_header::MAX_HEADER_BYTES]>()
        );
        assert_eq!(
            Layout::new::<DescriptorFrameStorage>(),
            Layout::new::<[u8; DESCRIPTOR_STORAGE_BYTES]>()
        );
        assert_eq!(
            Layout::new::<ControlReadStorage>(),
            Layout::new::<[u8; CONTROL_READ_STORAGE_BYTES]>()
        );
        assert_eq!(
            Layout::new::<PregrantWireStorage>(),
            Layout::new::<[u8; crate::reader_pregrant::PREGRANT_FRAME_BYTES]>()
        );
        assert_eq!(
            Layout::new::<AncillaryStorage<28>>(),
            Layout::new::<[MaybeUninit<u8>; 28]>()
        );
        assert!(HeaderStorage::new().iter().all(|byte| *byte == 0));
    }
}

/// Actual ONE fixed known-ended PING original record in PendingPrejobs. Data
/// only; no Scope/account/Source/credit. Host's first-original epoch loan covers
/// Layout<Option<Self>> and the selector's actual IPC8 until genuine epoch reap.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EndedPingStorage {
    pub frozen_metadata_sha256: [u8; 32],
    pub selector: [u8; 8],
    pub immutable_deadline_ns: u64,
    pub phase: u8,
    pub consumed: bool,
}
pub const ENDED_PING_SELECTOR_IPC_BYTES: usize = 8;
