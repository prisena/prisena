//! Owner-Window native SFTP host-key confirmation (WP10b; owner D6).
//!
//! The WebView can only ask to confirm an opaque native observation
//! reference; every fact this sheet shows (Connection, endpoint, user, key
//! algorithm, SHA-256 fingerprint and, for a changed key, the trusted one it
//! would replace) comes from the registry's frozen native observation. The
//! sheet never defaults to trusting: Return cancels, and trusting needs an
//! explicit click on its button. A certificate is never offered here.

use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSAutoresizingMaskOptions, NSFont,
    NSFontWeightRegular, NSModalResponse, NSScrollView, NSTextView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use prisena_core::connection_registry::sftp_access::SftpHostKeyConfirmationFacts;
use prisena_core::sftp_host_key::SftpHostKeyObservationKind;
use std::cell::RefCell;
use tauri::{Runtime, WebviewWindow};

const FACTS_WIDTH: f64 = 520.0;
const FACTS_HEIGHT: f64 = 132.0;

/// Ok(true) only when the user explicitly chose to trust the shown key.
pub(crate) async fn confirm_host_key<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    facts: SftpHostKeyConfirmationFacts,
) -> Result<bool, &'static str> {
    if facts.kind == SftpHostKeyObservationKind::CertificateRefused {
        return Err("sftpHostKeyNotConfirmable");
    }
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let main_thread_window = owner_window.clone();
    owner_window
        .run_on_main_thread(move || {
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
    facts: &SftpHostKeyConfirmationFacts,
    sender: tokio::sync::oneshot::Sender<Result<bool, &'static str>>,
) {
    let changed = facts.kind == SftpHostKeyObservationKind::Changed;
    let alert = NSAlert::new(main_thread);
    alert.setAlertStyle(if changed {
        NSAlertStyle::Critical
    } else {
        NSAlertStyle::Warning
    });
    alert.setMessageText(&NSString::from_str(title(facts.kind)));
    alert.setInformativeText(&NSString::from_str(guidance(facts.kind)));
    let trust = alert.addButtonWithTitle(&NSString::from_str(if changed {
        "Replace Trusted Key"
    } else {
        "Trust Host Key"
    }));
    let cancel = alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    // Never a default for trusting: Return cancels.
    trust.setKeyEquivalent(&NSString::from_str(""));
    cancel.setKeyEquivalent(&NSString::from_str("\r"));

    // Selectable monospaced facts, so a fingerprint can be compared or copied.
    let scroll = NSScrollView::initWithFrame(
        NSScrollView::alloc(main_thread),
        rect(FACTS_WIDTH, FACTS_HEIGHT),
    );
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    let content_width = scroll.contentSize().width;
    let text = NSTextView::initWithFrame(
        NSTextView::alloc(main_thread),
        rect(content_width, FACTS_HEIGHT),
    );
    text.setEditable(false);
    text.setSelectable(true);
    text.setRichText(false);
    text.setImportsGraphics(false);
    text.setAutomaticLinkDetectionEnabled(false);
    text.setDrawsBackground(false);
    text.setHorizontallyResizable(false);
    text.setVerticallyResizable(true);
    text.setMinSize(NSSize::new(0.0, FACTS_HEIGHT));
    text.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
    text.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    // SAFETY: the freshly initialized retained text view remains alive here;
    // its default container is retained locally throughout this configuration.
    let Some(container) = (unsafe { text.textContainer() }) else {
        let _ = sender.send(Err("sftpHostKeySheetUnavailable"));
        return;
    };
    container.setContainerSize(NSSize::new(content_width, f64::MAX));
    container.setWidthTracksTextView(true);
    // SAFETY: a system font constant read on the main thread.
    text.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
        11.0,
        unsafe { NSFontWeightRegular },
    )));
    text.setString(&NSString::from_str(&facts_text(facts)));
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

fn title(kind: SftpHostKeyObservationKind) -> &'static str {
    match kind {
        SftpHostKeyObservationKind::Changed => "The SFTP server's host key changed",
        _ => "Trust this SFTP server's host key?",
    }
}

fn guidance(kind: SftpHostKeyObservationKind) -> &'static str {
    match kind {
        SftpHostKeyObservationKind::Changed => {
            "Prisena stopped connecting. A changed key can mean the server was reinstalled or that someone is intercepting the connection. Compare the presented fingerprint with the one the server's administrator gives you through another channel before you replace the trusted key. Nothing is sent to this server until you decide."
        }
        _ => {
            "Prisena has not connected to this server before and trusts no key until you confirm one. Compare the fingerprint with the one the server's administrator gives you (for example from ssh-keygen -lf on the server's public host key). Nothing is sent to this server until you decide."
        }
    }
}

/// `host:port`, with an IPv6 literal bracketed.
fn endpoint(facts: &SftpHostKeyConfirmationFacts) -> String {
    if facts.host.contains(':') {
        format!("[{}]:{}", facts.host, facts.port)
    } else {
        format!("{}:{}", facts.host, facts.port)
    }
}

fn facts_text(facts: &SftpHostKeyConfirmationFacts) -> String {
    let mut text = format!(
        "Connection     {}\nServer         {}\nUser           {}\n",
        facts.connection_name,
        endpoint(facts),
        facts.username
    );
    if facts.kind == SftpHostKeyObservationKind::Changed
        && let (Some(algorithm), Some(fingerprint)) =
            (&facts.previous_algorithm, &facts.previous_fingerprint)
    {
        text.push_str(&format!(
            "\nTrusted key    {algorithm}\n               {fingerprint}\nPresented key  {}\n               {}\n",
            facts.algorithm, facts.fingerprint
        ));
    } else {
        text.push_str(&format!(
            "\nKey type       {}\nFingerprint    {}\n",
            facts.algorithm, facts.fingerprint
        ));
    }
    text
}

fn rect(width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(kind: SftpHostKeyObservationKind) -> SftpHostKeyConfirmationFacts {
        SftpHostKeyConfirmationFacts {
            connection_name: "Archive".into(),
            host: "fd00::1".into(),
            port: 22,
            username: "browse".into(),
            kind,
            algorithm: "ssh-ed25519".into(),
            fingerprint: "SHA256:new".into(),
            previous_algorithm: Some("ssh-ed25519".into()),
            previous_fingerprint: Some("SHA256:old".into()),
        }
    }

    #[test]
    fn a_changed_key_shows_both_fingerprints_and_first_contact_one() {
        let changed = facts_text(&facts(SftpHostKeyObservationKind::Changed));
        assert!(changed.contains("[fd00::1]:22"));
        assert!(changed.contains("SHA256:old") && changed.contains("SHA256:new"));
        let mut first = facts(SftpHostKeyObservationKind::FirstContact);
        first.previous_algorithm = None;
        first.previous_fingerprint = None;
        let first = facts_text(&first);
        assert!(first.contains("SHA256:new") && !first.contains("Trusted key"));
        assert_ne!(
            title(SftpHostKeyObservationKind::Changed),
            title(SftpHostKeyObservationKind::FirstContact)
        );
    }
}
