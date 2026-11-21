use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use prisena_core::connection_registry::{
    ConnectionMutationRequest, HdfsKeytabSaveResponse, prepare_hdfs_keytab_mutation,
};
use tauri::{EventId, Listener, Manager, Runtime, State, WebviewWindow};

use super::{ApplicationSettingsState, mutation_error, publish_registry_change, ready_settings};
use crate::credential_vault::CredentialVaultState;

struct OriginalWindow<R: Runtime> {
    window: WebviewWindow<R>,
    destroyed: Arc<AtomicBool>,
    listener: EventId,
}

impl<R: Runtime> OriginalWindow<R> {
    fn new(window: WebviewWindow<R>) -> Self {
        let destroyed = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&destroyed);
        let listener = window.listen("tauri://destroyed", move |_| {
            flag.store(true, Ordering::Release)
        });
        Self {
            window,
            destroyed,
            listener,
        }
    }

    fn is_live(&self) -> bool {
        !self.destroyed.load(Ordering::Acquire)
            && self
                .window
                .app_handle()
                .get_webview_window(self.window.label())
                .is_some()
    }
}

impl<R: Runtime> Drop for OriginalWindow<R> {
    fn drop(&mut self) {
        self.window.unlisten(self.listener);
    }
}

/// Save a Kerberos Connection using the invoking Window's native keytab selection.
#[tauri::command]
pub(crate) async fn save_hdfs_keytab<R: Runtime>(
    window: WebviewWindow<R>,
    host: State<'_, crate::SelectedHostState>,
    state: State<'_, ApplicationSettingsState>,
    vault: State<'_, CredentialVaultState>,
    request: ConnectionMutationRequest,
) -> Result<HdfsKeytabSaveResponse, String> {
    let workbench = host.source_workbench(&window)?;
    let app = window.app_handle().clone();
    let owner = OriginalWindow::new(window);
    let picker_window = owner.window.clone();
    let owner_host = host.inner().clone();
    let owner_is_live = move || {
        owner.is_live()
            && owner_host
                .source_workbench(&owner.window)
                .is_ok_and(|current| Arc::ptr_eq(&current, &workbench))
    };
    let vault = vault.inner().clone();
    let presentation = vault.reserve_keytab_presentation()?;
    let startup = state.startup.clone();
    let prepared = tauri::async_runtime::spawn_blocking(move || {
        let mut startup = startup.blocking_lock();
        prepare_hdfs_keytab_mutation(ready_settings(&mut startup)?, request).map_err(mutation_error)
    })
    .await
    .map_err(|_| "connectionMutationFailed".to_owned())??;
    vault.require_unlocked_for_keytab().await?;
    if !owner_is_live() {
        return Err("connectionOwnerUnavailable".to_owned());
    }
    let Some(credential) =
        crate::macos_hdfs_keytab_picker::pick_hdfs_keytab(&picker_window, &prepared).await?
    else {
        return Ok(HdfsKeytabSaveResponse::Canceled);
    };

    // The committed owner's publication survives a canceled WebView waiter.
    tauri::async_runtime::spawn(async move {
        let _presentation = presentation;
        let response = vault
            .commit_hdfs_keytab(prepared, credential, owner_is_live)
            .await?;
        let state = app.state::<ApplicationSettingsState>();
        let host = app.state::<crate::SelectedHostState>();
        let formats = app.state::<crate::format_plugin_runtime::FormatPluginRuntime>();
        publish_registry_change(
            &app,
            &state,
            &host,
            &formats,
            response.registry.document_revision,
        )
        .await;
        Ok(HdfsKeytabSaveResponse::Saved { response })
    })
    .await
    .map_err(|_| "connectionMutationFailed".to_owned())?
}
