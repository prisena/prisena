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
            self.invalidate_hdfs_root(&root_id);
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
        let mount = MountAuthorityEpoch(next_id().map_err(refusal)?);
        let root_id = BrowserRootId(root.to_owned());
        let key = &source.connection.key;
        let binding = BindingRevision {
            connection: key.connection_id.clone(),
            revision: key.connection_revision.clone(),
            binding: key.credential_binding.clone(),
            endpoint: source.connection.endpoint(),
            trust_epoch: key.trust_epoch,
        };
        let driver = Arc::new(HdfsDriver::new(
            storage,
            Arc::clone(&source.connection.configuration),
            HdfsRootSpec {
                owner: document.0.clone(),
                root: root_id.clone(),
                mount_epoch: mount,
                binding: binding.clone(),
                path: source.path.clone(),
            },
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
        let mut registered = registration(document, root_id.clone(), mount, Some(binding.clone()));
        registered.locator = source.path.as_str().as_bytes().to_vec();
        registered.acquisition = BrowserLeaseAcquisition::NoCredential;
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

    /// Durable rebind invalidates the old observation engine. The Mount keeps
    /// its Window Root identity for the next explicit gesture.
    pub fn invalidate_hdfs_root(&self, root: &str) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state
            .root
            .as_ref()
            .is_some_and(|selected| selected.0 == root)
        {
            let window = state.owner.window;
            let root = BrowserRootId(root.to_owned());
            if let Some(Engine::Hdfs(browser)) = &mut state.engine {
                browser.remove_root_for(window, &root, StopReason::Rebinding);
            }
            Self::clear_inner(&mut state);
            state.root = Some(root);
            drop(state);
            self.wake.notify_one();
        }
    }
}
