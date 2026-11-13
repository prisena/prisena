//! ADR-0266 typed structural reservation in the SAME existing ledger.
//! ADR-0276 actual financial-only512 binding; full Source/Ready stays closed.
use super::*;
use std::alloc::Layout;

pub(crate) use prisena_format_plugin_contract::connection_control_base::{
    StructuralIdentityStorage as ConnectionBaseIdentity, StructuralSubowner as BaseSubowner,
};
use prisena_format_plugin_contract::connection_control_base::{
    StructuralLeaseStorage, StructuralLedgerStorage, StructuralLoanStorage,
};
fn subowner_index(owner: BaseSubowner) -> usize {
    match owner {
        BaseSubowner::Control => 0,
        BaseSubowner::Bulk => 1,
        BaseSubowner::Shared => 2,
    }
}
trait CheckedLedger {
    fn checked(&self) -> Result<&PayloadMemoryLedger, PayloadMemoryError>;
}
impl CheckedLedger for StructuralLedgerStorage {
    fn checked(&self) -> Result<&PayloadMemoryLedger, PayloadMemoryError> {
        let issuer = self.issuer.upgrade().ok_or(PayloadMemoryError::Closed)?;
        if !Arc::ptr_eq(&issuer, &self.owner) {
            return Err(PayloadMemoryError::Foreign);
        }
        self.owner
            .downcast_ref::<PayloadMemoryLedger>()
            .ok_or(PayloadMemoryError::Foreign)
    }
}
/// This is NOT a decoded frame/amount constructor. Only the actual source-bound
/// pre-read importer may own it after real Host predebit, actual Control/Bulk
/// generation proof and independently compiled exact base profile admission.
pub(crate) struct AuthenticatedBaseImport {
    identity: ConnectionBaseIdentity,
    parts: [usize; 3],
}
impl AuthenticatedBaseImport {
    /// # Safety
    /// Caller proves real existing Host persistent debit and one affine actual
    /// connection/generation/compiled-profile binding, before native ownership.
    /// Received amounts, equal IDs, layout/Role/Control cannot prove this.
    /// The actual512 importer additionally checks genuine original and source Origins.
    pub(crate) unsafe fn from_source_checked_original(
        identity: ConnectionBaseIdentity,
        parts: [usize; 3],
    ) -> Self {
        Self { identity, parts }
    }
}
pub(super) use prisena_format_plugin_contract::connection_control_base::StructuralRecordStorage as BaseRecord;
fn record_layout() -> Layout {
    Layout::new::<BaseRecord>()
}
#[allow(clippy::boxed_local)]
#[inline(never)]
fn unbox_record(value: Box<BaseRecord>) -> BaseRecord {
    *value
}
/// Outside connection custodian, never a Source/Job/Window/CALL or new issuer.
#[repr(transparent)]
pub(crate) struct NativeConnectionBaseLease {
    storage: StructuralLeaseStorage,
}
/// Runtime alone owns the credit finalizer; transferred data has no Drop credit.
#[repr(transparent)]
pub(crate) struct NativeConnectionBaseLoan {
    storage: Option<StructuralLoanStorage>,
}
const _: () = {
    assert!(size_of::<NativeConnectionBaseLease>() == size_of::<StructuralLeaseStorage>());
    assert!(align_of::<NativeConnectionBaseLease>() == align_of::<StructuralLeaseStorage>());
    assert!(size_of::<NativeConnectionBaseLoan>() == size_of::<Option<StructuralLoanStorage>>());
    assert!(align_of::<NativeConnectionBaseLoan>() == align_of::<Option<StructuralLoanStorage>>());
};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct BaseUsage {
    pub(crate) reserved: u64,
    pub(crate) ipc_capacity: usize,
    pub(crate) ipc_used: usize,
    pub(crate) used: [usize; 3],
    pub(crate) loans: u64,
    pub(crate) detached: bool,
}
impl PayloadMemoryLedger {
    /// Actual one-time typed import, not a PayloadOperation. Its complete fixed
    /// record and finite structural capacity debit compete in this SAME total.
    pub(crate) fn import_original_connection_base(
        self: &Arc<Self>,
        original: AuthenticatedBaseImport,
    ) -> Result<NativeConnectionBaseLease, PayloadMemoryError> {
        let total = original.parts.iter().try_fold(0usize, |sum, part| {
            sum.checked_add(*part).ok_or(PayloadMemoryError::Capacity)
        })?;
        let record = record_layout().size();
        if original.parts[2] < record
            || original.identity.connection_epoch == 0
            || original.identity.worker_epoch_len == 0
            || original.identity.worker_epoch_len > 128
            || original.identity.nonce == [0; 32]
            || original.identity.profile == [0; 32]
            || original.identity.control_generation == [0; 32]
            || original.identity.bulk_generation == [0; 32]
        {
            return Err(PayloadMemoryError::Foreign);
        }
        let actual = super::known_structural_subset::KnownStructuralSubset::compiled()?;
        let metadata_ipc = if original.identity.profile == actual.digest
            && original.parts == actual.parts
        {
            prisena_format_plugin_contract::connection_control_base::metadata_epilogue_ipc_overlap_bytes()
        } else {
            0
        }; // mechanism-only foreignprofiles cannot issue epilogueIPC
        if metadata_ipc > original.parts[2] {
            return Err(PayloadMemoryError::Capacity);
        }
        let total = u64::try_from(total).map_err(|_| PayloadMemoryError::Capacity)?;
        self.update(|state| {
            if state.fault {
                return Err(PayloadMemoryError::Invariant);
            }
            if state.closing || self.shutdown.is_cancelled() {
                return Err(PayloadMemoryError::Shutdown);
            }
            if state.native_base_attempted || state.native_base.is_some() {
                return Err(PayloadMemoryError::Foreign);
            }
            state.native_base_attempted = true; // affine attempt cannot be retried/refinanced
            let reserved = state
                .reserved
                .checked_add(total)
                .filter(|bytes| *bytes <= self.limit)
                .ok_or(PayloadMemoryError::Capacity)?;
            // SAME original total debit BEFORE the actual BaseRecord Box.
            state.reserved = reserved;
            state.native_base_reserved = total;
            state.peak = state.peak.max(reserved);
            state.native_base = Some(Box::new(BaseRecord {
                process_startup: false,
                bound_generations: Some([
                    original.identity.control_generation,
                    original.identity.bulk_generation,
                ]),
                identity: original.identity,
                metadata_epilogue_ipc_capacity: metadata_ipc,
                metadata_epilogue_ipc_used: 0,
                capacity: original.parts,
                used: [0, 0, record],
                loans: 0,
                closing: false,
            }));
            Ok(())
        })?;
        let owner: Arc<dyn std::any::Any + Send + Sync> = self.clone();
        let issuer = Arc::downgrade(&owner);
        Ok(NativeConnectionBaseLease {
            storage: StructuralLeaseStorage {
                ledger: StructuralLedgerStorage { owner, issuer },
                identity: original.identity,
            },
        })
    }
    pub(crate) fn native_base_usage(&self) -> Result<Option<BaseUsage>, PayloadMemoryError> {
        self.update(|state| {
            if let Some(base) = state.native_base.as_deref() {
                return Ok(Some(BaseUsage {
                    reserved: state.native_base_reserved,
                    ipc_capacity: base.metadata_epilogue_ipc_capacity,
                    ipc_used: base.metadata_epilogue_ipc_used,
                    used: base.used,
                    loans: base.loans,
                    detached: false,
                }));
            }
            // Unlink cannot manufacture zero base: actual deallocation/credit
            // outside the mutex may still be in progress (or unknown/faulted).
            Ok((state.native_base_reserved != 0).then_some(BaseUsage {
                reserved: state.native_base_reserved,
                ipc_capacity: 0,
                ipc_used: 0,
                used: [0; 3],
                loans: 0,
                detached: true,
            }))
        })
    }
}
impl NativeConnectionBaseLease {
    pub(crate) fn from_storage(storage: StructuralLeaseStorage) -> Self {
        Self { storage }
    }
    pub(super) fn into_storage(self) -> StructuralLeaseStorage {
        self.storage
    }
    pub(crate) fn owns_factory_payment(&self, payment: &NativeConnectionBaseLoan) -> bool {
        payment.storage.as_ref().is_some_and(|loan| {
            loan.identity == self.storage.identity
                && Arc::ptr_eq(&loan.ledger.owner, &self.storage.ledger.owner)
        })
    }
    pub(crate) fn clone_storage(&self) -> StructuralLeaseStorage {
        self.storage.clone()
    }
    pub(super) unsafe fn reserve_from_storage(
        base: &StructuralLeaseStorage,
        subowner: BaseSubowner,
        layout: Layout,
    ) -> Result<NativeConnectionBaseLoan, PayloadMemoryError> {
        let borrowed = Self {
            storage: base.clone(),
        };
        unsafe { borrowed.reserve_structural(subowner, layout) }
    }
    pub(super) fn ledger_has_base(&self) -> Result<bool, PayloadMemoryError> {
        self.storage
            .ledger
            .checked()?
            .native_base_usage()
            .map(|usage| usage.is_some())
    }
    /// Only an independently enumerated concrete structural constructor may
    /// call this. Generic F/T, Role or Control classification is insufficient.
    pub(crate) unsafe fn reserve_structural(
        &self,
        subowner: BaseSubowner,
        layout: Layout,
    ) -> Result<NativeConnectionBaseLoan, PayloadMemoryError> {
        unsafe { self.reserve_structural_inner(subowner, layout, 0) }
    }
    /// Only this fixed actualsource can reserve its IPCsubset. No incoming
    /// amount/Role/genericT or structural Scope request can select this payer.
    pub(crate) unsafe fn reserve_metadata_epilogue(
        &self,
    ) -> Result<NativeConnectionBaseLoan, PayloadMemoryError> {
        let bytes=prisena_format_plugin_contract::connection_control_base::metadata_epilogue_requested_layouts().iter().try_fold(0usize,|sum,l|sum.checked_add(l.size())).ok_or(PayloadMemoryError::Capacity)?;
        let layout = Layout::from_size_align(bytes, 1).map_err(|_| PayloadMemoryError::Capacity)?;
        unsafe {
            self.reserve_structural_inner(BaseSubowner::Shared,layout,prisena_format_plugin_contract::connection_control_base::metadata_epilogue_ipc_overlap_bytes())
        }
    }
    /// Fixed actual application RunJobs prefix, independently paid from the
    /// beforeSpawn Shared original. This is neither metadata3072 nor H2raw270.
    pub(crate) unsafe fn reserve_raw_reader_control(
        &self,
    ) -> Result<NativeConnectionBaseLoan, PayloadMemoryError> {
        unsafe {
            self.reserve_structural_inner(
                BaseSubowner::Shared,
                crate::grpc::raw_control::raw_reader_control_layout(),
                crate::grpc::raw_control::raw_reader_control_ipc_bytes(),
            )
        }
    }
    /// Only the closed actual RunJobs response-header source may use this
    /// before its fixed constructors; IPC is part of that SAME Shared byte loan.
    pub(crate) unsafe fn reserve_raw_response_header_source(
        &self,
        layout: Layout,
        ipc: usize,
    ) -> Result<NativeConnectionBaseLoan, PayloadMemoryError> {
        if ipc
            > crate::grpc::raw_control::response_header_ipc_bytes()
                .map_err(|_| PayloadMemoryError::Capacity)?
        {
            return Err(PayloadMemoryError::Foreign);
        }
        unsafe { self.reserve_structural_inner(BaseSubowner::Shared, layout, ipc) }
    }
    unsafe fn reserve_structural_inner(
        &self,
        subowner: BaseSubowner,
        layout: Layout,
        ipc: usize,
    ) -> Result<NativeConnectionBaseLoan, PayloadMemoryError> {
        if ipc > layout.size() || (ipc != 0 && subowner != BaseSubowner::Shared) {
            return Err(PayloadMemoryError::Foreign);
        }
        self.storage.ledger.checked()?.update(|state| {
            if state.fault {
                return Err(PayloadMemoryError::Invariant);
            }
            if state.closing || self.storage.ledger.checked()?.shutdown.is_cancelled() {
                return Err(PayloadMemoryError::Shutdown);
            }
            let base = state
                .native_base
                .as_deref_mut()
                .ok_or(PayloadMemoryError::Closed)?;
            if base.identity != self.storage.identity || base.closing {
                return Err(PayloadMemoryError::Foreign);
            }
            let ipc_used = base
                .metadata_epilogue_ipc_used
                .checked_add(ipc)
                .filter(|n| *n <= base.metadata_epilogue_ipc_capacity)
                .ok_or(PayloadMemoryError::Capacity)?;
            let index = subowner_index(subowner);
            let used = base.used[index]
                .checked_add(layout.size())
                .filter(|v| *v <= base.capacity[index])
                .ok_or(PayloadMemoryError::Capacity)?;
            let loans = base
                .loans
                .checked_add(1)
                .ok_or(PayloadMemoryError::Invariant)?;
            let all_loans = state
                .leases
                .checked_add(1)
                .ok_or(PayloadMemoryError::Invariant)?;
            base.used[index] = used;
            base.metadata_epilogue_ipc_used = ipc_used;
            base.loans = loans;
            state.leases = all_loans;
            Ok(())
        })?;
        Ok(NativeConnectionBaseLoan {
            storage: Some(StructuralLoanStorage {
                ledger: self.storage.ledger.clone(),
                identity: self.storage.identity,
                subowner,
                bytes: layout.size(),
                ipc_bytes: ipc,
            }),
        })
    }
    /// This only seals construction. It is not retirement or a refund.
    pub(crate) fn poison_original(&self) {
        if let Ok(ledger) = self.storage.ledger.checked() {
            let _ = ledger.update::<()>(|state| {
                state.fault = true;
                Err(PayloadMemoryError::Invariant)
            });
        }
    }
    pub(crate) fn close(&self) -> Result<(), PayloadMemoryError> {
        self.storage.ledger.checked()?.update(|state| {
            if state.fault {
                return Err(PayloadMemoryError::Invariant);
            }
            let base = state
                .native_base
                .as_deref_mut()
                .ok_or(PayloadMemoryError::Closed)?;
            if base.identity != self.storage.identity {
                return Err(PayloadMemoryError::Foreign);
            }
            base.closing = true;
            Ok(())
        })
    }
    /// Caller has physically consumed all source scopes/keepers; actual zero
    /// structural loans is necessary too. Detach, then actual Box free OUTSIDE
    /// ledger mutex, THEN credit this SAME total. No ACK/reply/current-end proof.
    pub(crate) fn try_retire(&mut self) -> Result<bool, PayloadMemoryError> {
        let detached = self.storage.ledger.checked()?.update(|state| {
            if state.fault {
                return Err(PayloadMemoryError::Invariant);
            }
            let base = state
                .native_base
                .as_deref()
                .ok_or(PayloadMemoryError::Closed)?;
            if base.identity != self.storage.identity || !base.closing {
                return Err(PayloadMemoryError::Foreign);
            }
            if base.loans != 0 || base.used != [0, 0, record_layout().size()] {
                return Ok(None); // same existing outside owner remains in place
            }
            Ok(state.native_base.take())
        })?;
        let Some(detached) = detached else {
            return Ok(false);
        };
        let actual = unbox_record(detached); // actual Box free, outside mutex
        let total = actual.capacity.iter().try_fold(0u64, |sum, part| {
            sum.checked_add(*part as u64)
                .ok_or(PayloadMemoryError::Invariant)
        })?;
        #[cfg(test)]
        if let Some(observer) = *self.storage.ledger.checked()?.test_release.lock().unwrap() {
            observer();
        }
        self.storage.ledger.checked()?.update(|state| {
            if state.fault || state.native_base_reserved != total {
                return Err(PayloadMemoryError::Invariant);
            }
            let reserved = state
                .reserved
                .checked_sub(total)
                .ok_or(PayloadMemoryError::Invariant)?;
            state.reserved = reserved;
            state.native_base_reserved = 0;
            Ok(())
        })?;
        Ok(true)
    }
}
impl NativeConnectionBaseLoan {
    pub(crate) fn matches_factory_epoch(&self, execution: &crate::HdfsExecutionHandle) -> bool {
        self.storage.as_ref().is_some_and(|loan| {
            let length = usize::from(loan.identity.worker_epoch_len);
            execution.event_source_identity().is_ok_and(|source| {
                loan.identity.worker_epoch.get(..length) == Some(source.worker_epoch.as_bytes())
            })
        })
    }
    pub(crate) fn uses_ledger(&self, ledger: &PayloadMemoryLedger) -> bool {
        self.storage.as_ref().is_some_and(|loan| {
            loan.ledger
                .checked()
                .is_ok_and(|owner| std::ptr::eq(owner, ledger))
        })
    }
    pub(crate) fn poison_original(&self) {
        if let Some(storage) = self.storage.as_ref()
            && let Ok(ledger) = storage.ledger.checked()
        {
            let _ = ledger.update::<()>(|_| Err(PayloadMemoryError::Invariant));
        }
    }
    pub(super) fn into_storage(mut self) -> StructuralLoanStorage {
        self.storage.take().expect("live structural loan")
    }
    pub(super) fn from_storage(storage: StructuralLoanStorage) -> Self {
        Self {
            storage: Some(storage),
        }
    }
}
impl Drop for NativeConnectionBaseLoan {
    fn drop(&mut self) {
        let Some(original) = self.storage.take() else {
            return;
        };
        let ledger = match original.ledger.checked() {
            Ok(ledger) => ledger,
            Err(_) => {
                std::mem::forget(original);
                return;
            }
        };
        let result = ledger.update(|state| {
            if state.fault || std::thread::panicking() {
                return Err(PayloadMemoryError::Invariant);
            }
            let base = state
                .native_base
                .as_deref_mut()
                .ok_or(PayloadMemoryError::Invariant)?;
            if base.identity != original.identity {
                return Err(PayloadMemoryError::Invariant);
            }
            if original.ipc_bytes != 0 && original.subowner != BaseSubowner::Shared {
                return Err(PayloadMemoryError::Invariant);
            }
            let ipc_used = base
                .metadata_epilogue_ipc_used
                .checked_sub(original.ipc_bytes)
                .ok_or(PayloadMemoryError::Invariant)?;
            let index = subowner_index(original.subowner);
            let used = base.used[index]
                .checked_sub(original.bytes)
                .ok_or(PayloadMemoryError::Invariant)?;
            if index == 2 && used < record_layout().size() {
                return Err(PayloadMemoryError::Invariant);
            }
            let loans = base
                .loans
                .checked_sub(1)
                .ok_or(PayloadMemoryError::Invariant)?;
            let all_loans = state
                .leases
                .checked_sub(1)
                .ok_or(PayloadMemoryError::Invariant)?;
            base.used[index] = used;
            base.metadata_epilogue_ipc_used = ipc_used;
            base.loans = loans;
            state.leases = all_loans;
            Ok(())
        });
        if result.is_err() {
            std::mem::forget(original);
        }
    }
}

impl PayloadMemoryLedger {
    /// Import the SAME existing persistent process base BEFORE Runtime/pool
    /// constructors. Received amounts never choose a quota or prove payment.
    ///
    /// # Safety
    /// Caller read the inherited authenticated startup lane for this actual
    /// launch, and the source-selected Host constructor truly prepaid these
    /// exact compiled parts before spawn. This is not an arbitrary frame mint.
    pub(crate) unsafe fn import_original_process_base(
        self: &Arc<Self>,
        grant: &prisena_format_plugin_contract::NativeWorkerProcessSourceGrant,
        expected: prisena_format_plugin_contract::NativeWorkerProcessSourceRequirements,
        process_epoch: &str,
        connection_epoch: u64,
        launch_nonce: &str,
    ) -> Result<NativeConnectionBaseLease, PayloadMemoryError> {
        grant
            .validate_for(expected, process_epoch, connection_epoch, launch_nonce)
            .map_err(|_| PayloadMemoryError::Foreign)?;
        let mut epoch = [0; 128];
        epoch[..process_epoch.len()].copy_from_slice(process_epoch.as_bytes());
        let identity = ConnectionBaseIdentity {
            worker_epoch: epoch,
            worker_epoch_len: process_epoch.len() as u8,
            connection_epoch,
            control_generation: [0; 32],
            bulk_generation: [0; 32],
            nonce: grant.original_nonce,
            profile: expected.digest,
        };
        let total = expected
            .parts
            .into_iter()
            .try_fold(0usize, usize::checked_add)
            .ok_or(PayloadMemoryError::Capacity)?;
        let record = record_layout().size();
        // Independently compiled exact SAME Shared IPC subset: epilogue and
        // the separately owned RawRequestReader prefix. No Host remote stages
        // or per-message input Bytes are imported into this persistent domain.
        let ipc = expected.shared_ipc_bytes;
        if expected.parts[2] < record || ipc > expected.parts[2] {
            return Err(PayloadMemoryError::Capacity);
        }
        self.update(|state| {
            if state.fault {
                return Err(PayloadMemoryError::Invariant);
            }
            if state.closing || self.shutdown.is_cancelled() {
                return Err(PayloadMemoryError::Shutdown);
            }
            if state.native_base_attempted || state.native_base.is_some() {
                return Err(PayloadMemoryError::Foreign);
            }
            state.native_base_attempted = true;
            let reserved = state
                .reserved
                .checked_add(total as u64)
                .filter(|n| *n <= self.limit)
                .ok_or(PayloadMemoryError::Capacity)?;
            state.reserved = reserved;
            state.native_base_reserved = total as u64;
            state.peak = state.peak.max(reserved);
            state.native_base = Some(Box::new(BaseRecord {
                process_startup: true,
                bound_generations: None,
                identity,
                capacity: expected.parts,
                used: [0, 0, record],
                loans: 0,
                closing: false,
                metadata_epilogue_ipc_capacity: ipc,
                metadata_epilogue_ipc_used: 0,
            }));
            Ok(())
        })?;
        let owner: Arc<dyn std::any::Any + Send + Sync> = self.clone();
        let issuer = Arc::downgrade(&owner);
        Ok(NativeConnectionBaseLease {
            storage: StructuralLeaseStorage {
                ledger: StructuralLedgerStorage { owner, issuer },
                identity,
            },
        })
    }
    /// Bind actual h2 Origins to the already imported process original. This
    /// NEVER imports a second base, changes capacity or spends another debit.
    pub(crate) fn bind_process_base(
        self: &Arc<Self>,
        frame: &prisena_format_plugin_contract::connection_control_base::Frame<'_>,
    ) -> Result<NativeConnectionBaseLease, PayloadMemoryError> {
        use prisena_format_plugin_contract::connection_control_base::{Kind, PreparationOwnerKind};
        let identity = self.update(|state| {
            let base = state
                .native_base
                .as_deref_mut()
                .ok_or(PayloadMemoryError::Foreign)?;
            let identity = base.identity;
            if !base.process_startup
                || base.bound_generations.is_some()
                || base.closing
                || frame.kind != Kind::Prepare
                || frame.preparation_owner != PreparationOwnerKind::ProcessStartup
                || frame.preparation_deadline_ns != 0
                || frame.preparation_nonce != identity.nonce
                || frame.base_nonce != identity.nonce
                || frame.profile_digest != identity.profile
                || frame.worker_epoch.as_bytes()
                    != &identity.worker_epoch[..usize::from(identity.worker_epoch_len)]
                || frame.connection_epoch != identity.connection_epoch
                || frame.control_generation == [0; 32]
                || frame.bulk_generation == [0; 32]
                || [
                    frame.worker_control_bytes,
                    frame.worker_bulk_bytes,
                    frame.worker_shared_bytes,
                ]
                .into_iter()
                .zip(base.capacity)
                .any(|(a, b)| usize::try_from(a).ok() != Some(b))
            {
                return Err(PayloadMemoryError::Foreign);
            }
            base.bound_generations = Some([frame.control_generation, frame.bulk_generation]);
            Ok(identity)
        })?;
        let owner: Arc<dyn std::any::Any + Send + Sync> = self.clone();
        let issuer = Arc::downgrade(&owner);
        Ok(NativeConnectionBaseLease {
            storage: StructuralLeaseStorage {
                ledger: StructuralLedgerStorage { owner, issuer },
                identity,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ledger(limit: u64) -> Arc<PayloadMemoryLedger> {
        PayloadMemoryLedger::new(limit, 64, CancellationToken::new(), Arc::new(Notify::new()))
    }
    fn identity() -> ConnectionBaseIdentity {
        let mut worker_epoch = [0; 128];
        worker_epoch[..6].copy_from_slice(b"worker");
        ConnectionBaseIdentity {
            worker_epoch,
            worker_epoch_len: 6,
            connection_epoch: 7,
            control_generation: [1; 32],
            bulk_generation: [2; 32],
            nonce: [3; 32],
            profile: [4; 32],
        }
    }
    fn import(ledger: &Arc<PayloadMemoryLedger>) -> NativeConnectionBaseLease {
        // SAFETY: finite COMPONENT original fixture, never source/native proof.
        ledger
            .import_original_connection_base(unsafe {
                AuthenticatedBaseImport::from_source_checked_original(
                    identity(),
                    [1024, 1024, 2048],
                )
            })
            .unwrap()
    }
    #[test]
    fn same_ledger_base_survives_more_than64_sequential_current_issuers_without_call_slot() {
        let ledger = ledger(16 * 1024);
        let mut base = import(&ledger);
        let warm = ledger.usage();
        assert_eq!(warm.reserved, 4096);
        assert_eq!(warm.operations, 0);
        for _ in 0..70 {
            let call = ledger
                .open_native_current(CancellationToken::new(), 1024, 1024)
                .unwrap();
            let value = call
                .context()
                .reserve_native_layout(Layout::new::<[u8; 16]>(), 0)
                .unwrap();
            drop(call);
            assert_eq!(ledger.usage().operations, 1);
            drop(value);
            assert_eq!(ledger.usage().operations, 0);
            assert_eq!(ledger.usage().reserved, 4096);
        }
        assert_eq!(ledger.native_base_usage().unwrap().unwrap().reserved, 4096);
        base.close().unwrap();
        assert!(base.try_retire().unwrap());
        assert_eq!(ledger.usage().reserved, 0);
    }
    #[test]
    fn base_and_values_compete_under_same_unchanged_byte_limit_and_original_call_limit() {
        let ledger = ledger(8192);
        let mut base = import(&ledger);
        let call = ledger
            .open_native_current(CancellationToken::new(), 8192, 8192)
            .unwrap();
        assert!(matches!(
            call.context()
                .reserve_native_layout(Layout::new::<[u8; 5000]>(), 0),
            Err(PayloadMemoryError::Capacity)
        ));
        let alias = call
            .context()
            .reserve_native_layout(Layout::new::<[u8; 512]>(), 0)
            .unwrap();
        drop(call);
        assert_eq!(ledger.usage().operations, 1);
        drop(alias);
        assert_eq!(ledger.usage().operations, 0);
        let structural =
            unsafe { base.reserve_structural(BaseSubowner::Bulk, Layout::new::<[u8; 32]>()) }
                .unwrap();
        base.close().unwrap();
        assert!(
            !base.try_retire().unwrap(),
            "live structural source owner keeps SAME custodian"
        );
        drop(structural);
        assert!(base.try_retire().unwrap());
        assert_eq!(ledger.usage().reserved, 0);
    }
    #[test]
    fn duplicate_import_refuses_without_second_owner_and_actual_record_box_free_precedes_original_credit()
     {
        let ledger = ledger(8192);
        let mut base = import(&ledger);
        let before = ledger.usage();
        assert!(matches!(
            ledger.import_original_connection_base(unsafe {
                AuthenticatedBaseImport::from_source_checked_original(
                    identity(),
                    [1024, 1024, 2048],
                )
            }),
            Err(PayloadMemoryError::Foreign)
        ));
        assert_eq!(ledger.usage(), before);
        let address = ledger.state.lock().unwrap().native_base.as_deref().unwrap()
            as *const BaseRecord as usize;
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(address, address);
        fn before_credit() {
            assert!(
                crate::hdfs_execution::tests::sender_deallocation::both_freed(),
                "actual original base Box before credit"
            );
        }
        *ledger.test_release.lock().unwrap() = Some(before_credit);
        base.close().unwrap();
        assert!(base.try_retire().unwrap());
        assert_eq!(ledger.usage().reserved, 0);
        assert!(ledger.native_base_usage().unwrap().is_none());
        assert!(
            matches!(
                ledger.import_original_connection_base(unsafe {
                    AuthenticatedBaseImport::from_source_checked_original(
                        identity(),
                        [1024, 1024, 2048],
                    )
                }),
                Err(PayloadMemoryError::Foreign)
            ),
            "actual free never remints affine base import"
        );
    }
    #[test]
    fn shared_data_layout_is_actual_and_foreign_same_type_ledger_cannot_use_source_issuer() {
        use prisena_format_plugin_contract::connection_control_base::{
            StructuralLeaseStorage, StructuralLoanStorage, StructuralRecordStorage,
        };
        assert_eq!(
            Layout::new::<NativeConnectionBaseLease>(),
            Layout::new::<StructuralLeaseStorage>()
        );
        assert_eq!(
            Layout::new::<NativeConnectionBaseLoan>(),
            Layout::new::<Option<StructuralLoanStorage>>()
        );
        assert_eq!(record_layout(), Layout::new::<StructuralRecordStorage>());
        let first = ledger(8192);
        let second = ledger(8192);
        let mut original = import(&first);
        let before_first = first.usage();
        let before_second = second.usage();
        let foreign: Arc<dyn std::any::Any + Send + Sync> = second.clone();
        let mut corrupt = original.storage.clone();
        corrupt.ledger.owner = foreign; // SAME Rust type, different real ledger
        let foreign_lease = NativeConnectionBaseLease { storage: corrupt };
        assert!(matches!(
            unsafe { foreign_lease.reserve_structural(BaseSubowner::Shared, Layout::new::<u64>()) },
            Err(PayloadMemoryError::Foreign)
        ));
        assert_eq!(first.usage(), before_first);
        assert_eq!(second.usage(), before_second);
        drop(foreign_lease);
        original.close().unwrap();
        assert!(original.try_retire().unwrap());
        assert_eq!(first.usage().reserved, 0);
    }
    #[test]
    fn shared_storage_coerces_same_existing_arc_without_carrier_or_record_cycle() {
        let ledger = ledger(8192);
        let before = Arc::strong_count(&ledger);
        let mut original = import(&ledger);
        assert_eq!(
            Arc::strong_count(&ledger),
            before + 1,
            "only SAME existing ledger Arc was cloned"
        );
        let source = original
            .storage
            .ledger
            .owner
            .downcast_ref::<PayloadMemoryLedger>()
            .unwrap();
        assert!(std::ptr::eq(source, ledger.as_ref()));
        let storage = original.clone_storage();
        assert_eq!(Arc::strong_count(&ledger), before + 2);
        drop(storage);
        // BaseRecord is pure data and holds no Scope/Loan/Ledger reference.
        original.close().unwrap();
        assert!(original.try_retire().unwrap());
        drop(original);
        assert_eq!(Arc::strong_count(&ledger), before);
        assert_eq!(Arc::weak_count(&ledger), 0);
    }
    #[test]
    fn exact_known_subset_and_current_share_64m_pressure_burns_attempt_without_refinancing() {
        let ceiling =
            prisena_format_plugin_contract::connection_control_base::WORKER_SHARED_CEILING;
        let ledger = ledger(ceiling);
        let profile =
            super::super::known_structural_subset::KnownStructuralSubset::compiled().unwrap();
        let total = profile.parts.iter().sum::<usize>() as u64;
        let current = ledger
            .open_native_current(CancellationToken::new(), ceiling, ceiling)
            .unwrap();
        let pressure = current
            .context()
            .reserve_native_layout(
                Layout::from_size_align((ceiling - total + 1) as usize, 1).unwrap(),
                0,
            )
            .unwrap();
        let original = || unsafe {
            AuthenticatedBaseImport::from_source_checked_original(identity(), profile.parts)
        };
        let before = ledger.usage();
        assert!(matches!(
            ledger.import_original_connection_base(original()),
            Err(PayloadMemoryError::Capacity)
        ));
        assert_eq!(
            ledger.usage(),
            before,
            "refused import never constructs a Record or changes current debit"
        );
        drop(pressure);
        drop(current);
        assert_eq!(ledger.usage().reserved, 0);
        assert!(
            matches!(
                ledger.import_original_connection_base(original()),
                Err(PayloadMemoryError::Foreign)
            ),
            "freed current capacity cannot retry the same epoch attempt"
        );
        assert!(ledger.native_base_usage().unwrap().is_none());
    }
}
