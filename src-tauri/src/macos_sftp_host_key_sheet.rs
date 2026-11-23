//! Owner-Window native SFTP host-key confirmation (WP10b; owner D6).
//!
//! The WebView can only ask to confirm an opaque native observation
//! reference. The sheet shows the natively observed facts first, in fixed
//! rows at the top of an always-scrollable view: the endpoint, key algorithm
//! and SHA-256 fingerprint and, for a changed key, the trusted one it would
//! replace. Text that came from the Connection's settings (its name and
//! user, ultimately renderer-entered) follows in its own labelled section,
//! escaped so no line, paragraph, bidi, format, invisible or padding
//! character can forge or reorder a fact (WP10b review, extended by the
//! WP11b review). Every wrapped value continues right of the value column
//! (`macos_trust_sheet`), so no text can lay itself out as a fact row. The
//! sheet never defaults to trusting: Return and Escape cancel, and trusting
//! needs an explicit click on its button. A certificate is never offered
//! here.

use crate::macos_trust_sheet::facts_accessory;
use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSModalResponse, NSWindow};
use objc2_foundation::NSString;
use prisena_core::connection_registry::SftpHostKeyObservationKind;
use prisena_core::sftp_host_key::SftpHostKeyReview;
use prisena_core::workspace_root::escape_for_native_display;
use std::cell::RefCell;
use tauri::{Runtime, WebviewWindow};

const FACTS_WIDTH: f64 = 520.0;
/// Room for every fact row and the settings section at 11 pt monospaced.
const FACTS_HEIGHT: f64 = 176.0;

/// Ok(true) only when the user explicitly chose to trust the shown key.
pub(crate) async fn confirm_host_key<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    facts: SftpHostKeyReview,
    owner_is_live: impl FnOnce() -> bool + Send + 'static,
) -> Result<bool, &'static str> {
    if facts.observed.kind == SftpHostKeyObservationKind::CertificateRefused {
        return Err("sftpHostKeyNotConfirmable");
    }
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let main_thread_window = owner_window.clone();
    owner_window
        .run_on_main_thread(move || {
            if !owner_is_live() {
                let _ = sender.send(Err("connectionOwnerUnavailable"));
                return;
            }
            let Some(main_thread) = MainThreadMarker::new() else {
                let _ = sender.send(Err("sftpHostKeySheetUnavailable"));
                return;
            };
            let Ok(pointer) = main_thread_window.ns_window() else {
                let _ = sender.send(Err("sftpHostKeySheetUnavailable"));
                return;
            };
            if pointer.is_null() {
                let _ = sender.send(Err("sftpHostKeySheetUnavailable"));
                return;
            }
            // SAFETY: this live owner WebviewWindow supplied the native window
            // pointer, and all AppKit access stays inside the main-thread call.
            let owner = unsafe { &*pointer.cast::<NSWindow>() };
            present(owner, main_thread, &facts, sender);
        })
        .map_err(|_| "sftpHostKeySheetUnavailable")?;
    receiver.await.map_err(|_| "sftpHostKeySheetUnavailable")?
}

fn present(
    owner: &NSWindow,
    main_thread: MainThreadMarker,
    facts: &SftpHostKeyReview,
    sender: tokio::sync::oneshot::Sender<Result<bool, &'static str>>,
) {
    let changed = facts.observed.kind == SftpHostKeyObservationKind::Changed;
    let alert = NSAlert::new(main_thread);
    alert.setAlertStyle(if changed {
        NSAlertStyle::Critical
    } else {
        NSAlertStyle::Warning
    });
    alert.setMessageText(&NSString::from_str(title(facts.observed.kind)));
    alert.setInformativeText(&NSString::from_str(guidance(facts.observed.kind)));
    let trust = alert.addButtonWithTitle(&NSString::from_str(if changed {
        "Replace Trusted Key"
    } else {
        "Trust Host Key"
    }));
    let cancel = alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    // Never a default for trusting: Return cancels, and so does Escape
    // (through the accessory's Escape button).
    trust.setKeyEquivalent(&NSString::from_str(""));
    cancel.setKeyEquivalent(&NSString::from_str("\r"));
    // Selectable monospaced facts, so a fingerprint can be compared or copied.
    let Some(accessory) = facts_accessory(
        main_thread,
        &facts_text(facts),
        FACTS_WIDTH,
        FACTS_HEIGHT,
        &cancel,
    ) else {
        let _ = sender.send(Err("sftpHostKeySheetUnavailable"));
        return;
    };
    alert.setAccessoryView(Some(&accessory));
    alert.layout();

    let sender = RefCell::new(Some(sender));
    let completion = RcBlock::new(move |response: NSModalResponse| {
        if let Some(sender) = sender.borrow_mut().take() {
            let _ = sender.send(Ok(response == NSAlertFirstButtonReturn));
        }
    });
    alert.beginSheetModalForWindow_completionHandler(owner, Some(&completion));
}

fn title(kind: SftpHostKeyObservationKind) -> &'static str {
    match kind {
        SftpHostKeyObservationKind::Changed => "The SFTP server's host key changed",
        _ => "Trust this SFTP server's host key?",
    }
}

fn guidance(kind: SftpHostKeyObservationKind) -> &'static str {
    match kind {
        SftpHostKeyObservationKind::Changed => {
            "Prisena stopped connecting. A changed key can mean the server was reinstalled or that someone is intercepting the connection. Compare the presented fingerprint with the one the server's administrator gives you through another channel before you replace the trusted key. To see this key, Prisena sent only the SSH identification and key-exchange messages; no user name or credential is sent until you decide."
        }
        _ => {
            "Prisena trusts no key for this server until you confirm one. Compare the fingerprint with the one the server's administrator gives you (for example from ssh-keygen -lf on the server's public host key). To see this key, Prisena sent only the SSH identification and key-exchange messages; no user name or credential is sent until you decide."
        }
    }
}

/// `host:port`, with an IPv6 literal bracketed.
fn endpoint(facts: &SftpHostKeyReview) -> String {
    if facts.observed.host.contains(':') {
        format!("[{}]:{}", facts.observed.host, facts.observed.port)
    } else {
        format!("{}:{}", facts.observed.host, facts.observed.port)
    }
}

/// Native facts first (fixed rows), then the settings text, escaped.
fn facts_text(facts: &SftpHostKeyReview) -> String {
    let mut text = format!("Server         {}\n", endpoint(facts));
    if facts.observed.kind == SftpHostKeyObservationKind::Changed
        && let Some(trusted) = &facts.trusted
    {
        text.push_str(&format!(
            "Trusted key    {}\n               {}\nPresented key  {}\n               {}\n",
            trusted.algorithm(),
            trusted.fingerprint(),
            facts.observed.algorithm,
            facts.observed.fingerprint
        ));
    } else {
        text.push_str(&format!(
            "Key type       {}\nFingerprint    {}\n",
            facts.observed.algorithm, facts.observed.fingerprint
        ));
    }
    text.push_str(&format!(
        "\nFrom this Connection's settings (not verified):\nConnection     {}\nUser           {}\n",
        escape_for_native_display(&facts.connection_name),
        escape_for_native_display(&facts.username)
    ));
    text
}
