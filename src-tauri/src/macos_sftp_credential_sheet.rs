//! Owner-window prompts and descriptor-bounded SFTP private-key selection.

use std::cell::RefCell;
use std::fs::Metadata;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSModalResponse, NSSecureTextField, NSTextField, NSView,
    NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use prisena_core::workspace_root::{
    MAX_SECRET_TEXT as MAX_SFTP_SECRET_BYTES, SftpAuthenticationMethodV1, SftpConnectionSettingsV1,
    escape_for_native_display,
};
use tauri::{Manager, Runtime, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use zeroize::Zeroizing;

use crate::credential_vault::sftp_credential::{
    MAX_SFTP_PRIVATE_KEY_FILE_BYTES, NativeSftpCredential, NativeSftpCredentialError,
};

const MIN_KEY_FILE_BYTES: u64 = 64;
const FORM_WIDTH: f64 = 420.0;
const FORM_HEIGHT: f64 = 32.0;
const LABEL_WIDTH: f64 = 112.0;
const FIELD_X: f64 = 120.0;
const FIELD_WIDTH: f64 = 300.0;
const ROW_HEIGHT: f64 = 24.0;

type OwnerCheck = Arc<dyn Fn() -> bool + Send + Sync>;

#[derive(Debug)]
enum SheetError {
    PlatformUnavailable,
    OwnerWindowUnavailable,
    SftpKeyUnreadable,
    SftpKeyUnsupportedFile,
    SftpKeyChanged,
    SftpKeyUnsupported,
    SftpPassphraseRequired,
    SftpPassphraseIncorrect,
    InvalidInput,
}

impl SheetError {
    fn code(self) -> &'static str {
        match self {
            Self::PlatformUnavailable => "sftpCredentialSheetUnavailable",
            Self::OwnerWindowUnavailable => "connectionOwnerUnavailable",
            Self::SftpKeyUnreadable => "sftpKeyUnreadable",
            Self::SftpKeyUnsupportedFile => "sftpKeyUnsupported",
            Self::SftpKeyChanged => "sftpKeyChanged",
            Self::SftpKeyUnsupported => "sftpKeyUnsupported",
            Self::SftpPassphraseRequired => "sftpPassphraseRequired",
            Self::SftpPassphraseIncorrect => "sftpPassphraseIncorrect",
            Self::InvalidInput => "sftpCredentialInvalid",
        }
    }
}

impl From<NativeSftpCredentialError> for SheetError {
    fn from(value: NativeSftpCredentialError) -> Self {
        match value {
            NativeSftpCredentialError::Invalid => Self::InvalidInput,
            NativeSftpCredentialError::UnsupportedKey => Self::SftpKeyUnsupported,
            NativeSftpCredentialError::PassphraseRequired => Self::SftpPassphraseRequired,
            NativeSftpCredentialError::PassphraseIncorrect => Self::SftpPassphraseIncorrect,
        }
    }
}

pub(crate) async fn present_for_connection<R: Runtime>(
    window: &WebviewWindow<R>,
    configuration: &SftpConnectionSettingsV1,
    owner_is_live: OwnerCheck,
) -> Result<Option<NativeSftpCredential>, &'static str> {
    present(window, configuration, owner_is_live)
        .await
        .map_err(SheetError::code)
}

async fn present<R: Runtime>(
    window: &WebviewWindow<R>,
    configuration: &SftpConnectionSettingsV1,
    owner_is_live: OwnerCheck,
) -> Result<Option<NativeSftpCredential>, SheetError> {
    let host = configuration.host();
    let port = configuration.port();
    let endpoint = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let subject = format!(
        "Server: {endpoint}\nUser (from this Connection's settings): {}",
        escape_for_native_display(configuration.username())
    );
    if configuration.authentication() == SftpAuthenticationMethodV1::Password {
        let Some(password) = secret_sheet(
            window,
            SecretSheet {
                title: "Store SFTP password",
                message: format!(
                    "{subject}\n\nEnter the password to save in Prisena’s credential vault."
                ),
                label: "Password",
            },
            owner_is_live,
        )
        .await?
        else {
            return Ok(None);
        };
        return NativeSftpCredential::password(password)
            .map(Some)
            .map_err(Into::into);
    }
    if !confirm_key_choice(window, &subject, Arc::clone(&owner_is_live)).await? {
        return Ok(None);
    }
    let Some(path) = pick_key_path(window, Arc::clone(&owner_is_live)).await? else {
        return Ok(None);
    };
    let file_owner = Arc::clone(&owner_is_live);
    let (key, header) = tauri::async_runtime::spawn_blocking(move || {
        let key = read_selected_key(&path, &file_owner)?;
        let header = NativeSftpCredential::inspect_private_key(&key)?;
        Ok::<_, SheetError>((key, header))
    })
    .await
    .map_err(|_| SheetError::PlatformUnavailable)??;
    let passphrase = if header.encrypted {
        let Some(passphrase) = secret_sheet(
            window,
            SecretSheet {
                title: "Unlock SFTP private key",
                message: format!(
                    "{subject}\n\nEnter the passphrase for the selected {} key.",
                    header.algorithm
                ),
                label: "Passphrase",
            },
            Arc::clone(&owner_is_live),
        )
        .await?
        else {
            return Ok(None);
        };
        Some(passphrase)
    } else {
        None
    };
    tauri::async_runtime::spawn_blocking(move || {
        check_owner(&owner_is_live)?;
        NativeSftpCredential::private_key(key, passphrase)
            .map(Some)
            .map_err(Into::into)
    })
    .await
    .map_err(|_| SheetError::PlatformUnavailable)?
}

struct SecretSheet {
    title: &'static str,
    message: String,
    label: &'static str,
}

/// One secure field; its value is read and cleared inside the completion.
async fn secret_sheet<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    sheet: SecretSheet,
    owner_is_live: OwnerCheck,
) -> Result<Option<Zeroizing<String>>, SheetError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let main_thread_window = owner_window.clone();
    owner_window
        .run_on_main_thread(move || {
            let (owner, main_thread) = match main_thread_owner(&main_thread_window, &owner_is_live)
            {
                Ok(owner) => owner,
                Err(error) => {
                    let _ = sender.send(Err(error));
                    return;
                }
            };
            let alert = NSAlert::new(main_thread);
            alert.setMessageText(&NSString::from_str(sheet.title));
            alert.setInformativeText(&NSString::from_str(&sheet.message));
            alert.addButtonWithTitle(&NSString::from_str("Save"));
            alert.addButtonWithTitle(&NSString::from_str("Cancel"));
            let accessory = NSView::initWithFrame(
                NSView::alloc(main_thread),
                rectangle(0.0, 0.0, FORM_WIDTH, FORM_HEIGHT),
            );
            let label = NSTextField::labelWithString(&NSString::from_str(sheet.label), main_thread);
            label.setFrame(rectangle(0.0, 6.0, LABEL_WIDTH, ROW_HEIGHT));
            let field = NSSecureTextField::initWithFrame(
                NSSecureTextField::alloc(main_thread),
                rectangle(FIELD_X, 4.0, FIELD_WIDTH, ROW_HEIGHT),
            );
            field.setPlaceholderString(Some(&NSString::from_str("Required")));
            accessory.addSubview(&label);
            accessory.addSubview(&field);
            alert.setAccessoryView(Some(&accessory));
            alert.layout();
            let _ = alert.window().makeFirstResponder(Some(&field));
            let sender = RefCell::new(Some(sender));
            let completion = RcBlock::new(move |response: NSModalResponse| {
                let value = if let Err(error) = check_owner(&owner_is_live) {
                    Err(error)
                } else if response == NSAlertFirstButtonReturn {
                    crate::macos_vault_sheet::read_field(
                        &field.stringValue(),
                        MAX_SFTP_SECRET_BYTES,
                    )
                    .map(Some)
                    .map_err(|_| SheetError::InvalidInput)
                } else {
                    Ok(None)
                };
                field.setStringValue(&NSString::from_str(""));
                if let Some(sender) = sender.borrow_mut().take() {
                    let _ = sender.send(value);
                }
            });
            // SAFETY: the owner pointer came from this live WebviewWindow on
            // the main thread and outlives the sheet it presents.
            alert.beginSheetModalForWindow_completionHandler(unsafe { &*owner }, Some(&completion));
        })
        .map_err(|_| SheetError::PlatformUnavailable)?;
    receiver
        .await
        .map_err(|_| SheetError::PlatformUnavailable)?
}

/// The live owner NSWindow on AppKit's main thread.
fn main_thread_owner<R: Runtime>(
    window: &WebviewWindow<R>,
    owner_is_live: &OwnerCheck,
) -> Result<(*const NSWindow, MainThreadMarker), SheetError> {
    check_owner(owner_is_live)?;
    let main_thread = MainThreadMarker::new().ok_or(SheetError::PlatformUnavailable)?;
    let pointer = window
        .ns_window()
        .ok()
        .filter(|pointer| !pointer.is_null())
        .ok_or(SheetError::OwnerWindowUnavailable)?;
    Ok((pointer.cast::<NSWindow>().cast_const(), main_thread))
}

fn check_owner(owner_is_live: &OwnerCheck) -> Result<(), SheetError> {
    if owner_is_live() {
        Ok(())
    } else {
        Err(SheetError::OwnerWindowUnavailable)
    }
}

async fn confirm_key_choice<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    endpoint: &str,
    owner_is_live: OwnerCheck,
) -> Result<bool, SheetError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let main_thread_window = owner_window.clone();
    let message = format!(
        "{endpoint}\n\nChoose this account's OpenSSH private key. Ed25519 and ECDSA keys are accepted; RSA, DSA, security-key and certificate keys are not. The key is checked on this Mac and saved in Prisena's credential vault using its selected protection mode. Its path and contents never enter the Prisena web view, and no SSH agent or default key is used."
    );
    owner_window
        .run_on_main_thread(move || {
            let (owner, main_thread) = match main_thread_owner(&main_thread_window, &owner_is_live)
            {
                Ok(owner) => owner,
                Err(error) => {
                    let _ = sender.send(Err(error));
                    return;
                }
            };
            let alert = NSAlert::new(main_thread);
            alert.setMessageText(&NSString::from_str("Store SFTP private key"));
            alert.setInformativeText(&NSString::from_str(&message));
            alert.addButtonWithTitle(&NSString::from_str("Choose key…"));
            alert.addButtonWithTitle(&NSString::from_str("Cancel"));
            alert.layout();
            let sender = RefCell::new(Some(sender));
            let completion = RcBlock::new(move |response: NSModalResponse| {
                if let Some(sender) = sender.borrow_mut().take() {
                    let _ = sender.send(
                        check_owner(&owner_is_live).map(|()| response == NSAlertFirstButtonReturn),
                    );
                }
            });
            // SAFETY: as in `secret_sheet`.
            alert.beginSheetModalForWindow_completionHandler(unsafe { &*owner }, Some(&completion));
        })
        .map_err(|_| SheetError::PlatformUnavailable)?;
    receiver
        .await
        .map_err(|_| SheetError::PlatformUnavailable)?
}

async fn pick_key_path<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    owner_is_live: OwnerCheck,
) -> Result<Option<PathBuf>, SheetError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let main_thread_window = owner_window.clone();
    owner_window
        .run_on_main_thread(move || {
            if let Err(error) = main_thread_owner(&main_thread_window, &owner_is_live) {
                let _ = sender.send(Err(error));
                return;
            }
            main_thread_window
                .app_handle()
                .dialog()
                .file()
                .set_parent(&main_thread_window)
                .set_title("Choose SFTP private key")
                .set_can_create_directories(false)
                .pick_file(move |selection| {
                    let result = check_owner(&owner_is_live).and_then(|()| {
                        selection
                            .map(|selection| {
                                selection
                                    .into_path()
                                    .map_err(|_| SheetError::SftpKeyUnsupportedFile)
                            })
                            .transpose()
                    });
                    let _ = sender.send(result);
                });
        })
        .map_err(|_| SheetError::PlatformUnavailable)?;
    receiver
        .await
        .map_err(|_| SheetError::PlatformUnavailable)?
}

/// One bounded read of a regular, non-symlink file whose state is unchanged
/// before, during and after the read; the text must be UTF-8 (OpenSSH armour).
fn read_selected_key(
    selected_path: &Path,
    owner_is_live: &OwnerCheck,
) -> Result<Zeroizing<String>, SheetError> {
    check_owner(owner_is_live)?;
    let unreadable = || SheetError::SftpKeyUnreadable;
    let observed = std::fs::symlink_metadata(selected_path).map_err(|_| unreadable())?;
    if !valid_key_file(&observed) {
        return Err(SheetError::SftpKeyUnsupportedFile);
    }
    // The Host's standalone-file policy opens every component with NOFOLLOW;
    // the final regular FD also has NONBLOCK/CLOEXEC.
    let (canonical_path, mut file) =
        prisena_format_plugin_host::open_selected_standalone_file(selected_path)
            .map_err(|_| unreadable())?;
    let before = file.metadata().map_err(|_| unreadable())?;
    let opened_path = std::fs::symlink_metadata(&canonical_path).map_err(|_| unreadable())?;
    verify_key_state(&observed, &before)?;
    verify_key_state(&before, &opened_path)?;
    let length = usize::try_from(before.len()).map_err(|_| SheetError::SftpKeyUnsupportedFile)?;
    let mut raw = Zeroizing::new(Vec::new());
    raw.try_reserve_exact(length).map_err(|_| unreadable())?;
    raw.resize(length, 0);
    check_owner(owner_is_live)?;
    file.read_exact(raw.as_mut_slice()).map_err(|error| {
        if error.kind() == ErrorKind::UnexpectedEof {
            SheetError::SftpKeyChanged
        } else {
            unreadable()
        }
    })?;
    // Growth is refused without placing an extra byte in an ordinary buffer.
    let mut extra = Zeroizing::new([0_u8; 1]);
    loop {
        match file.read(extra.as_mut_slice()) {
            Ok(0) => break,
            Ok(_) => return Err(SheetError::SftpKeyChanged),
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return Err(unreadable()),
        }
    }
    let after = file.metadata().map_err(|_| unreadable())?;
    let current_selected = std::fs::symlink_metadata(selected_path).map_err(|_| unreadable())?;
    let current_canonical = std::fs::symlink_metadata(canonical_path).map_err(|_| unreadable())?;
    verify_key_state(&before, &after)?;
    verify_key_state(&before, &current_selected)?;
    verify_key_state(&before, &current_canonical)?;
    check_owner(owner_is_live)?;
    match String::from_utf8(std::mem::take(&mut *raw)) {
        Ok(text) => Ok(Zeroizing::new(text)),
        Err(error) => {
            drop(Zeroizing::new(error.into_bytes()));
            Err(SheetError::SftpKeyUnsupported)
        }
    }
}

fn valid_key_file(metadata: &Metadata) -> bool {
    metadata.is_file()
        && !metadata.file_type().is_symlink()
        && (MIN_KEY_FILE_BYTES..=MAX_SFTP_PRIVATE_KEY_FILE_BYTES as u64).contains(&metadata.len())
}

fn verify_key_state(expected: &Metadata, actual: &Metadata) -> Result<(), SheetError> {
    let unchanged = valid_key_file(actual)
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
        Err(SheetError::SftpKeyChanged)
    }
}

fn rectangle(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}
