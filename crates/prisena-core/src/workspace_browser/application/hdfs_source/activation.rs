//! Original native Root activation ownership (ADR-0235 decision 7/design §9).
//! Configuration, an existing Engine, or equal display paths cannot mint it.
//! Only accepted Open Root or an accepted native Gesture issues continuation.
use super::*;
mod file_open;
pub(crate) use file_open::HdfsFileOpenSeed;

// Native Workspace Root IDs are `root-` plus a checked u64 counter.
const ROOT_ID_BYTES: usize = 25;

/// Created only from the native Open Root route's original pre-unlock capture.
/// No serde, Clone, credentials or Browser lease. Its original Root account is
/// transferred through binding and the first accepted Root observation.
pub struct HdfsRootActivationSeed {
    scope: HdfsMountScope,
    account: ledger::RootAccount,
    _payment: ledger::RootReservation,
    // Keep the pre-unlock capture's own inline payment until the seed retires.
    _capture: Option<crate::connection_registry::hdfs_access::HdfsMountedRootCapture>,
}
impl HdfsRootActivationSeed {
    pub fn from_capture(
        capture: crate::connection_registry::hdfs_access::HdfsMountedRootCapture,
    ) -> Result<Self, HdfsAccessFailure> {
        let mut seed = Self::new(capture.scope().clone(), capture.account().clone())?;
        seed._capture = Some(capture);
        Ok(seed)
    }
    pub(crate) fn new(
        scope: HdfsMountScope,
        account: ledger::RootAccount,
    ) -> Result<Self, HdfsAccessFailure> {
        if !scope.is_current() {
            return Err(HdfsAccessFailure::Authority);
        }
        let payment = account
            .reserve_owned(
                std::mem::size_of::<Self>()
                    + std::mem::size_of::<BoundHdfsActivationSeed>()
                    + ROOT_ID_BYTES,
            )
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(Self {
            scope,
            account,
            _payment: payment,
            _capture: None,
        })
    }
    pub(crate) fn matches_facts(&self, facts: &crate::workspace_root::RemoteRootFacts) -> bool {
        self.scope.matches_root(
            &facts.mount_id,
            &facts.connection_id,
            &facts.connection_revision,
        )
    }
    pub(crate) fn bind(
        self,
        root: &str,
        generation: u64,
    ) -> Result<BoundHdfsActivationSeed, HdfsAccessFailure> {
        if root.is_empty()
            || root.len() > ROOT_ID_BYTES
            || generation == 0
            || !self.scope.is_current()
        {
            return Err(HdfsAccessFailure::Authority);
        }
        Ok(BoundHdfsActivationSeed {
            root: root.to_owned(),
            generation,
            seed: self,
        })
    }
}

pub(crate) struct BoundHdfsActivationSeed {
    root: String,
    generation: u64,
    seed: HdfsRootActivationSeed,
}
impl BoundHdfsActivationSeed {
    pub(crate) fn matches(&self, root: &str, generation: u64, scope: &HdfsMountScope) -> bool {
        self.root == root && self.generation == generation && self.seed.scope.same(scope)
    }
    pub(crate) fn context(&self) -> HdfsSeedContext {
        HdfsSeedContext {
            account: self.seed.account.clone(),
            scope: self.seed.scope.clone(),
        }
    }
}
pub(crate) struct HdfsSeedContext {
    pub account: ledger::RootAccount,
    pub scope: HdfsMountScope,
}

struct ActivationIdentity {
    window: OwnerId,
    root: BrowserRootId,
    generation: u64,
    mount: MountAuthorityEpoch,
    binding: BindingRevision,
    scope: HdfsMountScope,
    account: ledger::RootAccount,
    _payment: ledger::RootReservation,
}
impl ActivationIdentity {
    fn matches_state(&self, state: &State) -> bool {
        state.live
            && !state.rebinding
            && state.owner.window == self.window
            && state.root.as_ref() == Some(&self.root)
            && state.mount == self.mount
            && state.binding.as_ref() == Some(&self.binding)
            && state
                .hdfs_scope
                .as_ref()
                .is_some_and(|scope| self.scope.same(scope))
    }
    fn matches_configuration(
        &self,
        window: OwnerId,
        root: &str,
        generation: u64,
        connection: &ConnectionProjection,
        mount: &MountedRootProjection,
    ) -> bool {
        self.window == window
            && self.root.0 == root
            && self.generation == generation
            && self.scope.matches(
                &mount.mount_id,
                &connection.connection_id,
                &connection.connection_revision,
                &connection.credential_binding_id,
            )
            && matches!(&mount.root, crate::application_settings::MountedRootScopeV1::Hdfs(root) if root.root() == self.scope.root())
    }
}

/// Metadata prepared for one native command. An unaccepted Gesture candidate
/// has no activation authority and is destroyed on document replacement.
pub(in crate::workspace_browser::application) struct HdfsActivationPreparation {
    identity: ControlArc<ActivationIdentity>,
    open: Option<BoundHdfsActivationSeed>,
}
impl HdfsActivationPreparation {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        account: ledger::RootAccount,
        window: OwnerId,
        root: &BrowserRootId,
        generation: u64,
        mount: MountAuthorityEpoch,
        binding: &BindingRevision,
        scope: HdfsMountScope,
        open: Option<BoundHdfsActivationSeed>,
    ) -> Result<Self, HdfsAccessFailure> {
        let payment = account
            .reserve_owned(
                std::mem::size_of::<ActivationIdentity>()
                    + 2 * std::mem::size_of::<usize>()
                    + root.0.len()
                    + binding.connection.len()
                    + binding.revision.len()
                    + binding.binding.len()
                    + binding.endpoint.len(),
            )
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(Self {
            identity: ControlArc::new(ActivationIdentity {
                window,
                root: root.clone(),
                generation,
                mount,
                binding: binding.clone(),
                scope,
                account,
                _payment: payment,
            }),
            open,
        })
    }
    pub(super) fn is_open(&self) -> bool {
        self.open.as_ref().is_some_and(|seed| {
            seed.matches(
                &self.identity.root.0,
                self.identity.generation,
                &self.identity.scope,
            )
        })
    }
    fn issue(self) -> HdfsActivationContinuation {
        HdfsActivationContinuation {
            identity: self.identity,
        }
    }
}

/// Issued only after the native core accepted the original activation command.
/// A document replacement aliases this exact owner; it never synthesizes one.
pub(in crate::workspace_browser::application) struct HdfsActivationContinuation {
    identity: ControlArc<ActivationIdentity>,
}
impl Clone for HdfsActivationContinuation {
    fn clone(&self) -> Self {
        Self {
            identity: self.identity.clone(),
        }
    }
}
pub(in crate::workspace_browser::application) struct HdfsDocumentResume {
    document: OwnerDocumentEpoch,
    continuation: HdfsActivationContinuation,
}
pub(super) struct HdfsActivationContext {
    pub account: ledger::RootAccount,
    pub mount: MountAuthorityEpoch,
    pub continuing: bool,
    pub scope: HdfsMountScope,
}

pub(super) fn context(
    state: &State,
    root: &str,
    generation: u64,
    connection: &ConnectionProjection,
    mount: &MountedRootProjection,
) -> Option<HdfsActivationContext> {
    let matches = |identity: &ActivationIdentity| {
        identity.matches_configuration(state.owner.window, root, generation, connection, mount)
    };
    if let Some(resume) = &state.hdfs_resume
        && resume.document == state.owner.document
        && matches(&resume.continuation.identity)
    {
        return Some(HdfsActivationContext {
            account: resume.continuation.identity.account.clone(),
            mount: resume.continuation.identity.mount,
            continuing: true,
            scope: resume.continuation.identity.scope.clone(),
        });
    }
    if let Some(prepared) = &state.hdfs_prepared
        && prepared.is_open()
        && matches(&prepared.identity)
    {
        return Some(HdfsActivationContext {
            account: prepared.identity.account.clone(),
            mount: prepared.identity.mount,
            continuing: false,
            scope: prepared.identity.scope.clone(),
        });
    }
    None
}

/// Only called at document retirement, after assigning its new native epoch.
pub(in crate::workspace_browser::application) fn retire_document(state: &mut State) {
    state.hdfs_resume = state
        .hdfs_activation
        .as_ref()
        .filter(|owner| owner.identity.matches_state(state))
        .map(|owner| HdfsDocumentResume {
            document: state.owner.document,
            continuation: owner.clone(),
        });
    let keep_open = state
        .hdfs_prepared
        .as_ref()
        .is_some_and(|prepared| prepared.is_open() && prepared.identity.matches_state(state));
    if !keep_open {
        state.hdfs_prepared = None;
    }
    // Keep only an original unconsumed Open Root, never Engine existence.
    if state.hdfs_scope.is_some() && !keep_open {
        state.mount_activation = false;
    }
}
pub(in crate::workspace_browser::application) fn can_resume(state: &State) -> bool {
    state.hdfs_resume.as_ref().is_some_and(|resume| {
        resume.document == state.owner.document && resume.continuation.identity.matches_state(state)
    })
}
pub(in crate::workspace_browser::application) fn can_mount(state: &State) -> bool {
    state.hdfs_scope.is_none()
        || state
            .hdfs_prepared
            .as_ref()
            .is_some_and(|prepared| prepared.is_open() && prepared.identity.matches_state(state))
}
pub(in crate::workspace_browser::application) fn accepted(
    state: &mut State,
    native_activation: bool,
    resumed: bool,
) {
    if resumed {
        state.hdfs_resume = None;
    }
    if native_activation
        && state
            .hdfs_prepared
            .as_ref()
            .is_some_and(|prepared| prepared.identity.matches_state(state))
    {
        state.hdfs_activation = state
            .hdfs_prepared
            .take()
            .map(HdfsActivationPreparation::issue);
        state.hdfs_resume = None;
    }
}
pub(in crate::workspace_browser::application) fn clear(state: &mut State) {
    if state.hdfs_scope.is_some() {
        state.mount_activation = false;
    }
    state.hdfs_prepared = None;
    state.hdfs_activation = None;
    state.hdfs_resume = None;
    state.hdfs_scope = None;
}
