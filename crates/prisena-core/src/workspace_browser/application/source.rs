use super::*;

impl ApplicationBrowser {
    pub async fn prepare_local_source(
        self: &Arc<Self>,
        workbench: Arc<crate::Workbench>,
        document: BrowserDocument,
        root_id: String,
        gesture: bool,
        permit: &BrowserPreparationPermit,
    ) -> Result<(), BrowserCommandRefusal> {
        let _initializing = self.initializing.lock().await;
        permit.check()?;
        let crate::workspace_root::BrowserRootSource {
            handle,
            volume,
            recognizer,
        } = workbench
            .workspace()
            .browser_source(&root_id)
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?;
        self.select_root(&document, &root_id)?;
        if !self.needs_source(&document, &root_id, gesture) {
            return Ok(());
        }
        let version = self.preparation_version();
        self.install_local_handle(&document, &root_id, handle, volume, version)?;
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .recognizer = Some(super::recognition::Recognizer::Local(recognizer));
        if workbench
            .workspace()
            .current()
            .ok()
            .flatten()
            .is_some_and(|root| root.root_id == root_id)
        {
            Ok(())
        } else {
            self.remove_root(&root_id);
            Err(BrowserCommandRefusal::StaleDirectoryBinding)
        }
    }
}
