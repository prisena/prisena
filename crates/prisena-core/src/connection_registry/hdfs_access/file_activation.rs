//! One fresh native file Activation, paid by its original Root/Host operation.
//! No source grant, Reader ticket, magic read or reading-budget reset exists.
use super::observation::{HdfsFileObservation, HdfsFileObservationOperation};
use super::supervisor::HdfsFileObservationCompletion;
use super::*;
use crate::Workbench;
use crate::workspace_browser::application::HdfsFileOpenSeed;
use prisena_hdfs_contract::HdfsAbsolutePath;
use std::{future::Future, pin::Pin};

pub struct HdfsFileActivationRequest {
    owner: Arc<Workbench>,
    mount: String,
    connection: String,
    revision: String,
    binding: String,
    scope: HdfsMountScope,
    locator: HdfsAbsolutePath,
    observation_scope: prisena_hdfs_nn::ScopeId,
    account: ledger::RootAccount,
    _payment: ledger::RootReservation,
}
pub struct HdfsFileActivationWork {
    owner: Arc<Workbench>,
    operation: HdfsFileObservationOperation,
}
pub struct HdfsFileActivationCompletion(HdfsFileObservationCompletion);
pub struct HdfsFileActivationObserved(HdfsFileObservation);
impl HdfsFileActivationObserved {
    pub(crate) fn into_observation(self) -> HdfsFileObservation {
        self.0
    }
}
impl HdfsFileActivationRequest {
    pub(crate) fn new(owner: Arc<Workbench>, mount: &str, seed: &HdfsFileOpenSeed) -> Result<Self> {
        let binding = seed.binding();
        let bytes = std::mem::size_of::<Self>()
            .checked_add(mount.len())
            .and_then(|n| n.checked_add(binding.connection.len()))
            .and_then(|n| n.checked_add(binding.revision.len()))
            .and_then(|n| n.checked_add(binding.binding.len()))
            .and_then(|n| n.checked_add(seed.path().as_str().len()))
            .ok_or(HdfsAccessFailure::Funding)?;
        let payment = seed
            .account()
            .reserve_owned(bytes)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        if !seed.mount_scope().matches(
            mount,
            &binding.connection,
            &binding.revision,
            &binding.binding,
        ) {
            return Err(HdfsAccessFailure::Authority);
        }
        Ok(Self {
            owner,
            mount: mount.into(),
            connection: binding.connection.clone(),
            revision: binding.revision.clone(),
            binding: binding.binding.clone(),
            scope: seed.mount_scope().clone(),
            locator: seed.path().clone(),
            observation_scope: seed.scope(),
            account: seed.account().clone(),
            _payment: payment,
        })
    }
    /// Native code holds its actual registry mutex only for this admission.
    pub fn begin_native(
        self,
        authority: &mut ConnectionAuthority,
    ) -> Result<HdfsFileActivationWork> {
        if !self.scope.is_current() {
            return Err(HdfsAccessFailure::Authority);
        }
        let mount = authority
            .require_mounted_root(&self.mount)
            .map_err(|_| HdfsAccessFailure::Authority)?;
        if mount.connection_id != self.connection
            || !matches!(&mount.root,crate::application_settings::MountedRootScopeV1::Hdfs(root) if root.root()==self.scope.root())
            || !self
                .scope
                .matches(&self.mount, &self.connection, &self.revision, &self.binding)
        {
            return Err(HdfsAccessFailure::Authority);
        }
        let operation = authority.begin_hdfs_file_observation(
            &self.connection,
            &self.revision,
            &self.binding,
            self.observation_scope,
            self.scope.root(),
            &self.locator,
        )?;
        let operation = operation.bind_mount_scope(self.scope)?;
        Ok(HdfsFileActivationWork {
            owner: self.owner,
            operation,
        })
    }
    pub fn prepare<F>(self, make: impl FnOnce(Self) -> F) -> Result<HdfsFileActivationWait>
    where
        F: Future<Output = Result<HdfsFileActivationObserved>> + Send + 'static,
    {
        let payment = self
            .account
            .reserve_owned(std::mem::size_of::<F>() + std::mem::size_of::<HdfsFileActivationWait>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(HdfsFileActivationWait {
            future: Box::pin(make(self)),
            _payment: payment,
        })
    }
}
impl HdfsFileActivationWork {
    pub async fn run(
        self,
        submitter: &crate::connection_registry::HdfsConnectionCheckSubmitter,
    ) -> Result<HdfsFileActivationCompletion> {
        submitter
            .observe(self.owner, self.operation)
            .await
            .map(HdfsFileActivationCompletion)
    }
}
impl HdfsFileActivationCompletion {
    pub fn publish(self, authority: &ConnectionAuthority) -> Result<HdfsFileActivationObserved> {
        self.0.publish(authority, |observation| {
            Ok(HdfsFileActivationObserved(observation))
        })
    }
}
pub struct HdfsFileActivationWait {
    future: Pin<Box<dyn Future<Output = Result<HdfsFileActivationObserved>> + Send>>,
    _payment: ledger::RootReservation,
}
impl Future for HdfsFileActivationWait {
    type Output = Result<HdfsFileActivationObserved>;
    fn poll(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        self.future.as_mut().poll(cx)
    }
}

#[cfg(test)]
pub(crate) fn edit_file_activation_mount(
    authority: &mut ConnectionAuthority,
    mount: &str,
    path: &str,
) {
    authority
        .apply(
            crate::connection_registry::ConnectionChangeIntent::UpdateHdfsMountedRoot {
                expected_document_revision: authority.settings.snapshot().document_revision(),
                mount_id: mount.into(),
                display_name: "Activation".into(),
                root: crate::hdfs_settings::HdfsMountedRootSettingsV1::from_root(
                    prisena_hdfs_contract::HdfsMountedRootV1::new(path).unwrap(),
                ),
            },
        )
        .unwrap();
}

#[cfg(test)]
pub(crate) fn with_file_activation_fixture<T>(
    test: impl FnOnce(&mut ConnectionAuthority, &str, &ledger::RootAccount, HdfsFileObservation) -> T,
) -> T {
    use crate::connection_registry::ConnectionChangeIntent;
    let mut fixture = super::tests::Fixture::new();
    let revision = fixture.authority.settings.snapshot().document_revision();
    fixture
        .authority
        .apply(ConnectionChangeIntent::CreateHdfsMountedRoot {
            expected_document_revision: revision,
            connection_id: "alice".into(),
            display_name: "Activation".into(),
            root: crate::hdfs_settings::HdfsMountedRootSettingsV1::from_root(
                prisena_hdfs_contract::HdfsMountedRootV1::new("/acceptance").unwrap(),
            ),
        })
        .unwrap();
    let mount = fixture.authority.settings.snapshot().mounted_roots()[0]
        .mount_id
        .clone();
    let account = ledger::HdfsAggregate::global().begin_root().unwrap();
    let (observation, _original) =
        super::observation::tests::retained_source_metadata_for(&mut fixture);
    test(&mut fixture.authority, &mount, &account, observation)
}

/// Same current Binding with equal and changed full-content vectors, plus an
/// independent Binding. Finite paid metadata only; no transport/Source proof.
#[cfg(test)]
pub(crate) fn with_file_activation_comparison_fixture<T>(
    test: impl FnOnce(
        HdfsFileObservation,
        HdfsFileObservation,
        HdfsFileObservation,
        HdfsFileObservation,
    ) -> T,
) -> T {
    let mut original = super::tests::Fixture::new();
    let (old, _old) = super::observation::tests::retained_source_metadata_blocks(&mut original, 2);
    let (fresh, _fresh) =
        super::observation::tests::retained_source_metadata_blocks(&mut original, 2);
    let (changed, _changed) =
        super::observation::tests::retained_source_metadata_blocks(&mut original, 3);
    let mut other = super::tests::Fixture::new();
    let (foreign, _foreign) =
        super::observation::tests::retained_source_metadata_blocks(&mut other, 2);
    test(old, fresh, changed, foreign)
}
