use super::{ApplicationSettingsState, mutation_error, publish_registry_change, ready_settings};
use prisena_core::application_settings::{PORTABLE_SETTINGS_MAX_BYTES, PortableSettingsError};
use prisena_core::connection_registry::{
    PortableSettingsTransferResponse, import_portable_settings,
};
use rustix::fs::{FileType, Mode, OFlags};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};
use tauri::{Manager, Runtime, State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, FilePath};

#[tauri::command]
pub(crate) async fn export_connection_settings<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationSettingsState>,
) -> Result<PortableSettingsTransferResponse, String> {
    let startup = state.startup.clone();
    let (document_revision, bytes) = tauri::async_runtime::spawn_blocking(move || {
        let mut startup = startup.blocking_lock();
        let settings = ready_settings(&mut startup)?;
        let bytes = settings
            .export_portable_settings()
            .map_err(portable_error)?;
        Ok::<_, String>((settings.snapshot().document_revision(), bytes))
    })
    .await
    .map_err(|_| "portableSettingsWriteFailed".to_owned())??;
    let path = pick_path(move || {
        owner_window
            .app_handle()
            .dialog()
            .file()
            .set_parent(&owner_window)
            .set_file_name("prisena-settings.json")
            .add_filter("JSON", &["json"])
            .blocking_save_file()
    })
    .await?;
    let Some(path) = path else {
        return Ok(PortableSettingsTransferResponse::Canceled);
    };
    tauri::async_runtime::spawn_blocking(move || {
        crate::performance_capture::atomic_write(&path, &bytes)
    })
    .await
    .map_err(|_| "portableSettingsWriteFailed".to_owned())?
    .map_err(|_| "portableSettingsWriteFailed".to_owned())?;
    Ok(PortableSettingsTransferResponse::Exported { document_revision })
}

#[tauri::command]
pub(crate) async fn import_connection_settings<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationSettingsState>,
    host: State<'_, crate::SelectedHostState>,
    format_plugins: State<'_, crate::format_plugin_runtime::FormatPluginRuntime>,
    expected_document_revision: u64,
) -> Result<PortableSettingsTransferResponse, String> {
    let app = owner_window.app_handle().clone();
    let path = pick_path(move || {
        owner_window
            .app_handle()
            .dialog()
            .file()
            .set_parent(&owner_window)
            .add_filter("JSON", &["json"])
            .blocking_pick_file()
    })
    .await?;
    let Some(path) = path else {
        return Ok(PortableSettingsTransferResponse::Canceled);
    };
    let startup = state.startup.clone();
    let response = tauri::async_runtime::spawn_blocking(move || {
        let bytes = read_portable_settings_file(&path)?;
        let mut startup = startup.blocking_lock();
        let settings = ready_settings(&mut startup)?;
        import_portable_settings(settings, expected_document_revision, &bytes)
            .map_err(mutation_error)
    })
    .await
    .map_err(|_| "portableSettingsReadFailed".to_owned())??;
    if let PortableSettingsTransferResponse::Imported {
        document_revision, ..
    } = &response
    {
        publish_registry_change(&app, &state, &host, &format_plugins, *document_revision).await;
    }
    Ok(response)
}

async fn pick_path<F>(pick: F) -> Result<Option<PathBuf>, String>
where
    F: FnOnce() -> Option<FilePath> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(pick)
        .await
        .map_err(|_| "portableSettingsPickerFailed".to_owned())?
        .map(FilePath::into_path)
        .transpose()
        .map_err(|_| "portableSettingsPathInvalid".to_owned())
}

fn read_portable_settings_file(path: &Path) -> Result<Vec<u8>, String> {
    let descriptor = rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| "portableSettingsReadFailed".to_owned())?;
    let metadata =
        rustix::fs::fstat(&descriptor).map_err(|_| "portableSettingsReadFailed".to_owned())?;
    if !FileType::from_raw_mode(metadata.st_mode).is_file() {
        return Err("portableSettingsNotRegularFile".to_owned());
    }
    if u64::try_from(metadata.st_size).map_or(true, |bytes| bytes > PORTABLE_SETTINGS_MAX_BYTES) {
        return Err("portableSettingsTooLarge".to_owned());
    }
    let mut bytes = Vec::new();
    File::from(descriptor)
        .take(PORTABLE_SETTINGS_MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "portableSettingsReadFailed".to_owned())?;
    if bytes.len() as u64 > PORTABLE_SETTINGS_MAX_BYTES {
        return Err("portableSettingsTooLarge".to_owned());
    }
    Ok(bytes)
}

pub(super) fn portable_error(error: PortableSettingsError) -> String {
    match error {
        PortableSettingsError::TooLarge => "portableSettingsTooLarge",
        PortableSettingsError::UnsupportedHdfsV2 => "portableSettingsHdfsV2",
        _ => "portableSettingsInvalid",
    }
    .to_owned()
}
