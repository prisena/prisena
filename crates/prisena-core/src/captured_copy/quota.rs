//! The process quota of live copies, capture concurrency and the copy
//! volume's free-space floor (ADR-0242 item 7).
//!
//! A capture first takes a concurrency slot (two per process, one per
//! Binding), held until its settlement has nothing live. Before its
//! connection attempt it is refused when the quota or the volume leaves no
//! room at all (`precheck`). At admission it reserves its copy's bytes: the
//! exact size, or the per-copy cap for a stream end, shrunk to the actual
//! length once sealed. The reservation is refused, before any data byte, past
//! the process quota or when the volume would keep less than the floor. A
//! lease stays charged until it is dropped, which the delivery path does only
//! on the Worker's source-release acknowledgement or at the Worker epoch's
//! end (B-R21), and a copy write still running after its sink was dropped
//! keeps it until it exits.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::workspace_browser::policy::captured_copy as policy;

use super::CaptureRequest;
use super::failure::{CaptureFailure, CaptureFailureCode};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The process's capture bounds (ADR-0242 item 7).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct QuotaLimits {
    /// Live copies together, sealed or still being written.
    pub process_bytes: u64,
    /// Captures holding a slot in the process.
    pub process_captures: usize,
    /// Captures holding a slot per Binding.
    pub binding_captures: usize,
    /// Free bytes the copy volume keeps after a reservation.
    pub free_space_floor: u64,
}

impl QuotaLimits {
    /// The D8 proposals of `policy::captured_copy` (adopted under the owner's
    /// 2026-10-31 delegation; WP-P measurement may revise them).
    pub(crate) fn from_policy() -> Self {
        Self {
            process_bytes: policy::PROCESS_QUOTA_BYTES,
            process_captures: policy::PROCESS_CAPTURES,
            binding_captures: policy::BINDING_CAPTURES,
            free_space_floor: policy::FREE_SPACE_FLOOR_BYTES,
        }
    }
}

/// What the quota currently holds.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct QuotaUsage {
    pub captures: usize,
    pub live_bytes: u64,
    /// Bytes reserved for copies not yet sealed: counted against the free
    /// space a new reservation needs, as not yet written.
    pub unsealed_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct BindingKey {
    connection: String,
    binding: String,
}

impl BindingKey {
    fn of(request: &CaptureRequest) -> Self {
        Self {
            connection: request.binding().connection.clone(),
            binding: request.binding().binding.clone(),
        }
    }
}

#[derive(Default)]
struct QuotaState {
    captures: Vec<BindingKey>,
    live_bytes: u64,
    unsealed_bytes: u64,
}

struct QuotaShared {
    limits: QuotaLimits,
    state: Mutex<QuotaState>,
}

/// The process's capture quota (ADR-0242 item 7). Cloning shares it.
///
/// Invariants: at most `process_captures` slots, at most `binding_captures`
/// of one Binding; live bytes never exceed `process_bytes`; a reservation is
/// admitted only while the volume's free bytes cover the floor, the new
/// reservation and every unsealed one; slots and leases release exactly what
/// they hold, once.
#[derive(Clone)]
pub(crate) struct CaptureQuota(Arc<QuotaShared>);

impl CaptureQuota {
    pub(crate) fn new(limits: QuotaLimits) -> Self {
        Self(Arc::new(QuotaShared {
            limits,
            state: Mutex::new(QuotaState::default()),
        }))
    }

    pub(crate) fn limits(&self) -> QuotaLimits {
        self.0.limits
    }

    pub(crate) fn usage(&self) -> QuotaUsage {
        let state = lock(&self.0.state);
        QuotaUsage {
            captures: state.captures.len(),
            live_bytes: state.live_bytes,
            unsealed_bytes: state.unsealed_bytes,
        }
    }

    /// Takes the capture's concurrency slot, refused (`captureBusy`) at the
    /// process or Binding limit. The caller holds it until the capture's
    /// settlement has nothing live, quarantine included.
    pub(crate) fn begin(&self, request: &CaptureRequest) -> Result<CaptureSlot, CaptureFailure> {
        let key = BindingKey::of(request);
        let mut state = lock(&self.0.state);
        let same_binding = state.captures.iter().filter(|held| **held == key).count();
        if state.captures.len() >= self.0.limits.process_captures
            || same_binding >= self.0.limits.binding_captures
        {
            return Err(CaptureFailure::transport(
                CaptureFailureCode::Busy,
                "quota.concurrency",
                None,
            ));
        }
        state.captures.push(key.clone());
        Ok(CaptureSlot {
            quota: self.clone(),
            key,
        })
    }

    /// Refuses a capture that cannot store even one byte, before its
    /// connection attempt is debited: `captureQuota` when the live copies
    /// fill the process quota, then `captureDiskSpace` when `available` (the
    /// volume's free bytes now) would not keep the floor beside every
    /// unsealed reservation and one byte. The copy's size is not known yet;
    /// `reserve` checks it after the pre-observation.
    pub(crate) fn precheck(&self, available: u64) -> Result<(), CaptureFailure> {
        self.admits(1, available, &lock(&self.0.state)).map(|_| ())
    }

    /// Reserves `bytes` of live copy, before any data byte is read. Refused
    /// as `captureQuota` past the process quota, then as `captureDiskSpace`
    /// when `available` (the volume's free bytes measured before the capture
    /// connected) would not keep the floor beside this and every unsealed
    /// reservation.
    pub(crate) fn reserve(&self, bytes: u64, available: u64) -> Result<QuotaLease, CaptureFailure> {
        let mut state = lock(&self.0.state);
        let live_bytes = self.admits(bytes, available, &state)?;
        state.live_bytes = live_bytes;
        state.unsealed_bytes = state.unsealed_bytes.saturating_add(bytes);
        Ok(QuotaLease {
            quota: self.clone(),
            bytes,
            sealed: false,
        })
    }

    /// The live bytes after reserving `bytes`, if the quota and the floor
    /// allow it.
    fn admits(
        &self,
        bytes: u64,
        available: u64,
        state: &QuotaState,
    ) -> Result<u64, CaptureFailure> {
        let limits = self.0.limits;
        let Some(live_bytes) = state
            .live_bytes
            .checked_add(bytes)
            .filter(|live| *live <= limits.process_bytes)
        else {
            return Err(CaptureFailure::transport(
                CaptureFailureCode::Quota,
                "quota.bytes",
                None,
            ));
        };
        let needed = limits
            .free_space_floor
            .saturating_add(bytes)
            .saturating_add(state.unsealed_bytes);
        if available < needed {
            return Err(CaptureFailure::transport(
                CaptureFailureCode::DiskSpace,
                "quota.freeSpace",
                None,
            ));
        }
        Ok(live_bytes)
    }

    fn same_as(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// One capture's concurrency slot; dropping it frees the slot.
pub(crate) struct CaptureSlot {
    quota: CaptureQuota,
    key: BindingKey,
}

impl CaptureSlot {
    /// Whether this slot was taken from `quota` for `request`'s Binding.
    pub(crate) fn admits(&self, quota: &CaptureQuota, request: &CaptureRequest) -> bool {
        self.quota.same_as(quota) && self.key == BindingKey::of(request)
    }
}

impl fmt::Debug for CaptureSlot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CaptureSlot")
    }
}

impl Drop for CaptureSlot {
    fn drop(&mut self) {
        let mut state = lock(&self.quota.0.state);
        if let Some(index) = state.captures.iter().position(|held| *held == self.key) {
            state.captures.swap_remove(index);
        }
    }
}

/// One copy's reserved bytes; dropping it returns them.
pub(crate) struct QuotaLease {
    quota: CaptureQuota,
    bytes: u64,
    sealed: bool,
}

impl QuotaLease {
    pub(crate) fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The copy is complete at `length`: the reservation shrinks to it and
    /// no longer counts as unwritten against free space.
    pub(crate) fn seal(&mut self, length: u64) {
        let mut state = lock(&self.quota.0.state);
        if !self.sealed {
            state.unsealed_bytes = state.unsealed_bytes.saturating_sub(self.bytes);
            self.sealed = true;
        }
        let kept = length.min(self.bytes);
        state.live_bytes = state.live_bytes.saturating_sub(self.bytes - kept);
        self.bytes = kept;
    }
}

impl fmt::Debug for QuotaLease {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("QuotaLease")
            .field("bytes", &self.bytes)
            .field("sealed", &self.sealed)
            .finish()
    }
}

impl Drop for QuotaLease {
    fn drop(&mut self) {
        let mut state = lock(&self.quota.0.state);
        state.live_bytes = state.live_bytes.saturating_sub(self.bytes);
        if !self.sealed {
            state.unsealed_bytes = state.unsealed_bytes.saturating_sub(self.bytes);
        }
    }
}
