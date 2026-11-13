//! Native file activation derives only from a live accepted Root activation.
use super::*;
use crate::workspace_browser::browser::EntryWitness;
use prisena_hdfs_contract::HdfsAbsolutePath;
use prisena_hdfs_nn::ScopeId;

pub(crate) struct HdfsFileOpenSeed {
    owner: HdfsActivationContinuation,
    path: HdfsAbsolutePath,
    expected_file_id: Option<u64>,
    scope: ScopeId,
    started_at: Instant,
    _payment: ledger::RootReservation,
}

impl HdfsFileOpenSeed {
    pub(in crate::workspace_browser::application) fn from_entry(
        state: &State,
        entry: &EntryWitness,
        selection: &BrowserOpenSelection,
        started_at: Instant,
    ) -> Result<Self, BrowserCommandRefusal> {
        if entry.native.kind != BrowserEntryKind::File {
            return Err(super::super::unavailable(BrowserErrorCode::UnsupportedPath));
        }
        let owner = state
            .hdfs_activation
            .as_ref()
            .filter(|owner| owner.identity.matches_state(state))
            .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
        if entry.binding.as_ref() != Some(&owner.identity.binding)
            || entry.directory.root != owner.identity.root
            || entry.directory.mount_epoch != owner.identity.mount
        {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        let Some(NativeObjectIdentity::Hdfs { file_id }) = entry.native.identity else {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        };
        let payment = owner
            .identity
            .account
            .reserve_owned(
                std::mem::size_of::<Self>()
                    .checked_add(entry.locator.bytes().len())
                    .ok_or_else(|| super::super::unavailable(BrowserErrorCode::Limit))?,
            )
            .map_err(|_| super::super::unavailable(BrowserErrorCode::Limit))?;
        // This is the Driver's opaque native locator, never a display path.
        let raw = std::str::from_utf8(entry.locator.bytes())
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?;
        let path =
            HdfsAbsolutePath::new(raw).map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?;
        if !owner.identity.scope.root().absolute_path().contains(&path) {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce)
            .map_err(|_| super::super::unavailable(BrowserErrorCode::UnknownCause))?;
        if nonce == [0; 16] {
            return Err(super::super::unavailable(BrowserErrorCode::UnknownCause));
        }
        Ok(Self {
            owner: owner.clone(),
            path,
            expected_file_id: matches!(selection, BrowserOpenSelection::SameObservedObject { .. })
                .then_some(file_id.get()),
            scope: ScopeId {
                root_generation: owner.identity.generation,
                authorization_nonce: nonce,
            },
            started_at,
            _payment: payment,
        })
    }
    pub(crate) fn mount_scope(&self) -> &HdfsMountScope {
        &self.owner.identity.scope
    }
    pub(crate) fn account(&self) -> &ledger::RootAccount {
        &self.owner.identity.account
    }
    pub(crate) fn binding(&self) -> &BindingRevision {
        &self.owner.identity.binding
    }
    pub(crate) fn path(&self) -> &HdfsAbsolutePath {
        &self.path
    }
    pub(crate) fn scope(&self) -> ScopeId {
        self.scope
    }
    pub(crate) fn started_at(&self) -> Instant {
        self.started_at
    }
    pub(in crate::workspace_browser::application) fn current(&self, state: &State) -> bool {
        self.owner.identity.matches_state(state)
    }
    pub(crate) fn matches_observation(
        &self,
        observed: &crate::connection_registry::hdfs_access::HdfsFileObservation,
    ) -> bool {
        let original = &self.owner.identity.binding;
        let identity = observed.identity();
        let full = observed.content().ok().flatten();
        self.mount_scope().is_current()
            && identity.connection_id == original.connection
            && identity.connection_revision == original.revision
            && identity.credential_binding_id == original.binding
            && observed.root() == self.mount_scope().root()
            && observed.path() == &self.path
            && observed.scope() == self.scope
            && full.is_some_and(|content| {
                self.expected_file_id
                    .is_none_or(|expected| expected == content.file_id())
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_registry::hdfs_access::file_activation::{
        edit_file_activation_mount, with_file_activation_fixture,
    };

    // Paid metadata only. This fixture issues no Source qualification or Job.
    fn seed(
        scope: HdfsMountScope,
        account: &ledger::RootAccount,
        observed: &crate::connection_registry::hdfs_access::HdfsFileObservation,
    ) -> HdfsFileOpenSeed {
        let id = observed.identity();
        let payment = account.reserve_owned(8192).unwrap();
        let identity = ActivationIdentity {
            window: OwnerId(1),
            root: BrowserRootId("root-1".into()),
            generation: 1,
            mount: MountAuthorityEpoch(1),
            binding: BindingRevision {
                connection: id.connection_id.clone(),
                revision: id.connection_revision.clone(),
                binding: id.credential_binding_id.clone(),
                endpoint: "hdfs://127.0.0.1:18020".into(),
                trust_epoch: 0,
            },
            scope,
            account: account.clone(),
            _payment: payment,
        };
        HdfsFileOpenSeed {
            owner: HdfsActivationContinuation {
                identity: ControlArc::new(identity),
            },
            path: observed.path().clone(),
            expected_file_id: None,
            scope: observed.scope(),
            started_at: Instant::now(),
            _payment: account.reserve_owned(8192).unwrap(),
        }
    }

    #[test]
    fn current_name_and_same_object_use_native_scope_and_file_identity() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        with_file_activation_fixture(|authority, mount, account, observed| {
            let scope = authority
                .capture_hdfs_mount_scope(mount, "revision.alice", account)
                .unwrap();
            let mut candidate = seed(scope, account, &observed);
            assert!(candidate.matches_observation(&observed));
            let file = observed.content().unwrap().unwrap().file_id();
            candidate.expected_file_id = Some(file + 1);
            assert!(!candidate.matches_observation(&observed));
            candidate.expected_file_id = Some(file);
            assert!(candidate.matches_observation(&observed));
            candidate.scope.authorization_nonce[0] ^= 1;
            assert!(!candidate.matches_observation(&observed));
            candidate.scope = observed.scope();
            candidate.path = HdfsAbsolutePath::new("/acceptance/other.parquet").unwrap();
            assert!(!candidate.matches_observation(&observed));
        });
    }

    #[test]
    fn original_file_intent_cannot_survive_mount_a_b_a() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        with_file_activation_fixture(|authority, mount, account, observed| {
            let scope = authority
                .capture_hdfs_mount_scope(mount, "revision.alice", account)
                .unwrap();
            let candidate = seed(scope, account, &observed);
            assert!(candidate.mount_scope().is_current());
            for path in ["/elsewhere", "/acceptance"] {
                edit_file_activation_mount(authority, mount, path);
            }
            assert!(!candidate.mount_scope().is_current());
            assert!(!candidate.matches_observation(&observed));
            let replacement = authority
                .capture_hdfs_mount_scope(mount, "revision.alice", account)
                .unwrap();
            assert!(replacement.is_current());
            assert!(!candidate.mount_scope().same(&replacement));
        });
    }
}
