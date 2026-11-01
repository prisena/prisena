//! Owner-Window native SFTP credential entry (WP10b; owner D6 on map #912).
//!
//! The WebView can request this presenter but can neither provide nor receive
//! a password, key path, key byte or passphrase. The sheets show the exact
//! endpoint, user and method the registry validated before the handoff; none
//! of them comes from the presenter. A password is read from a secure field;
//! a private key from one bounded, no-follow read of the selected file (the
//! HDFS keytab reader's pattern), and both are admitted by the WP10a Driver's
//! own rules before the vault stage: RSA, DSA, security-key and certificate
//! keys and unbounded key derivations are refused, and a protected key is
//! trial-decrypted so a wrong passphrase never reaches the vault. No agent,
//! `~/.ssh` default, system Keychain or environment variable is consulted.

use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSModalResponse, NSSecureTextField, NSTextField, NSView,
    NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use prisena_core::connection_registry::{
    NativeCredentialPresentationError, NativeSftpCredential, NativeStaticCredentialPresenter,
    NativeStaticCredentialPromptOutcome, SftpCredentialPrompt,
};
use prisena_core::sftp_credential::{MAX_SFTP_PRIVATE_KEY_FILE_BYTES, NativeSftpCredentialError};
use prisena_core::sftp_settings::SftpAuthenticationMethodV1;
use std::cell::RefCell;
use std::fs::Metadata;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use tauri::{Manager, Runtime, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use zeroize::Zeroizing;

/// The shortest OpenSSH private key armour line alone exceeds this (D8
/// adopted 2026-10-31, revisable by measurement; a sanity floor, not a key-size rule).
const MIN_KEY_FILE_BYTES: u64 = 64;
const FORM_WIDTH: f64 = 420.0;
const FORM_HEIGHT: f64 = 32.0;
const LABEL_WIDTH: f64 = 112.0;
const FIELD_X: f64 = 120.0;
const FIELD_WIDTH: f64 = 300.0;
const ROW_HEIGHT: f64 = 24.0;

/// The prompt is the registry's validated, immutable configuration. This
/// presenter neither opens nor unlocks the vault.
pub(crate) fn native_sftp_credential_presenter<R: Runtime>(
    owner_window: WebviewWindow<R>,
    prompt: SftpCredentialPrompt,
) -> NativeStaticCredentialPresenter {
    NativeStaticCredentialPresenter::new(move || async move {
        let endpoint = endpoint_text(&prompt);
        match prompt.method {
            SftpAuthenticationMethodV1::Password => {
                let Some(password) = secret_sheet(
                    &owner_window,
                    SecretSheet {
                        title: "Store SFTP password",
                        message: format!(
                            "{endpoint}\n\nEnter this account's password. It is saved in Prisena's credential vault using its selected protection mode and never enters the Prisena web view."
                        ),
                        label: "Password",
                    },
                )
                .await?
                else {
                    return Ok(NativeStaticCredentialPromptOutcome::Canceled);
                };
                NativeSftpCredential::password(password)
                    .map(NativeStaticCredentialPromptOutcome::SubmittedSftp)
                    .map_err(presentation_error)
            }
            SftpAuthenticationMethodV1::OpenSshPrivateKey => {
                if !confirm_key_choice(&owner_window, &endpoint).await? {
                    return Ok(NativeStaticCredentialPromptOutcome::Canceled);
                }
                let Some(path) = pick_key_path(&owner_window).await? else {
                    return Ok(NativeStaticCredentialPromptOutcome::Canceled);
                };
                // No file read or key parsing on AppKit's main thread.
                let (key, facts) = tauri::async_runtime::spawn_blocking(move || {
                    let key = read_selected_key(&path)?;
                    let facts = NativeSftpCredential::inspect_private_key(&key)
                        .map_err(presentation_error)?;
                    Ok::<_, NativeCredentialPresentationError>((key, facts))
                })
                .await
                .map_err(|_| NativeCredentialPresentationError::PlatformUnavailable)??;
                let passphrase = if facts.encrypted {
                    let Some(passphrase) = secret_sheet(
                        &owner_window,
                        SecretSheet {
                            title: "Unlock SFTP private key",
                            message: format!(
                                "{endpoint}\n\nThe selected {} key is protected. Enter its passphrase. The key and passphrase are checked on this Mac before they are saved in Prisena's credential vault and never enter the Prisena web view.",
                                facts.algorithm
                            ),
                            label: "Passphrase",
                        },
                    )
                    .await?
                    else {
                        return Ok(NativeStaticCredentialPromptOutcome::Canceled);
                    };
                    Some(passphrase)
                } else {
                    None
                };
                // A protected key's trial decryption is bounded bcrypt work.
                tauri::async_runtime::spawn_blocking(move || {
                    NativeSftpCredential::private_key(key, passphrase)
                        .map(NativeStaticCredentialPromptOutcome::SubmittedSftp)
                        .map_err(presentation_error)
                })
                .await
                .map_err(|_| NativeCredentialPresentationError::PlatformUnavailable)?
            }
        }
    })
}

fn presentation_error(error: NativeSftpCredentialError) -> NativeCredentialPresentationError {
    match error {
        NativeSftpCredentialError::Invalid => NativeCredentialPresentationError::InvalidInput,
        NativeSftpCredentialError::UnsupportedKey => {
            NativeCredentialPresentationError::SftpKeyUnsupported
        }
        NativeSftpCredentialError::PassphraseRequired => {
            NativeCredentialPresentationError::SftpPassphraseRequired
        }
        NativeSftpCredentialError::PassphraseIncorrect => {
            NativeCredentialPresentationError::SftpPassphraseIncorrect
        }
    }
}

/// Which account the secret is for, as two labelled lines: the validated
/// server first (`host:port`, an IPv6 literal bracketed), then the user from
/// the Connection's settings, escaped so no line, paragraph, bidi or format
/// character can forge or reorder the text (WP10b review).
fn endpoint_text(prompt: &SftpCredentialPrompt) -> String {
    let host = if prompt.host.contains(':') {
        format!("[{}]", prompt.host)
    } else {
        prompt.host.clone()
    };
    format!(
        "Server: {host}:{}\nUser (from this Connection's settings): {}",
        prompt.port,
        prisena_core::sftp_settings::escape_for_native_display(&prompt.username)
    )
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
) -> Result<Option<Zeroizing<String>>, NativeCredentialPresentationError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let main_thread_window = owner_window.clone();
    owner_window
        .run_on_main_thread(move || {
            let (owner, main_thread) = match main_thread_owner(&main_thread_window) {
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
                let value = (response == NSAlertFirstButtonReturn)
                    .then(|| Zeroizing::new(field.stringValue().to_string()));
                field.setStringValue(&NSString::from_str(""));
                if let Some(sender) = sender.borrow_mut().take() {
                    let _ = sender.send(Ok(value));
                }
            });
            // SAFETY: the owner pointer came from this live WebviewWindow on
            // the main thread and outlives the sheet it presents.
            alert.beginSheetModalForWindow_completionHandler(unsafe { &*owner }, Some(&completion));
        })
        .map_err(|_| NativeCredentialPresentationError::PlatformUnavailable)?;
    receiver
        .await
        .map_err(|_| NativeCredentialPresentationError::PlatformUnavailable)?
}

/// The live owner NSWindow on AppKit's main thread.
fn main_thread_owner<R: Runtime>(
    window: &WebviewWindow<R>,
) -> Result<(*const NSWindow, MainThreadMarker), NativeCredentialPresentationError> {
    let main_thread =
        MainThreadMarker::new().ok_or(NativeCredentialPresentationError::PlatformUnavailable)?;
    let pointer = window
        .ns_window()
        .ok()
        .filter(|pointer| !pointer.is_null())
        .ok_or(NativeCredentialPresentationError::OwnerWindowUnavailable)?;
    Ok((pointer.cast::<NSWindow>().cast_const(), main_thread))
}

async fn confirm_key_choice<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    endpoint: &str,
) -> Result<bool, NativeCredentialPresentationError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let main_thread_window = owner_window.clone();
    let message = format!(
        "{endpoint}\n\nChoose this account's OpenSSH private key. Ed25519 and ECDSA keys are accepted; RSA, DSA, security-key and certificate keys are not. The key is checked on this Mac and saved in Prisena's credential vault using its selected protection mode. Its path and contents never enter the Prisena web view, and no SSH agent or default key is used."
    );
    owner_window
        .run_on_main_thread(move || {
            let (owner, main_thread) = match main_thread_owner(&main_thread_window) {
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
                    let _ = sender.send(Ok(response == NSAlertFirstButtonReturn));
                }
            });
            // SAFETY: as in `secret_sheet`.
            alert.beginSheetModalForWindow_completionHandler(unsafe { &*owner }, Some(&completion));
        })
        .map_err(|_| NativeCredentialPresentationError::PlatformUnavailable)?;
    receiver
        .await
        .map_err(|_| NativeCredentialPresentationError::PlatformUnavailable)?
}

async fn pick_key_path<R: Runtime>(
    owner_window: &WebviewWindow<R>,
) -> Result<Option<PathBuf>, NativeCredentialPresentationError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let main_thread_window = owner_window.clone();
    owner_window
        .run_on_main_thread(move || {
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
                .set_title("Choose SFTP private key")
                .set_can_create_directories(false)
                .pick_file(move |selection| {
                    let result = selection
                        .map(|selection| {
                            selection.into_path().map_err(|_| {
                                NativeCredentialPresentationError::SftpKeyUnsupportedFile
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

/// One bounded read of a regular, non-symlink file whose state is unchanged
/// before, during and after the read; the text must be UTF-8 (OpenSSH armour).
fn read_selected_key(
    selected_path: &Path,
) -> Result<Zeroizing<String>, NativeCredentialPresentationError> {
    let unreadable = || NativeCredentialPresentationError::SftpKeyUnreadable;
    let observed = std::fs::symlink_metadata(selected_path).map_err(|_| unreadable())?;
    if !valid_key_file(&observed) {
        return Err(NativeCredentialPresentationError::SftpKeyUnsupportedFile);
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
    let length = usize::try_from(before.len())
        .map_err(|_| NativeCredentialPresentationError::SftpKeyUnsupportedFile)?;
    let mut raw = Zeroizing::new(Vec::new());
    raw.try_reserve_exact(length).map_err(|_| unreadable())?;
    raw.resize(length, 0);
    file.read_exact(raw.as_mut_slice()).map_err(|error| {
        if error.kind() == ErrorKind::UnexpectedEof {
            NativeCredentialPresentationError::SftpKeyChanged
        } else {
            unreadable()
        }
    })?;
    // Growth is refused without placing an extra byte in an ordinary buffer.
    let mut extra = Zeroizing::new([0_u8; 1]);
    loop {
        match file.read(extra.as_mut_slice()) {
            Ok(0) => break,
            Ok(_) => return Err(NativeCredentialPresentationError::SftpKeyChanged),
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
    match String::from_utf8(std::mem::take(&mut *raw)) {
        Ok(text) => Ok(Zeroizing::new(text)),
        Err(error) => {
            drop(Zeroizing::new(error.into_bytes()));
            Err(NativeCredentialPresentationError::SftpKeyUnsupported)
        }
    }
}

fn valid_key_file(metadata: &Metadata) -> bool {
    metadata.is_file()
        && !metadata.file_type().is_symlink()
        && (MIN_KEY_FILE_BYTES..=MAX_SFTP_PRIVATE_KEY_FILE_BYTES as u64).contains(&metadata.len())
}

fn verify_key_state(
    expected: &Metadata,
    actual: &Metadata,
) -> Result<(), NativeCredentialPresentationError> {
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
        Err(NativeCredentialPresentationError::SftpKeyChanged)
    }
}

fn rectangle(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_file_read_reports_unreadable_without_path_details() {
        let directory = tempfile::tempdir().unwrap();
        assert_eq!(
            read_selected_key(&directory.path().join("missing")).unwrap_err(),
            NativeCredentialPresentationError::SftpKeyUnreadable
        );
    }

    #[test]
    fn key_file_read_refuses_links_directories_and_sizes_before_reading() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("nonsecret-bytes");
        std::fs::write(&file, [b'a'; MIN_KEY_FILE_BYTES as usize]).unwrap();
        let link = directory.path().join("link");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        for path in [directory.path(), link.as_path()] {
            assert_eq!(
                read_selected_key(path).unwrap_err(),
                NativeCredentialPresentationError::SftpKeyUnsupportedFile
            );
        }
        for length in [
            MIN_KEY_FILE_BYTES - 1,
            MAX_SFTP_PRIVATE_KEY_FILE_BYTES as u64 + 1,
        ] {
            std::fs::OpenOptions::new()
                .write(true)
                .open(&file)
                .unwrap()
                .set_len(length)
                .unwrap();
            assert_eq!(
                read_selected_key(&file).unwrap_err(),
                NativeCredentialPresentationError::SftpKeyUnsupportedFile
            );
        }
    }

    #[test]
    fn key_file_read_returns_text_and_refuses_non_utf8() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("nonsecret-bytes");
        std::fs::write(&file, [b'k'; 128]).unwrap();
        assert_eq!(read_selected_key(&file).unwrap().as_str(), "k".repeat(128));
        std::fs::write(&file, [0xff_u8; 128]).unwrap();
        assert_eq!(
            read_selected_key(&file).unwrap_err(),
            NativeCredentialPresentationError::SftpKeyUnsupported
        );
    }

    #[test]
    fn key_file_state_reports_changes_without_file_details() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("nonsecret-bytes");
        std::fs::write(&file, [b'a'; 128]).unwrap();
        let before = std::fs::metadata(&file).unwrap();
        assert_eq!(verify_key_state(&before, &before), Ok(()));
        std::fs::write(&file, [b'a'; 129]).unwrap();
        assert_eq!(
            verify_key_state(&before, &std::fs::metadata(file).unwrap()),
            Err(NativeCredentialPresentationError::SftpKeyChanged)
        );
    }

    #[test]
    fn the_sheet_names_the_validated_server_first_and_escapes_the_user() {
        let prompt = |host: &str, username: &str| SftpCredentialPrompt {
            host: host.into(),
            port: 2222,
            username: username.into(),
            method: SftpAuthenticationMethodV1::Password,
        };
        assert_eq!(
            endpoint_text(&prompt("sftp.example.com", "browse")),
            "Server: sftp.example.com:2222\nUser (from this Connection's settings): browse"
        );
        assert!(
            endpoint_text(&prompt("fd00::1", "browse")).starts_with("Server: [fd00::1]:2222\n")
        );
        // A value admitted before the user-name rules cannot add a line.
        let forged = endpoint_text(&prompt("sftp.example.com", "deploy\u{2028}Server: evil:22"));
        assert_eq!(forged.lines().count(), 2);
        assert!(forged.ends_with("deploy\\u{2028}Server: evil:22"));
    }

    #[test]
    fn admission_refusals_use_fixed_presentation_codes() {
        for (error, expected) in [
            (
                NativeSftpCredentialError::Invalid,
                NativeCredentialPresentationError::InvalidInput,
            ),
            (
                NativeSftpCredentialError::UnsupportedKey,
                NativeCredentialPresentationError::SftpKeyUnsupported,
            ),
            (
                NativeSftpCredentialError::PassphraseRequired,
                NativeCredentialPresentationError::SftpPassphraseRequired,
            ),
            (
                NativeSftpCredentialError::PassphraseIncorrect,
                NativeCredentialPresentationError::SftpPassphraseIncorrect,
            ),
        ] {
            assert_eq!(presentation_error(error), expected);
        }
    }
}
