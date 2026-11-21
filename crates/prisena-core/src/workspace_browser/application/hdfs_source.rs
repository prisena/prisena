//! Install the exact selected HDFS Mount in the existing observation engine.

use prisena_storage_access::StorageAccess;

use super::*;
use crate::{
    workspace_browser::driver::hdfs::{HdfsDriver, HdfsRootSpec},
    workspace_root::HdfsWorkspaceMount,
};

#[cfg(test)]
mod tests;

impl ApplicationBrowser {
    /// Retire the mounted HDFS Binding's authority and keep its observations.
    pub fn revoke_hdfs_settings_authority(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(binding) = state.binding.clone()
            && let Some(Engine::Hdfs(browser)) = &mut state.engine
        {
            browser.revoke(&binding);
            self.wake.notify_one();
        }
    }

    /// A final native owner check and its short publication must share a lock
    /// with document replacement and Window retirement.
    pub fn with_current_document<T>(
        &self,
        document: &BrowserDocument,
        publish: impl FnOnce() -> T,
    ) -> Option<T> {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        current(&state, document).ok().map(|()| publish())
    }

    pub async fn prepare_hdfs_source(
        self: &Arc<Self>,
        workbench: Arc<crate::Workbench>,
        document: BrowserDocument,
        root_id: String,
        permit: &BrowserPreparationPermit,
        storage: Arc<StorageAccess>,
    ) -> Result<(), BrowserCommandRefusal> {
        let _initializing = self.initializing.lock().await;
        permit.check()?;
        let source = workbench
            .workspace()
            .hdfs_source(&root_id)
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?
            .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
        self.select_root(&document, &root_id)?;
        if !self.needs_source(&document, &root_id, true) {
            return Ok(());
        }
        let version = self.preparation_version();
        self.install_hdfs(&document, &root_id, &source, storage, version)?;
        if workbench
            .workspace()
            .hdfs_source(&root_id)
            .ok()
            .flatten()
            .is_some_and(|current| current.same_source(&source))
        {
            Ok(())
        } else {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if state.engine_version == Some(version)
                && state.root.as_ref().is_some_and(|root| root.0 == root_id)
            {
                Self::remove_inner(&mut state);
                self.wake.notify_one();
            }
            Err(BrowserCommandRefusal::StaleDirectoryBinding)
        }
    }

    fn install_hdfs(
        &self,
        document: &BrowserDocument,
        root: &str,
        source: &HdfsWorkspaceMount,
        storage: Arc<StorageAccess>,
        version: u64,
    ) -> Result<(), BrowserCommandRefusal> {
        self.source_current(document, root)?;
        let root_id = BrowserRootId(root.to_owned());
        let (spec, registered) = hdfs_registration(document, root_id.clone(), source)?;
        let mount = spec.mount_epoch;
        let binding = spec.binding.clone();
        let driver = Arc::new(HdfsDriver::new(
            storage,
            Arc::clone(&source.connection.configuration),
            spec,
            self.runtime.scheduler.clone(),
            self.runtime.clock.clone(),
        ));
        let mut browser = StorageBrowser::with_scheduler(
            Arc::new(WakeDriver {
                driver,
                wake: self.wake.clone(),
            }),
            self.runtime.clock.clone(),
            self.runtime.scheduler.clone(),
        )
        .map_err(refusal)?;
        browser.set_wake(self.wake.clone());
        browser
            .register_owner(document.0.clone())
            .map_err(refusal)?;
        browser.register_root(registered).map_err(refusal)?;
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        current(&state, document)?;
        if state.preparation_version != version || state.root.as_ref() != Some(&root_id) {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        state.mount = mount;
        state.local_handle = None;
        state.recognizer = None;
        state.engine = Some(Engine::Hdfs(browser));
        state.engine_version = Some(version);
        state.binding = Some(binding);
        state.inner_sequence = 0;
        Ok(())
    }

    /// An access edit preserves the Root's display and fences its old leases.
    /// Only an explicit gesture can start work under the new Binding.
    pub fn rebind_hdfs_root(&self, root: &str, source: &HdfsWorkspaceMount) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !state.live
            || state
                .root
                .as_ref()
                .is_none_or(|selected| selected.0 != root)
        {
            return;
        }
        let document = BrowserDocument(state.owner.clone());
        let root = BrowserRootId(root.to_owned());
        if let Ok((spec, registered)) = hdfs_registration(&document, root.clone(), source)
            && let Some(Engine::Hdfs(browser)) = &mut state.engine
            && browser.rebind_root(registered).is_ok()
        {
            let mount = spec.mount_epoch;
            let binding = spec.binding.clone();
            browser
                .driver()
                .driver
                .rebind(Arc::clone(&source.connection.configuration), spec);
            state.mount = mount;
            state.binding = Some(binding);
            state.preparation_version = state.preparation_version.saturating_add(1);
            state.engine_version = Some(state.preparation_version);
        } else {
            Self::remove_inner(&mut state);
            state.root = Some(root);
        }
        drop(state);
        self.wake.notify_one();
    }
}

fn hdfs_registration(
    document: &BrowserDocument,
    root: BrowserRootId,
    source: &HdfsWorkspaceMount,
) -> Result<(HdfsRootSpec, RootRegistration), BrowserCommandRefusal> {
    let mount_epoch = MountAuthorityEpoch(next_id().map_err(refusal)?);
    let key = &source.connection.key;
    let binding = BindingRevision {
        connection: key.connection_id.clone(),
        revision: key.connection_revision.clone(),
        binding: key.credential_binding.clone(),
        endpoint: source.connection.endpoint(),
        trust_epoch: key.trust_epoch,
    };
    let mut registration = registration(document, root.clone(), mount_epoch, Some(binding.clone()));
    registration.locator = source.path.as_str().as_bytes().to_vec();
    registration.acquisition = BrowserLeaseAcquisition::NoCredential;
    registration.activated = false;
    let spec = HdfsRootSpec {
        owner: document.0.clone(),
        root,
        mount_epoch,
        binding,
        path: source.path.clone(),
    };
    Ok((spec, registration))
}
