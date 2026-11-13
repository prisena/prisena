//! One detached genuine original OpenImport CONTROL claim. This POD has no
//! AccountRef, context, Source or counter. Drop never refunds Host money.
use super::*;
use tokio_util::sync::{
    NativeCancellationControlKeeper, NativeCancellationControlOwner, NativeCancellationToken,
};
struct InitialControlClaim {
    bytes: usize,
    pregrant: [u8; 32],
}
struct ControlBoundary {
    pregrant: [u8; 32],
}
// SAFETY: this actual concrete Box and NativeRoot Arc were prepaid by the
// external SAME initial OpenImport CONTROL claim; claim stays in custody outside
// both this owner and Account, so there is no token->Account financial cycle.
unsafe impl NativeCancellationControlOwner for ControlBoundary {
    fn destroy(self: Box<Self>) {
        #[allow(clippy::boxed_local)]
        #[inline(never)]
        fn unbox(v: Box<ControlBoundary>) -> ControlBoundary {
            *v
        }
        let actual = unbox(self); // actual Box frees before external claim settles
        let _same_original_pregrant = actual.pregrant;
    }
}
/// Stored only outside Account, eventually on its existing import-retirement
/// actor. Its real keeper consumes actual node/Notify/ownerBox before this claim.
pub(crate) struct InitialCancellationCustody {
    claim: Option<InitialControlClaim>,
    keeper: Option<NativeCancellationControlKeeper>,
    ping_scope: Option<crate::source_metadata::ping_scope::CanonicalBootstrapPingScope>,
}
impl InitialCancellationCustody {
    pub(crate) fn attach_ping_scope(
        &mut self,
        original: &HdfsExecutionHandle,
        scope: crate::source_metadata::ping_scope::CanonicalBootstrapPingScope,
    ) -> Result<(), HdfsExecutionError> {
        if self.ping_scope.is_some() || !scope.belongs_to_original(original) {
            return Err(HdfsExecutionError::Authority);
        }
        self.ping_scope = Some(scope);
        Ok(())
    }
    pub(crate) fn ping_source_ref(
        &self,
    ) -> Result<bytes::native_funding::ScopeRef, HdfsExecutionError> {
        self.ping_scope
            .as_ref()
            .ok_or(HdfsExecutionError::Authority)?
            .source_ref()
    }
    pub(crate) fn requested_bytes() -> Result<usize, HdfsExecutionError> {
        NativeCancellationToken::native_control_requested_layout()
            .map_err(|_| HdfsExecutionError::Capacity)?
            .size()
            .checked_add(Layout::new::<ControlBoundary>().size())
            .ok_or(HdfsExecutionError::Capacity)
    }
    pub(crate) fn pregrant(&self) -> [u8; 32] {
        self.claim.as_ref().expect("live original claim").pregrant
    }
    pub(crate) fn try_retire(&mut self) -> bool {
        if let Some(scope) = &mut self.ping_scope {
            if !scope.try_retire() {
                return false;
            }
            self.ping_scope.take();
        }
        if self
            .claim
            .as_ref()
            .is_some_and(|claim| Self::requested_bytes().ok() != Some(claim.bytes))
        {
            return false;
        }
        let Some(keeper) = self.keeper.take() else {
            return true;
        };
        match keeper.try_destroy() {
            Ok(()) => {
                let _retired_plain_claim = self.claim.take();
                true
            }
            Err(keeper) => {
                self.keeper = Some(keeper);
                false
            }
        }
    }
}
impl Drop for InitialCancellationCustody {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(keeper) = self.keeper.take() {
                std::mem::forget(keeper);
            }
            return;
        }
        if !self.try_retire()
            && let Some(keeper) = self.keeper.take()
        {
            std::mem::forget(keeper);
        }
    }
}
impl HdfsExecutionOwner {
    /// Native financial import precedes token construction. The local unbound
    /// phase cannot issue Job/context/IO; shutdown is read-only in this phase.
    pub(crate) fn import_native_prejob_original<T: crate::source_metadata::SourceText>(
        profile: HdfsOpenResourceProfile,
        info: &SourceInfo<T>,
        preparation_cancellation: CancellationToken,
        shutdown: CancellationToken,
    ) -> Result<(Self, InitialCancellationCustody), HdfsExecutionError> {
        if preparation_cancellation.is_cancelled()
            || shutdown.is_cancelled()
            || crate::source_range::monotonic_ns().map_err(|_| HdfsExecutionError::Invariant)?
                >= info.operation_deadline_ns
        {
            return Err(HdfsExecutionError::Authority);
        }
        let owner =
            Self::import_prejob_original_open(profile, info, preparation_cancellation, shutdown)?;
        Self::bind_initial_native_control(owner)
    }
    pub(crate) fn import_native_prejob_financial<T: crate::source_metadata::SourceText>(
        requirements:prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements,
        info: &SourceInfo<T>,
        cancellation: CancellationToken,
        shutdown: CancellationToken,
    ) -> Result<(Self, InitialCancellationCustody), HdfsExecutionError> {
        let owner =
            Self::import_prejob_financial_original(requirements, info, cancellation, shutdown)?;
        Self::bind_initial_native_control(owner)
    }
    fn bind_initial_native_control(
        owner: Self,
    ) -> Result<(Self, InitialCancellationCustody), HdfsExecutionError> {
        owner
            .account
            .native_token_required
            .store(true, std::sync::atomic::Ordering::Release);
        let bytes = InitialCancellationCustody::requested_bytes()?;
        // Private initial CONTROL claim only; no current()/Job/producer can
        // escape the token-unbound account, and no HdfsAllocationLoan owns it.
        owner.account.update(|state| {
            if state.phase != Phase::PreJob
                || state.initial_cancel_claimed
                || owner.account.job.get().is_some()
            {
                return Err(HdfsExecutionError::Authority);
            }
            let index = Domain::OpenControl.index();
            let remaining = state.capacity[index]
                .checked_sub(bytes)
                .filter(|n| *n >= state.used[index])
                .ok_or(HdfsExecutionError::Capacity)?;
            state.capacity[index] = remaining;
            state.initial_cancel_claimed = true;
            Ok(())
        })?;
        let claim = InitialControlClaim {
            bytes,
            pregrant: owner.account.pregrant_nonce,
        };
        // Both exact allocations are covered by the claim BEFORE constructors.
        let boundary = Box::new(ControlBoundary {
            pregrant: claim.pregrant,
        });
        // SAFETY: genuine original initial CONTROL claim above; no AccountRef
        // is inside NativeRoot, owner Box or the outside financial custody.
        let (token, keeper) = unsafe { NativeCancellationToken::from_prepaid_control(boundary) };
        {
            let mut slot = owner
                .account
                .native_cancellation
                .lock()
                .map_err(|_| HdfsExecutionError::Invariant)?;
            if slot.is_some() {
                return Err(HdfsExecutionError::Invariant);
            }
            *slot = Some(token);
        }
        Ok((
            owner,
            InitialCancellationCustody {
                claim: Some(claim),
                keeper: Some(keeper),
                ping_scope: None,
            },
        ))
    }
    pub(crate) fn native_cancellation(&self) -> Option<NativeCancellationToken> {
        self.account
            .native_cancellation
            .lock()
            .ok()
            .and_then(|token| token.clone())
    }
}
impl HdfsExecutionHandle {
    pub(crate) fn native_cancellation(&self) -> Option<NativeCancellationToken> {
        self.account
            .native_cancellation
            .lock()
            .ok()
            .and_then(|token| token.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn genuine_initial_control_predebit_has_no_account_arc_cycle_and_native_cancel_is_distinct() {
        let info = crate::hdfs_execution::tests::info();
        let profile = crate::hdfs_execution::tests::profile();
        let worker = CancellationToken::new();
        let (owner, mut custody) = HdfsExecutionOwner::import_native_prejob_original(
            profile,
            &info,
            CancellationToken::new(),
            worker.clone(),
        )
        .unwrap();
        let token = owner.native_cancellation().unwrap();
        let used = owner.account.state.lock().unwrap().capacity[Domain::OpenControl.index()];
        assert_eq!(
            used,
            info.open_control_predebited_bytes
                - InitialCancellationCustody::requested_bytes().unwrap()
        );
        owner.bind_actual_job("actual-native-job").unwrap();
        assert!(!custody.try_retire(), "Account still owns native token");
        token.cancel();
        assert!(!worker.is_cancelled());
        assert!(owner.handle().check_current().is_err());
        let (_, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Account>())
            .unwrap();
        let address = (Arc::as_ptr(owner.account.0.as_ref().unwrap()) as usize)
            .checked_sub(offset)
            .unwrap();
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(address, address);
        drop(owner);
        assert!(
            crate::hdfs_execution::tests::sender_deallocation::both_freed(),
            "outside token custody cannot retain financial AccountArc"
        );
        assert!(
            !custody.try_retire(),
            "actual independent token alias remains"
        );
        drop(token);
        assert!(
            custody.try_retire(),
            "actual last alias/root/Notify/ownerBox then initial claim"
        );
    }
    #[test]
    fn insufficient_original_initial_control_refuses_before_native_token_constructor() {
        let mut info = crate::hdfs_execution::tests::info();
        info.open_control_predebited_bytes = 1;
        assert!(matches!(
            HdfsExecutionOwner::import_native_prejob_original(
                crate::hdfs_execution::tests::profile(),
                &info,
                CancellationToken::new(),
                CancellationToken::new()
            ),
            Err(HdfsExecutionError::Capacity)
        ));
    }
}
