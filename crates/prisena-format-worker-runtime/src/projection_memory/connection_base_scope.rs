//! Outside physical custody of the SAME connection's typed structural base.
//! Raw source borrowing is available only through ConnectionControlScopeRef's
//! source-private unsafe contract; this bridge cannot qualify a constructor.
use super::PayloadMemoryError;
use super::connection_base::{BaseSubowner, NativeConnectionBaseLease, NativeConnectionBaseLoan};
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, ConnectionControlScopeRef, Error,
    RequestedLayout, ScopeRef,
};
use prisena_format_plugin_contract::connection_control_base::{
    StructuralChargeStorage, StructuralScopeStorage,
};
use std::{alloc::Layout, mem::ManuallyDrop, sync::Arc};

#[repr(transparent)]
struct Scope {
    storage: StructuralScopeStorage,
}
const _: () = {
    assert!(size_of::<Scope>() == size_of::<StructuralScopeStorage>());
    assert!(align_of::<Scope>() == align_of::<StructuralScopeStorage>());
};
impl Scope {
    fn destroy_after_actual_arc_free(mut self) {
        // SAFETY: only the outside keeper's consuming Arc::try_unwrap calls it.
        let payment = unsafe { ManuallyDrop::take(&mut self.storage.shell_payment) };
        drop(self);
        drop(payment.map(NativeConnectionBaseLoan::from_storage));
    }
}
#[repr(transparent)]
struct StructuralChargeOwner {
    storage: StructuralChargeStorage,
}
const _: () = {
    assert!(size_of::<StructuralChargeOwner>() == size_of::<StructuralChargeStorage>());
    assert!(align_of::<StructuralChargeOwner>() == align_of::<StructuralChargeStorage>());
};
// SAFETY: all actual requested source layouts and this concrete owner Box are
// debited before construction; the selected source destroys its covered backing
// before destroying Charge. This boundary then physically frees the Box first.
unsafe impl AllocationOwner for StructuralChargeOwner {
    fn destroy(self: Box<Self>) {
        #[allow(clippy::boxed_local)]
        #[inline(never)]
        fn unbox(owner: Box<StructuralChargeOwner>) -> StructuralChargeOwner {
            *owner
        }
        let mut owner = unbox(self);
        let payment = owner
            .storage
            .payment
            .take()
            .map(NativeConnectionBaseLoan::from_storage);
        drop(owner.storage.scope);
        drop(payment);
    }
}
fn error(e: PayloadMemoryError) -> Error {
    match e {
        PayloadMemoryError::Capacity => Error::Refused,
        _ => Error::UnknownOwnership,
    }
}
// SAFETY: the raw scope cannot escape through a safe extractor. ONLY selected
// concrete structural source constructors may obtain it through the typed unsafe
// ConnectionControlScopeRef borrow. Explicit zero IPC is mandatory. No layout,
// amount, Role or generic F/T classification chooses a base in this bridge.
unsafe impl AllocationScope for Scope {
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        if request.total_ipc_bytes()? != 0
            || self.storage.subowner == BaseSubowner::Shared
            || !(super::known_structural_subset::matches_store_family(request.actual)
                || super::known_structural_subset::matches_receive_frame_family(request.actual)
                || super::known_structural_subset::matches_inner_family(request.actual))
        {
            return Err(Error::ScopeMismatch);
        }
        let total = request
            .actual
            .iter()
            .try_fold(0usize, |n, actual| {
                n.checked_add(actual.layout.size()).ok_or(Error::Capacity)
            })?
            .checked_add(Layout::new::<StructuralChargeOwner>().size())
            .ok_or(Error::Capacity)?;
        let layout = Layout::from_size_align(total, 1).map_err(|_| Error::Capacity)?;
        // SAFETY: this source-specific Scope exists only inside the qualified
        // affine installation and the typed borrow contract described above.
        let payment = unsafe {
            NativeConnectionBaseLease::reserve_from_storage(
                &self.storage.base,
                self.storage.subowner,
                layout,
            )
        }
        .map_err(error)?;
        Ok(unsafe {
            Charge::from_prepaid_owner(Box::new(StructuralChargeOwner {
                storage: StructuralChargeStorage {
                    payment: Some(payment.into_storage()),
                    scope: self,
                },
            }))
        })
    }
}

use prisena_format_plugin_contract::connection_control_base::{
    StructuralCanonicalScopeStorage, StructuralCustodyStorage,
};
trait CanonicalScopeStorageExt {
    fn source_ref(&self) -> Result<ConnectionControlScopeRef, PayloadMemoryError>;
    fn try_retire(&mut self) -> bool;
}
impl CanonicalScopeStorageExt for StructuralCanonicalScopeStorage {
    fn source_ref(&self) -> Result<ConnectionControlScopeRef, PayloadMemoryError> {
        let erased = self.scope.as_ref().ok_or(PayloadMemoryError::Closed)?;
        let scope = erased
            .clone()
            .downcast::<Scope>()
            .map_err(|_| PayloadMemoryError::Foreign)?;
        Ok(unsafe {
            ConnectionControlScopeRef::from_prepaid_scope(ScopeRef::from_prepaid_scope(scope))
        })
    }
    fn try_retire(&mut self) -> bool {
        let Some(erased) = self.scope.take() else {
            return true;
        };
        let scope = match erased.downcast::<Scope>() {
            Ok(scope) => scope,
            Err(erased) => {
                self.scope = Some(erased);
                return false;
            }
        };
        match Arc::try_unwrap(scope) {
            Ok(scope) => {
                scope.destroy_after_actual_arc_free();
                true
            }
            Err(scope) => {
                self.scope = Some(scope);
                false
            }
        }
    }
}
fn new_scope(
    base: &NativeConnectionBaseLease,
    subowner: BaseSubowner,
) -> Result<StructuralCanonicalScopeStorage, PayloadMemoryError> {
    let layout = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<Scope>())
        .map_err(|_| PayloadMemoryError::Capacity)?
        .0
        .pad_to_align();
    let shell_payment = unsafe { base.reserve_structural(subowner, layout) }?;
    let scope: Arc<dyn std::any::Any + Send + Sync> = Arc::new(Scope {
        storage: StructuralScopeStorage {
            base: base.clone_storage(),
            subowner,
            shell_payment: ManuallyDrop::new(Some(shell_payment.into_storage())),
        },
    });
    Ok(StructuralCanonicalScopeStorage { scope: Some(scope) })
}
/// Runtime finalizer over the SAME actual data stored inside the shared root.
/// This stack wrapper allocates no carrier Box/Arc and issues no new credit.
pub(crate) struct NativeConnectionBaseCustody {
    storage: Option<StructuralCustodyStorage>,
}
impl std::ops::Deref for NativeConnectionBaseCustody {
    type Target = StructuralCustodyStorage;
    fn deref(&self) -> &Self::Target {
        self.storage.as_ref().expect("live native custody")
    }
}
impl std::ops::DerefMut for NativeConnectionBaseCustody {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.storage.as_mut().expect("live native custody")
    }
}
/// Nominal SAME runtime/epoch/base source stamp, not a new loan/current or
/// source permission. Its only Arc is existing DATA ledger, never Job/Runtime/
/// Scope or RetainedCurrentEntry. Private construction, noDefault/serde/Clone.
pub(crate) struct NativeMetadataEpiloguePermit {
    source: prisena_format_plugin_contract::connection_control_base::StructuralLeaseStorage,
    runtime_identity: usize,
}
impl NativeMetadataEpiloguePermit {
    fn issuer(&self) -> Result<(), PayloadMemoryError> {
        let issuer = self
            .source
            .ledger
            .issuer
            .upgrade()
            .ok_or(PayloadMemoryError::Closed)?;
        if !Arc::ptr_eq(&issuer, &self.source.ledger.owner) {
            return Err(PayloadMemoryError::Foreign);
        }
        let ledger = self
            .source
            .ledger
            .owner
            .downcast_ref::<super::PayloadMemoryLedger>()
            .ok_or(PayloadMemoryError::Foreign)?;
        ledger.update(|state| {
            let record = state
                .native_base
                .as_deref()
                .ok_or(PayloadMemoryError::Closed)?;
            if record.identity != self.source.identity {
                return Err(PayloadMemoryError::Foreign);
            }
            Ok(())
        })
    }
    pub(crate) fn validate(
        &self,
        runtime_identity: usize,
        context: &prisena_format_plugin_contract::grpc_wire::CallContext,
    ) -> Result<(), PayloadMemoryError> {
        self.issuer()?;
        let id = &self.source.identity;
        if id.worker_epoch_len == 0 || usize::from(id.worker_epoch_len) > id.worker_epoch.len() {
            return Err(PayloadMemoryError::Foreign);
        }
        if runtime_identity == 0
            || runtime_identity != self.runtime_identity
            || context.connection_epoch != id.connection_epoch
            || context.worker_epoch.as_deref().map(str::as_bytes)
                != Some(&id.worker_epoch[..usize::from(id.worker_epoch_len)])
        {
            return Err(PayloadMemoryError::Foreign);
        }
        Ok(())
    }
    pub(crate) fn validate_runtime(
        &self,
        ledger: &Arc<super::PayloadMemoryLedger>,
        context: &prisena_format_plugin_contract::grpc_wire::CallContext,
    ) -> Result<(), PayloadMemoryError> {
        self.validate(self.runtime_identity, context)?;
        if !self
            .source
            .ledger
            .owner
            .downcast_ref::<super::PayloadMemoryLedger>()
            .is_some_and(|actual| std::ptr::eq(actual, Arc::as_ptr(ledger)))
        {
            return Err(PayloadMemoryError::Foreign);
        }
        Ok(())
    }
}
impl NativeConnectionBaseCustody {
    pub(crate) fn new(base: NativeConnectionBaseLease) -> Self {
        Self::from_storage(StructuralCustodyStorage {
            base: base.into_storage(),
            scopes: [None, None, None],
            closed: false,
            retired: false,
            preparation_attempted: false,
            shared_root_payment: None,
            metadata_epilogue_payment: ManuallyDrop::new(None),
            metadata_epilogue_runtime: 0,
            inner_retirements: [None, None],
        })
    }
    pub(crate) fn from_storage(storage: StructuralCustodyStorage) -> Self {
        Self {
            storage: Some(storage),
        }
    }
    pub(crate) fn into_storage(mut self) -> StructuralCustodyStorage {
        self.storage.take().expect("live custody")
    }
    fn base(&self) -> NativeConnectionBaseLease {
        NativeConnectionBaseLease::from_storage(self.base.clone())
    }
    pub(crate) fn prepare_source_scopes(&mut self) -> Result<(), PayloadMemoryError> {
        if self.preparation_attempted || self.closed || self.retired {
            return Err(PayloadMemoryError::Foreign);
        }
        self.preparation_attempted = true;
        let base = self.base();
        for (index, part) in [
            BaseSubowner::Control,
            BaseSubowner::Bulk,
            BaseSubowner::Shared,
        ]
        .into_iter()
        .enumerate()
        {
            self.scopes[index] = Some(new_scope(&base, part)?);
        }
        Ok(())
    }
    /// Adopt only the actual selected binding controller Box and SAME binding
    /// stdMutex backend, never generic F/T/Role/received-layout bookkeeping.
    pub(crate) fn adopt_shared_root(&mut self) -> Result<(), PayloadMemoryError> {
        if self.shared_root_payment.is_some() || self.closed {
            return Err(PayloadMemoryError::Foreign);
        }
        let layouts = super::known_structural_subset::shared_root_requested_layouts()?;
        let bytes = layouts.iter().try_fold(0usize, |n, layout| {
            n.checked_add(layout.size())
                .ok_or(PayloadMemoryError::Capacity)
        })?;
        let layout = Layout::from_size_align(bytes, 1).map_err(|_| PayloadMemoryError::Capacity)?;
        self.shared_root_payment = Some(
            unsafe { self.base().reserve_structural(BaseSubowner::Shared, layout) }?.into_storage(),
        );
        Ok(())
    }
    /// Actual fixed Shared original, issued ONCE before any native epilogue
    /// use. This cannot borrow an Open/bootstrap/current or received amount.
    pub(crate) fn prepare_metadata_epilogue_source(
        &mut self,
        runtime_identity: usize,
        context: &prisena_format_plugin_contract::grpc_wire::CallContext,
    ) -> Result<(), PayloadMemoryError> {
        let id = &self.base.identity;
        if id.worker_epoch_len == 0 || usize::from(id.worker_epoch_len) > id.worker_epoch.len() {
            return Err(PayloadMemoryError::Foreign);
        }
        if runtime_identity == 0
            || self.closed
            || self.retired
            || self.metadata_epilogue_payment.is_some()
            || self.metadata_epilogue_runtime != 0
        {
            return Err(PayloadMemoryError::Foreign);
        }
        let permit = NativeMetadataEpiloguePermit {
            source: self.base.clone(),
            runtime_identity,
        };
        permit.validate(runtime_identity, context)?;
        let payment = unsafe { self.base().reserve_metadata_epilogue() }?;
        self.metadata_epilogue_payment = ManuallyDrop::new(Some(payment.into_storage()));
        self.metadata_epilogue_runtime = runtime_identity;
        Ok(())
    }
    pub(crate) fn metadata_epilogue_permit(
        &self,
        context: &prisena_format_plugin_contract::grpc_wire::CallContext,
    ) -> Result<NativeMetadataEpiloguePermit, PayloadMemoryError> {
        Self::storage_metadata_epilogue_permit(self, context)
    }
    pub(crate) fn storage_metadata_epilogue_permit(
        storage: &StructuralCustodyStorage,
        context: &prisena_format_plugin_contract::grpc_wire::CallContext,
    ) -> Result<NativeMetadataEpiloguePermit, PayloadMemoryError> {
        if storage.metadata_epilogue_payment.is_none() || storage.metadata_epilogue_runtime == 0 {
            return Err(PayloadMemoryError::Closed);
        }
        let permit = NativeMetadataEpiloguePermit {
            source: storage.base.clone(),
            runtime_identity: storage.metadata_epilogue_runtime,
        };
        permit.validate(permit.runtime_identity, context)?;
        Ok(permit)
    }
    /// # Safety
    /// Called ONLY by the actual outside wholeRuntimeState consumer after its
    /// last Arc shell, stdMutex/backend, RuntimeState fields and fixedslot have
    /// physically freed. BindingBoxfree/slotclear/aliascounts are insufficient.
    /// SAME original/custody retained through unknown or latealias; no bool.
    pub(crate) unsafe fn metadata_epilogue_after_actual_runtime_free(
        &mut self,
        permit: NativeMetadataEpiloguePermit,
    ) -> Result<(), PayloadMemoryError> {
        permit.issuer()?;
        if self.metadata_epilogue_payment.is_none()
            || self.metadata_epilogue_runtime != permit.runtime_identity
            || self.base.identity != permit.source.identity
            || !Arc::ptr_eq(&self.base.ledger.owner, &permit.source.ledger.owner)
            || !std::sync::Weak::ptr_eq(&self.base.ledger.issuer, &permit.source.ledger.issuer)
        {
            return Err(PayloadMemoryError::Foreign);
        }
        let payment = unsafe { ManuallyDrop::take(&mut self.metadata_epilogue_payment) };
        self.metadata_epilogue_payment = ManuallyDrop::new(None);
        self.metadata_epilogue_runtime = 0;
        drop(permit);
        drop(payment.map(NativeConnectionBaseLoan::from_storage));
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn source_scopes(
        &self,
    ) -> Result<[ConnectionControlScopeRef; 3], PayloadMemoryError> {
        if self.closed {
            return Err(PayloadMemoryError::Closed);
        }
        Self::storage_source_scopes(self)
    }
    pub(crate) fn storage_source_scopes(
        storage: &StructuralCustodyStorage,
    ) -> Result<[ConnectionControlScopeRef; 3], PayloadMemoryError> {
        if storage.closed {
            return Err(PayloadMemoryError::Closed);
        }
        Ok([
            storage.scopes[0]
                .as_ref()
                .ok_or(PayloadMemoryError::Closed)?
                .source_ref()?,
            storage.scopes[1]
                .as_ref()
                .ok_or(PayloadMemoryError::Closed)?
                .source_ref()?,
            storage.scopes[2]
                .as_ref()
                .ok_or(PayloadMemoryError::Closed)?
                .source_ref()?,
        ])
    }
    /// # Safety
    /// Actual SAME binding controller Box AND selected stdMutex native backend
    /// are physically freed. Serve completion/count/ACK/alias drop is not proof.
    pub(crate) unsafe fn shared_root_physically_freed(&mut self) {
        drop(
            self.shared_root_payment
                .take()
                .map(NativeConnectionBaseLoan::from_storage),
        );
    }
    pub(crate) fn try_retire(&mut self) -> Result<bool, PayloadMemoryError> {
        if self.retired {
            return Ok(true);
        }
        if !self.closed {
            self.base().close()?;
            self.closed = true;
        }
        // Actual Inner children contain original scope refs/invoices. Retire
        // their OUTSIDE keepers before asking the canonical scopes to be unique.
        let mut actual_free = true;
        for index in 0..2 {
            if let Some(mut keeper) = self.inner_retirements[index].take() {
                match keeper.try_retire() {
                    Ok(true) => drop(keeper),
                    Ok(false) => {
                        self.inner_retirements[index] = Some(keeper);
                        actual_free = false;
                    }
                    Err(_) => {
                        self.inner_retirements[index] = Some(keeper);
                        self.base().poison_original();
                        return Err(PayloadMemoryError::Invariant);
                    }
                }
            }
        }
        for scope in self.scopes.iter_mut().flatten() {
            actual_free &= scope.try_retire();
        }
        if !actual_free
            || self.shared_root_payment.is_some()
            || self.metadata_epilogue_payment.is_some()
        {
            return Ok(false);
        }
        self.retired = self.base().try_retire()?;
        if self.retired && self.base().ledger_has_base()? {
            return Err(PayloadMemoryError::Invariant);
        }
        Ok(self.retired)
    }
}
impl Drop for NativeConnectionBaseCustody {
    fn drop(&mut self) {
        if self.storage.is_some() {
            let _ = self.try_retire();
        }
    }
}

impl NativeConnectionBaseCustody {
    pub(crate) fn prepay_process_metadata_source(&mut self) -> Result<(), PayloadMemoryError> {
        if self.metadata_epilogue_payment.is_some() || self.metadata_epilogue_runtime != 0 {
            return Err(PayloadMemoryError::Foreign);
        }
        let payment = unsafe { self.base().reserve_metadata_epilogue() }?;
        self.metadata_epilogue_payment = ManuallyDrop::new(Some(payment.into_storage()));
        Ok(())
    }
    pub(crate) fn bind_prepaid_process_metadata_runtime(
        &mut self,
        runtime: usize,
        context: &prisena_format_plugin_contract::grpc_wire::CallContext,
    ) -> Result<(), PayloadMemoryError> {
        let identity = self.base.identity;
        if runtime == 0
            || self.metadata_epilogue_runtime != 0
            || self.metadata_epilogue_payment.is_none()
            || context.connection_epoch != identity.connection_epoch
            || context.worker_epoch.as_deref().map(str::as_bytes)
                != Some(&identity.worker_epoch[..usize::from(identity.worker_epoch_len)])
        {
            return Err(PayloadMemoryError::Foreign);
        }
        self.metadata_epilogue_runtime = runtime;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projection_memory::{
        AuthenticatedBaseImport, ConnectionBaseIdentity, PayloadMemoryLedger,
    };
    use bytes::native_funding::{AllocationRequest, IpcCharge, IpcSubshare};
    use tokio::sync::Notify;
    use tokio_util::sync::CancellationToken;
    fn original() -> (Arc<PayloadMemoryLedger>, NativeConnectionBaseLease) {
        let ledger = PayloadMemoryLedger::new(
            64 * 1024 * 1024,
            64,
            CancellationToken::new(),
            Arc::new(Notify::new()),
        );
        let mut epoch = [0; 128];
        epoch[..6].copy_from_slice(b"worker");
        let base = ledger
            .import_original_connection_base(unsafe {
                AuthenticatedBaseImport::from_source_checked_original(
                    ConnectionBaseIdentity {
                        worker_epoch: epoch,
                        worker_epoch_len: 6,
                        connection_epoch: 1,
                        control_generation: [1; 32],
                        bulk_generation: [2; 32],
                        nonce: [3; 32],
                        profile: [4; 32],
                    },
                    [4096, 4096, 4096],
                )
            })
            .unwrap();
        (ledger, base)
    }
    fn custody(base: NativeConnectionBaseLease) -> NativeConnectionBaseCustody {
        let mut owner = NativeConnectionBaseCustody::new(base);
        owner.prepare_source_scopes().unwrap();
        owner
    }
    #[test]
    fn exact_source_aliases_hold_same_base_and_scope_arcs_physically_free_before_credit() {
        let (ledger, base) = original();
        let mut owner = custody(base);
        assert_eq!(ledger.usage().operations, 0);
        let scopes = owner.source_scopes().unwrap();
        let [control, bulk, shared] = scopes;
        let (layout, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Scope>())
            .unwrap();
        assert!(layout.size() > 0);
        let control_address =
            (Arc::as_ptr(owner.scopes[0].as_ref().unwrap().scope.as_ref().unwrap()) as *const ()
                as usize)
                - offset;
        let bulk_address = (Arc::as_ptr(owner.scopes[1].as_ref().unwrap().scope.as_ref().unwrap())
            as *const () as usize)
            - offset;
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(
            control_address,
            bulk_address,
        );
        let request =
            tonic::transport::server::NativeConnectionOrigin::stream_store_requested_layouts(4)
                .unwrap();
        let raw = unsafe { control.as_source_scope() };
        let charge = raw
            .reserve_request(AllocationRequest {
                actual: &request,
                ipc: IpcCharge::Control,
            })
            .unwrap();
        let reserved = ledger.usage().reserved;
        assert!(!owner.try_retire().unwrap());
        drop((control, bulk, shared));
        assert!(!owner.try_retire().unwrap());
        assert_eq!(ledger.usage().reserved, reserved);
        drop(charge);
        assert!(owner.try_retire().unwrap());
        assert!(crate::hdfs_execution::tests::sender_deallocation::both_freed());
        assert_eq!(ledger.usage().reserved, 0);
        assert!(ledger.native_base_usage().unwrap().is_none());
        assert!(owner.try_retire().unwrap());
    }
    #[test]
    fn base_scope_rejects_ipc_and_legacy_before_any_construction() {
        let (ledger, base) = original();
        let mut owner = custody(base);
        let scopes = owner.source_scopes().unwrap();
        let raw = unsafe { scopes[0].as_source_scope() };
        let request =
            tonic::transport::server::NativeConnectionOrigin::stream_store_requested_layouts(4)
                .unwrap();
        let before = ledger.native_base_usage().unwrap();
        assert!(raw.reserve(&request).is_err());
        assert!(
            raw.reserve_request(AllocationRequest {
                actual: &request,
                ipc: IpcCharge::Subshares(&[IpcSubshare {
                    layout_index: 0,
                    bytes: 128
                }])
            })
            .is_err()
        );
        assert_eq!(ledger.native_base_usage().unwrap(), before);
        drop(scopes);
        assert!(owner.try_retire().unwrap());
    }
    #[test]
    fn source_wrappers_have_shared_actual_storage_layout_and_same_alias_lifetime() {
        use prisena_format_plugin_contract::connection_control_base::{
            StructuralChargeStorage, StructuralScopeStorage,
        };
        assert_eq!(
            Layout::new::<Scope>(),
            Layout::new::<StructuralScopeStorage>()
        );
        assert_eq!(
            Layout::new::<StructuralChargeOwner>(),
            Layout::new::<StructuralChargeStorage>()
        );
        let (ledger, base) = original();
        let mut owner = custody(base);
        let scopes = owner.source_scopes().unwrap();
        let alias = scopes[0].clone();
        let held = ledger.native_base_usage().unwrap().unwrap();
        drop(scopes);
        assert!(!owner.try_retire().unwrap());
        assert_eq!(
            ledger.native_base_usage().unwrap().unwrap().reserved,
            held.reserved
        );
        drop(alias);
        assert!(owner.try_retire().unwrap());
        assert_eq!(ledger.usage().reserved, 0);
    }
    #[test]
    fn unknown_family_shared_lane_and_unselected_capacity_refuse_without_debit() {
        let (ledger, base) = original();
        let mut owner = custody(base);
        let scopes = owner.source_scopes().unwrap();
        let before = ledger.native_base_usage().unwrap();
        let known =
            tonic::transport::server::NativeConnectionOrigin::stream_store_requested_layouts(4)
                .unwrap();
        let unknown =
            tonic::transport::server::NativeConnectionOrigin::stream_store_requested_layouts(16)
                .unwrap();
        for (scope, actual) in [(&scopes[2], &known), (&scopes[0], &unknown)] {
            let raw = unsafe { scope.as_source_scope() };
            assert!(
                raw.reserve_request(AllocationRequest {
                    actual,
                    ipc: IpcCharge::Control
                })
                .is_err()
            );
        }
        assert_eq!(ledger.native_base_usage().unwrap(), before);
        drop(scopes);
        assert!(owner.try_retire().unwrap());
    }
}
