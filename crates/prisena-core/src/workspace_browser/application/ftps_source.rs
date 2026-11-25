//! Bind native FTPS browsing to the exact saved Mount and Connection Revision.

use prisena_storage_access::StorageAccess;

use super::*;
use crate::{
    workspace_browser::driver::ftps::{FtpsDriver, FtpsRootSpec},
    workspace_root::{FtpsWorkspaceMount, RemoteRecognition},
};

impl ApplicationBrowser {
    pub fn revoke_ftps_settings_authority(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(binding) = state.binding.clone()
            && let Some(Engine::Ftps(browser)) = &mut state.engine
        {
            browser.revoke(&binding);
            self.wake.notify_one();
        }
    }

    pub async fn prepare_ftps_source(
        self: &Arc<Self>,
        workbench: Arc<crate::Workbench>,
        document: BrowserDocument,
        root_id: String,
        permit: &BrowserPreparationPermit,
        storage: Arc<StorageAccess>,
        recognition: Option<RemoteRecognition>,
    ) -> Result<(), BrowserCommandRefusal> {
        let _initializing = self.initializing.lock().await;
        permit.check()?;
        let source = workbench
            .workspace()
            .ftps_source(&root_id)
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?
            .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
        self.select_root(&document, &root_id)?;
        if !self.needs_source(&document, &root_id, true) {
            return Ok(());
        }
        let version = self.preparation_version();
        self.install_ftps(&document, &root_id, &source, storage, version, recognition)?;
        if workbench
            .workspace()
            .ftps_source(&root_id)
            .ok()
            .flatten()
            .is_some_and(|current| current.same_source(&source))
        {
            return Ok(());
        }
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.engine_version == Some(version)
            && state.root.as_ref().is_some_and(|root| root.0 == root_id)
        {
            Self::remove_inner(&mut state);
            self.wake.notify_one();
        }
        Err(BrowserCommandRefusal::StaleDirectoryBinding)
    }

    fn install_ftps(
        &self,
        document: &BrowserDocument,
        root: &str,
        source: &FtpsWorkspaceMount,
        storage: Arc<StorageAccess>,
        version: u64,
        recognition: Option<RemoteRecognition>,
    ) -> Result<(), BrowserCommandRefusal> {
        self.source_current(document, root)?;
        let root_id = BrowserRootId(root.to_owned());
        let (spec, registered) = ftps_registration(document, root_id.clone(), source)?;
        let mount = spec.mount_epoch;
        let binding = spec.binding.clone();
        let driver = Arc::new(FtpsDriver::new(
            storage,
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
        state.recognizer = recognition.map(super::recognition::Recognizer::CapturedCopy);
        state.engine = Some(Engine::Ftps(browser));
        state.engine_version = Some(version);
        state.binding = Some(binding);
        state.inner_sequence = 0;
        Ok(())
    }

    pub fn rebind_ftps_root(&self, root: &str, source: &FtpsWorkspaceMount) {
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
        if let Ok((spec, registered)) = ftps_registration(&document, root.clone(), source)
            && let Some(Engine::Ftps(browser)) = &mut state.engine
            && browser.rebind_root(registered).is_ok()
        {
            let mount = spec.mount_epoch;
            let binding = spec.binding.clone();
            browser.driver().driver.rebind(spec);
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

fn ftps_registration(
    document: &BrowserDocument,
    root: BrowserRootId,
    source: &FtpsWorkspaceMount,
) -> Result<(FtpsRootSpec, RootRegistration), BrowserCommandRefusal> {
    let mount_epoch = MountAuthorityEpoch(next_id().map_err(refusal)?);
    let key = &source.connection.key;
    let binding = BindingRevision {
        connection: key.connection_id.clone(),
        revision: key.connection_revision.clone(),
        binding: key.credential_binding.clone(),
        endpoint: source.connection.endpoint_name(),
        trust_epoch: key.trust_epoch,
    };
    let mut registered = registration(document, root.clone(), mount_epoch, Some(binding.clone()));
    registered.acquisition = crate::workspace_browser::driver::ftps::acquisition(source);
    registered.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
    registered.activated = false;
    Ok((
        FtpsRootSpec {
            owner: document.0.clone(),
            root,
            mount_epoch,
            binding,
            mount: source.clone(),
        },
        registered,
    ))
}
