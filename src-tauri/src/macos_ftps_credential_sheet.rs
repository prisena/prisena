//! Owner-Window native FTPS password entry (WP11b; owner D7 on map #912).
//!
//! The WebView can request this presenter but can neither provide nor receive
//! a password. The sheet shows the exact endpoint, TLS mode and user the
//! registry validated before the handoff; none of them comes from the
//! presenter. The password is read from one secure field, cleared inside the
//! sheet's completion and admitted by the WP11a Driver's control-line rule
//! (no CR, LF or NUL) before the vault stage. No system Keychain item,
//! environment variable or anonymous login is consulted.

use crate::credential_vault::ftps_credential::{NativeFtpsCredential, NativeFtpsCredentialError};
use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSModalResponse, NSSecureTextField, NSTextField, NSView,
    NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use prisena_core::workspace_root::{
    FtpsConnectionSettingsV1, FtpsModeV1, MAX_FTPS_PASSWORD_BYTES, escape_for_native_display,
};
use std::cell::RefCell;
use std::sync::Arc;
use tauri::{Runtime, WebviewWindow};
use zeroize::Zeroizing;

const FORM_WIDTH: f64 = 420.0;
const FORM_HEIGHT: f64 = 32.0;
const LABEL_WIDTH: f64 = 112.0;
const FIELD_X: f64 = 120.0;
const FIELD_WIDTH: f64 = 300.0;
const ROW_HEIGHT: f64 = 24.0;

type OwnerCheck = Arc<dyn Fn() -> bool + Send + Sync>;

pub(crate) async fn present_for_connection<R: Runtime>(
    window: &WebviewWindow<R>,
    configuration: &FtpsConnectionSettingsV1,
    owner_is_live: OwnerCheck,
) -> Result<Option<NativeFtpsCredential>, &'static str> {
    let message = sheet_message(
        configuration.host(),
        configuration.port(),
        configuration.mode(),
        configuration.username(),
    );
    let Some(password) = password_sheet(window, message, owner_is_live).await? else {
        return Ok(None);
    };
    NativeFtpsCredential::password(password)
        .map(Some)
        .map_err(presentation_error)
}

fn presentation_error(error: NativeFtpsCredentialError) -> &'static str {
    match error {
        NativeFtpsCredentialError::Invalid => "ftpsCredentialInvalid",
        NativeFtpsCredentialError::Unrepresentable => "ftpsPasswordUnrepresentable",
    }
}

/// `host:port`, with an IPv6 literal bracketed.
fn endpoint(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

pub(crate) fn mode_text(mode: FtpsModeV1) -> &'static str {
    match mode {
        FtpsModeV1::Explicit => "Explicit FTPS (AUTH TLS on the control port)",
        FtpsModeV1::Implicit => "Implicit FTPS (TLS from the first byte)",
    }
}

/// Which account the password is for: the validated server and TLS mode
/// first, then the user from the Connection's settings, labelled and
/// escaped so no line, paragraph, bidi or format character can forge or
/// reorder the text (the WP10b review rule).
fn sheet_message(host: &str, port: u16, mode: FtpsModeV1, username: &str) -> String {
    format!(
        "Server: {}\nTLS: {}\nUser (from this Connection's settings): {}\n\nEnter the FTPS account password for the server and user shown above. The Prisena master password only unlocks the credential vault.\n\nThe FTPS account password is saved in Prisena's credential vault using its selected protection mode and never enters the Prisena web view. Prisena sends it only over this server's TLS connection, after its certificate is trusted and data protection (PBSZ 0, PROT P) is accepted; never in plaintext.",
        endpoint(host, port),
        mode_text(mode),
        escape_for_native_display(username)
    )
}

/// One secure field; its value is read and cleared inside the completion.
async fn password_sheet<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    message: String,
    owner_is_live: OwnerCheck,
) -> Result<Option<Zeroizing<String>>, &'static str> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let main_thread_window = owner_window.clone();
    owner_window
        .run_on_main_thread(move || {
            if !owner_is_live() {
                let _ = sender.send(Err("connectionOwnerUnavailable"));
                return;
            }
            let (owner, main_thread) = match main_thread_owner(&main_thread_window) {
                Ok(owner) => owner,
                Err(error) => {
                    let _ = sender.send(Err(error));
                    return;
                }
            };
            let alert = NSAlert::new(main_thread);
            alert.setMessageText(&NSString::from_str("Store FTPS account password"));
            alert.setInformativeText(&NSString::from_str(&message));
            alert.addButtonWithTitle(&NSString::from_str("Save"));
            alert.addButtonWithTitle(&NSString::from_str("Cancel"));
            let accessory = NSView::initWithFrame(
                NSView::alloc(main_thread),
                rectangle(0.0, 0.0, FORM_WIDTH, FORM_HEIGHT),
            );
            let label =
                NSTextField::labelWithString(&NSString::from_str("FTPS password"), main_thread);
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
                let value = if !owner_is_live() {
                    Err("connectionOwnerUnavailable")
                } else if response == NSAlertFirstButtonReturn {
                    crate::macos_vault_sheet::read_field(
                        &field.stringValue(),
                        MAX_FTPS_PASSWORD_BYTES,
                    )
                    .map(Some)
                    .map_err(|_| "ftpsCredentialInvalid")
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
        .map_err(|_| "ftpsCredentialSheetUnavailable")?;
    receiver
        .await
        .map_err(|_| "ftpsCredentialSheetUnavailable")?
}

/// The live owner NSWindow on AppKit's main thread.
fn main_thread_owner<R: Runtime>(
    window: &WebviewWindow<R>,
) -> Result<(*const NSWindow, MainThreadMarker), &'static str> {
    let main_thread = MainThreadMarker::new().ok_or("ftpsCredentialSheetUnavailable")?;
    let pointer = window
        .ns_window()
        .ok()
        .filter(|pointer| !pointer.is_null())
        .ok_or("connectionOwnerUnavailable")?;
    Ok((pointer.cast::<NSWindow>().cast_const(), main_thread))
}

fn rectangle(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_password_sheet_names_server_and_mode_before_the_escaped_user() {
        let message = sheet_message(
            "fd00::1",
            990,
            FtpsModeV1::Implicit,
            "browse\u{2028}Server: evil.example:21\u{202E}",
        );
        let lines: Vec<&str> = message
            .split(['\n', '\r', '\u{0085}', '\u{2028}', '\u{2029}'])
            .collect();
        assert_eq!(lines[0], "Server: [fd00::1]:990");
        assert_eq!(lines[1], "TLS: Implicit FTPS (TLS from the first byte)");
        assert!(lines[2].starts_with("User (from this Connection's settings): browse\\u{2028}"));
        assert!(
            message
                .contains("Enter the FTPS account password for the server and user shown above.")
        );
        assert!(message.contains("The Prisena master password only unlocks the credential vault."));
        assert!(!message.contains('\u{2028}') && !message.contains('\u{202E}'));
        assert!(
            !lines.iter().skip(1).any(|line| line.starts_with("Server:")),
            "the user cannot forge a second server line"
        );
        assert_eq!(
            mode_text(FtpsModeV1::Explicit),
            "Explicit FTPS (AUTH TLS on the control port)"
        );
    }

    #[test]
    fn unrepresentable_passwords_map_to_their_own_safe_status() {
        assert_eq!(
            presentation_error(NativeFtpsCredentialError::Unrepresentable),
            "ftpsPasswordUnrepresentable"
        );
        assert_eq!(
            presentation_error(NativeFtpsCredentialError::Invalid),
            "ftpsCredentialInvalid"
        );
    }
}
