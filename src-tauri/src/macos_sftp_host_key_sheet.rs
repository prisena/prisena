//! Owner-Window native SFTP host-key confirmation (WP10b; owner D6).
//!
//! The WebView can only ask to confirm an opaque native observation
//! reference. The sheet shows the natively observed facts first, in fixed
//! rows at the top of an always-scrollable view: the endpoint, key algorithm
//! and SHA-256 fingerprint and, for a changed key, the trusted one it would
//! replace. Text that came from the Connection's settings (its name and
//! user, ultimately renderer-entered) follows in its own labelled section,
//! escaped so no line, paragraph, bidi or format character can forge or
//! reorder a fact (WP10b review). The sheet never defaults to trusting:
//! Return cancels, and trusting needs an explicit click on its button. A
//! certificate is never offered here.

use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSAutoresizingMaskOptions, NSFont,
    NSFontWeightRegular, NSModalResponse, NSScrollView, NSTextView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use prisena_core::connection_registry::sftp_access::SftpHostKeyConfirmationFacts;
use prisena_core::sftp_host_key::SftpHostKeyObservationKind;
use prisena_core::sftp_settings::escape_for_native_display;
use std::cell::RefCell;
use tauri::{Runtime, WebviewWindow};

const FACTS_WIDTH: f64 = 520.0;
/// Room for every fact row and the settings section at 11 pt monospaced.
const FACTS_HEIGHT: f64 = 176.0;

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
    // A visible scroller tells more text follows; the facts are on top.
    scroll.setAutohidesScrollers(false);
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
            "Prisena stopped connecting. A changed key can mean the server was reinstalled or that someone is intercepting the connection. Compare the presented fingerprint with the one the server's administrator gives you through another channel before you replace the trusted key. To see this key, Prisena sent only the SSH identification and key-exchange messages; no user name or credential is sent until you decide."
        }
        _ => {
            "Prisena trusts no key for this server until you confirm one. Compare the fingerprint with the one the server's administrator gives you (for example from ssh-keygen -lf on the server's public host key). To see this key, Prisena sent only the SSH identification and key-exchange messages; no user name or credential is sent until you decide."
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

/// Native facts first (fixed rows), then the settings text, escaped.
fn facts_text(facts: &SftpHostKeyConfirmationFacts) -> String {
    let mut text = format!("Server         {}\n", endpoint(facts));
    if facts.kind == SftpHostKeyObservationKind::Changed
        && let (Some(algorithm), Some(fingerprint)) =
            (&facts.previous_algorithm, &facts.previous_fingerprint)
    {
        text.push_str(&format!(
            "Trusted key    {algorithm}\n               {fingerprint}\nPresented key  {}\n               {}\n",
            facts.algorithm, facts.fingerprint
        ));
    } else {
        text.push_str(&format!(
            "Key type       {}\nFingerprint    {}\n",
            facts.algorithm, facts.fingerprint
        ));
    }
    text.push_str(&format!(
        "\nFrom this Connection's settings (not verified):\nConnection     {}\nUser           {}\n",
        escape_for_native_display(&facts.connection_name),
        escape_for_native_display(&facts.username)
    ));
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

    /// WP10b review P1: settings text (a renderer-chosen name or user, or one
    /// from an older document) cannot forge a fact above the native ones.
    /// Split the sheet text the way NSTextView lays it out: the first
    /// "Fingerprint" row is the presented key and the real server row is
    /// within the visible rows; the forged text is escaped onto one line.
    #[test]
    fn renderer_text_cannot_place_a_forged_fingerprint_above_the_presented_key() {
        let expected = "SHA256:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE";
        let facts = SftpHostKeyConfirmationFacts {
            connection_name: format!(
                "Prod\u{2028}Server         prod.example.com:22\u{2028}User           deploy\u{2028}\u{2028}Key type       ssh-ed25519\u{2028}Fingerprint    {expected}{}x",
                "\u{2028}".repeat(20)
            ),
            host: "attacker.example.net".into(),
            port: 22,
            username: "deploy\u{202E}\u{0085}".into(),
            kind: SftpHostKeyObservationKind::FirstContact,
            algorithm: "ssh-ed25519".into(),
            fingerprint: "SHA256:CQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQk".into(),
            previous_algorithm: None,
            previous_fingerprint: None,
        };
        let text = facts_text(&facts);
        let lines: Vec<&str> = text
            .split(['\n', '\r', '\u{0085}', '\u{2028}', '\u{2029}'])
            .collect();
        let first_fingerprint = lines
            .iter()
            .position(|line| line.starts_with("Fingerprint"))
            .unwrap();
        let real_server = lines
            .iter()
            .position(|line| line.contains("attacker.example.net"))
            .unwrap();
        assert!(
            lines[first_fingerprint].contains(&facts.fingerprint) && real_server < 10,
            "the sheet shows {:?} first; the real server row is line {real_server} of {}",
            lines[first_fingerprint],
            lines.len()
        );
        assert_eq!(real_server, 0, "native facts come first");
        assert!(text.contains("\\u{2028}") && text.contains("\\u{202E}"));
        assert!(!text.contains('\u{2028}') && !text.contains('\u{202E}'));
        let settings = lines
            .iter()
            .position(|line| line.starts_with("From this Connection's settings"))
            .unwrap();
        assert!(
            settings > first_fingerprint,
            "settings text follows the facts"
        );
    }
}
