//! Owner-Window native HDFS keytab confirmation and file selection.
//!
//! The explicit client is non-secret. Only native code receives the selected
//! path or bytes; the core constructor owns complete keytab/identity admission.

use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAutoresizingMaskOptions, NSModalResponse, NSScrollView,
    NSTextView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use prisena_core::connection_registry::{
    NativeCredentialPresentationError, NativeHdfsCredential, NativeStaticCredentialPresenter,
    NativeStaticCredentialPromptOutcome,
};
use std::cell::RefCell;
use std::fs::Metadata;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use tauri::{Manager, Runtime, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use zeroize::Zeroizing;

const MAX_CLIENT_PRINCIPAL_BYTES: usize = 1024;
const MIN_RAW_KEYTAB_BYTES: u64 = 2;
const MAX_RAW_KEYTAB_BYTES: u64 = 45 * 1024;
const PRINCIPAL_WIDTH: f64 = 520.0;
const PRINCIPAL_HEIGHT: f64 = 144.0;

/// The caller supplies the exact immutable configuration client, never a
/// WebView credential field. This presenter neither opens nor unlocks a vault.
pub(crate) fn native_hdfs_keytab_presenter<R: Runtime>(
    owner_window: WebviewWindow<R>,
    client_principal: String,
) -> NativeStaticCredentialPresenter {
    NativeStaticCredentialPresenter::new(move || async move {
        // Bound the confirmation surface without altering the explicit identity.
        // Complete principal and keytab validation remains in the core owner.
        if client_principal.is_empty()
            || client_principal.len() > MAX_CLIENT_PRINCIPAL_BYTES
            || client_principal.chars().any(char::is_control)
        {
            return Err(NativeCredentialPresentationError::InvalidInput);
        }
        if !confirm_client(&owner_window, client_principal.clone()).await? {
            return Ok(NativeStaticCredentialPromptOutcome::Canceled);
        }
        let Some(path) = pick_keytab_path(&owner_window).await? else {
            return Ok(NativeStaticCredentialPromptOutcome::Canceled);
        };
        // No file read takes place in the callback or on AppKit's main thread.
        tauri::async_runtime::spawn_blocking(move || {
            let raw = read_selected_keytab(&path)?;
            NativeHdfsCredential::new(&client_principal, raw)
                .map(NativeStaticCredentialPromptOutcome::SubmittedHdfs)
                .map_err(|_| NativeCredentialPresentationError::HdfsKeytabInvalid)
        })
        .await
        .map_err(|_| NativeCredentialPresentationError::PlatformUnavailable)?
    })
}

async fn confirm_client<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    client_principal: String,
) -> Result<bool, NativeCredentialPresentationError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let main_thread_window = owner_window.clone();
    owner_window
        .run_on_main_thread(move || {
            let Some(main_thread) = MainThreadMarker::new() else {
                let _ = sender.send(Err(NativeCredentialPresentationError::PlatformUnavailable));
                return;
            };
            let Ok(pointer) = main_thread_window.ns_window() else {
                let _ = sender.send(Err(
                    NativeCredentialPresentationError::OwnerWindowUnavailable,
                ));
                return;
            };
            if pointer.is_null() {
                let _ = sender.send(Err(
                    NativeCredentialPresentationError::OwnerWindowUnavailable,
                ));
                return;
            }
            // SAFETY: this live owner WebviewWindow supplied the native window
            // pointer, and all AppKit access stays inside the main-thread call.
            let owner = unsafe { &*pointer.cast::<NSWindow>() };
            present_confirmation(owner, main_thread, &client_principal, sender);
        })
        .map_err(|_| NativeCredentialPresentationError::PlatformUnavailable)?;
    receiver
        .await
        .map_err(|_| NativeCredentialPresentationError::PlatformUnavailable)?
}

fn present_confirmation(
    owner: &NSWindow,
    main_thread: MainThreadMarker,
    client_principal: &str,
    sender: tokio::sync::oneshot::Sender<Result<bool, NativeCredentialPresentationError>>,
) {
    let alert = NSAlert::new(main_thread);
    alert.setMessageText(&NSString::from_str("Store HDFS keytab"));
    alert.setInformativeText(&NSString::from_str(
        "Choose a keytab for the exact client principal below. The selected keytab is stored in Prisena's credential vault using its selected protection mode. Its path and contents never enter the Prisena web view.",
    ));
    alert.addButtonWithTitle(&NSString::from_str("Choose keytab…"));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));

    // A selectable, wrapping document preserves the complete explicit spelling.
    // Its bounded scroll view keeps long principals accessible on small screens.
    let scroll = NSScrollView::initWithFrame(
        NSScrollView::alloc(main_thread),
        rect(PRINCIPAL_WIDTH, PRINCIPAL_HEIGHT),
    );
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    let content_width = scroll.contentSize().width;
    let text = NSTextView::initWithFrame(
        NSTextView::alloc(main_thread),
        rect(content_width, PRINCIPAL_HEIGHT),
    );
    text.setEditable(false);
    text.setSelectable(true);
    text.setRichText(false);
    text.setImportsGraphics(false);
    text.setAutomaticLinkDetectionEnabled(false);
    text.setDrawsBackground(false);
    text.setHorizontallyResizable(false);
    text.setVerticallyResizable(true);
    text.setMinSize(NSSize::new(0.0, PRINCIPAL_HEIGHT));
    text.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
    text.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    // SAFETY: the freshly initialized retained text view remains alive here;
    // its default container is retained locally throughout this configuration.
    let Some(container) = (unsafe { text.textContainer() }) else {
        let _ = sender.send(Err(NativeCredentialPresentationError::PlatformUnavailable));
        return;
    };
    container.setContainerSize(NSSize::new(content_width, f64::MAX));
    container.setWidthTracksTextView(true);
    text.setString(&NSString::from_str(client_principal));
    scroll.setDocumentView(Some(&text));
    alert.setAccessoryView(Some(&scroll));
    alert.layout();

    let sender = RefCell::new(Some(sender));
    let completion = RcBlock::new(move |response: NSModalResponse| {
        if let Some(sender) = sender.borrow_mut().take() {
            let _ = sender.send(Ok(response == NSAlertFirstButtonReturn));
        }
    });
    alert.beginSheetModalForWindow_completionHandler(owner, Some(&completion));
}

async fn pick_keytab_path<R: Runtime>(
    owner_window: &WebviewWindow<R>,
) -> Result<Option<PathBuf>, NativeCredentialPresentationError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let main_thread_window = owner_window.clone();
    owner_window
        .run_on_main_thread(move || {
            // Obtain and bind the parent only on AppKit's main thread. The
            // existing dialog plugin performs its own native picker scheduling.
            if MainThreadMarker::new().is_none() {
                let _ = sender.send(Err(NativeCredentialPresentationError::PlatformUnavailable));
                return;
            }
            if !main_thread_window
                .ns_window()
                .is_ok_and(|pointer| !pointer.is_null())
            {
                let _ = sender.send(Err(
                    NativeCredentialPresentationError::OwnerWindowUnavailable,
                ));
                return;
            }
            main_thread_window
                .app_handle()
                .dialog()
                .file()
                .set_parent(&main_thread_window)
                .set_title("Choose HDFS keytab")
                .set_can_create_directories(false)
                .pick_file(move |selection| {
                    let result = selection
                        .map(|selection| {
                            selection.into_path().map_err(|_| {
                                NativeCredentialPresentationError::HdfsKeytabUnsupportedFile
                            })
                        })
                        .transpose();
                    let _ = sender.send(result);
                });
        })
        .map_err(|_| NativeCredentialPresentationError::PlatformUnavailable)?;
    receiver
        .await
        .map_err(|_| NativeCredentialPresentationError::PlatformUnavailable)?
}

fn read_selected_keytab(
    selected_path: &Path,
) -> Result<Zeroizing<Vec<u8>>, NativeCredentialPresentationError> {
    let unreadable = || NativeCredentialPresentationError::HdfsKeytabUnreadable;
    let observed = std::fs::symlink_metadata(selected_path).map_err(|_| unreadable())?;
    if !valid_keytab_file(&observed) {
        return Err(NativeCredentialPresentationError::HdfsKeytabUnsupportedFile);
    }
    // Existing Host policy canonicalizes only the parent and then opens every
    // component with NOFOLLOW; the final regular FD also has NONBLOCK/CLOEXEC.
    let (canonical_path, mut file) =
        prisena_format_plugin_host::open_selected_standalone_file(selected_path)
            .map_err(|_| unreadable())?;
    let before = file.metadata().map_err(|_| unreadable())?;
    let opened_path = std::fs::symlink_metadata(&canonical_path).map_err(|_| unreadable())?;
    verify_keytab_state(&observed, &before)?;
    verify_keytab_state(&before, &opened_path)?;
    let length = usize::try_from(before.len())
        .map_err(|_| NativeCredentialPresentationError::HdfsKeytabUnsupportedFile)?;
    let mut raw = Zeroizing::new(Vec::new());
    raw.try_reserve_exact(length).map_err(|_| unreadable())?;
    raw.resize(length, 0);
    file.read_exact(raw.as_mut_slice()).map_err(|error| {
        if error.kind() == ErrorKind::UnexpectedEof {
            NativeCredentialPresentationError::HdfsKeytabChanged
        } else {
            unreadable()
        }
    })?;
    // Growth is refused without ever placing an extra secret byte in an
    // ordinary scratch buffer. Partial-read errors also drop zeroizing storage.
    let mut extra = Zeroizing::new([0_u8; 1]);
    loop {
        match file.read(extra.as_mut_slice()) {
            Ok(0) => break,
            Ok(_) => return Err(NativeCredentialPresentationError::HdfsKeytabChanged),
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return Err(unreadable()),
        }
    }
    let after = file.metadata().map_err(|_| unreadable())?;
    let current_selected = std::fs::symlink_metadata(selected_path).map_err(|_| unreadable())?;
    let current_canonical = std::fs::symlink_metadata(canonical_path).map_err(|_| unreadable())?;
    verify_keytab_state(&before, &after)?;
    verify_keytab_state(&before, &current_selected)?;
    verify_keytab_state(&before, &current_canonical)?;
    Ok(raw)
}

fn valid_keytab_file(metadata: &Metadata) -> bool {
    metadata.is_file()
        && !metadata.file_type().is_symlink()
        && (MIN_RAW_KEYTAB_BYTES..=MAX_RAW_KEYTAB_BYTES).contains(&metadata.len())
}

fn verify_keytab_state(
    expected: &Metadata,
    actual: &Metadata,
) -> Result<(), NativeCredentialPresentationError> {
    let unchanged = valid_keytab_file(actual)
        && expected.dev() == actual.dev()
        && expected.ino() == actual.ino()
        && expected.mode() == actual.mode()
        && expected.uid() == actual.uid()
        && expected.gid() == actual.gid()
        && expected.nlink() == actual.nlink()
        && expected.len() == actual.len()
        && expected.mtime() == actual.mtime()
        && expected.mtime_nsec() == actual.mtime_nsec()
        && expected.ctime() == actual.ctime()
        && expected.ctime_nsec() == actual.ctime_nsec();
    if unchanged {
        Ok(())
    } else {
        Err(NativeCredentialPresentationError::HdfsKeytabChanged)
    }
}

fn rect(width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keytab_file_read_reports_unreadable_without_path_details() {
        let directory = tempfile::tempdir().unwrap();
        let result = read_selected_keytab(&directory.path().join("missing"));
        assert_eq!(
            result.unwrap_err(),
            NativeCredentialPresentationError::HdfsKeytabUnreadable
        );
    }

    #[test]
    fn keytab_file_read_reports_unsupported_kind_and_size() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("nonsecret-bytes");
        std::fs::write(&file, [0_u8; 2]).unwrap();
        let link = directory.path().join("link");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        for path in [directory.path(), link.as_path()] {
            assert_eq!(
                read_selected_keytab(path).unwrap_err(),
                NativeCredentialPresentationError::HdfsKeytabUnsupportedFile
            );
        }
        for length in [MIN_RAW_KEYTAB_BYTES - 1, MAX_RAW_KEYTAB_BYTES + 1] {
            std::fs::OpenOptions::new()
                .write(true)
                .open(&file)
                .unwrap()
                .set_len(length)
                .unwrap();
            assert_eq!(
                read_selected_keytab(&file).unwrap_err(),
                NativeCredentialPresentationError::HdfsKeytabUnsupportedFile
            );
        }
    }

    #[test]
    fn keytab_file_state_reports_changes_without_file_details() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("nonsecret-bytes");
        std::fs::write(&file, [0_u8; 2]).unwrap();
        let before = std::fs::metadata(&file).unwrap();
        assert_eq!(verify_keytab_state(&before, &before), Ok(()));
        std::fs::write(&file, [0_u8; 3]).unwrap();
        assert_eq!(
            verify_keytab_state(&before, &std::fs::metadata(file).unwrap()),
            Err(NativeCredentialPresentationError::HdfsKeytabChanged)
        );
    }
}
