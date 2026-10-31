//! Owner-Window native FTPS certificate confirmation (WP11b; owner D7).
//!
//! The WebView can only ask to confirm an opaque native observation
//! reference. The sheet shows what Prisena itself observed first, in fixed
//! rows at the top of an always-scrollable view: the configured server and
//! TLS mode, then the SHA-256 fingerprint of the exact certificate (and, for
//! a change, the trusted fingerprint it would replace). Below them come the
//! certificate's own fields (subject, issuer, alternative names, validity),
//! which the server chose and the Driver read and escaped, labelled as such;
//! for a change, the trusted certificate's fields follow. Text from the
//! Connection's settings (its name and user, ultimately renderer-entered)
//! comes last in its own labelled section, escaped so no line, paragraph,
//! bidi, format, invisible or padding character can forge or reorder a fact
//! (the WP10b review rule, extended by the WP11b review). Every wrapped value
//! continues right of the value column (`macos_trust_sheet`), so no text can
//! lay itself out as a fact row. The sheet never defaults to trusting:
//! Return and Escape cancel, and trusting needs an explicit click on its
//! button. Observations come only from control connections, so what the
//! guidance says was sent describes the connection whose certificate this is.

use crate::macos_trust_sheet::{LABEL_COLUMNS, facts_accessory};
use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSModalResponse, NSWindow};
use objc2_foundation::NSString;
use prisena_core::connection_registry::ftps_access::FtpsCertificateConfirmationFacts;
use prisena_core::ftps_certificate::FtpsCertificateObservationKind;
use prisena_core::ftps_settings::{FtpsCertificateFactsV1, FtpsModeV1};
use prisena_core::sftp_settings::escape_for_native_display;
use std::cell::RefCell;
use tauri::{Runtime, WebviewWindow};

const FACTS_WIDTH: f64 = 560.0;
/// Room for the fixed fact rows, both certificates' fields and the settings
/// section at 11 pt monospaced; more scrolls behind a visible scroller.
const FACTS_HEIGHT: f64 = 240.0;

/// Ok(true) only when the user explicitly chose to trust the shown certificate.
pub(crate) async fn confirm_certificate<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    facts: FtpsCertificateConfirmationFacts,
) -> Result<bool, &'static str> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let main_thread_window = owner_window.clone();
    owner_window
        .run_on_main_thread(move || {
            let Some(main_thread) = MainThreadMarker::new() else {
                let _ = sender.send(Err("ftpsCertificateSheetUnavailable"));
                return;
            };
            let Ok(pointer) = main_thread_window.ns_window() else {
                let _ = sender.send(Err("ftpsCertificateSheetUnavailable"));
                return;
            };
            if pointer.is_null() {
                let _ = sender.send(Err("ftpsCertificateSheetUnavailable"));
                return;
            }
            // SAFETY: this live owner WebviewWindow supplied the native window
            // pointer, and all AppKit access stays inside the main-thread call.
            let owner = unsafe { &*pointer.cast::<NSWindow>() };
            present(owner, main_thread, &facts, sender);
        })
        .map_err(|_| "ftpsCertificateSheetUnavailable")?;
    receiver
        .await
        .map_err(|_| "ftpsCertificateSheetUnavailable")?
}

fn present(
    owner: &NSWindow,
    main_thread: MainThreadMarker,
    facts: &FtpsCertificateConfirmationFacts,
    sender: tokio::sync::oneshot::Sender<Result<bool, &'static str>>,
) {
    let changed = facts.kind == FtpsCertificateObservationKind::Changed;
    let alert = NSAlert::new(main_thread);
    alert.setAlertStyle(if changed {
        NSAlertStyle::Critical
    } else {
        NSAlertStyle::Warning
    });
    alert.setMessageText(&NSString::from_str(title(facts.kind)));
    alert.setInformativeText(&NSString::from_str(&guidance(facts.kind, facts.mode)));
    let trust = alert.addButtonWithTitle(&NSString::from_str(if changed {
        "Replace Trusted Certificate"
    } else {
        "Trust Certificate"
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
        let _ = sender.send(Err("ftpsCertificateSheetUnavailable"));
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

fn title(kind: FtpsCertificateObservationKind) -> &'static str {
    match kind {
        FtpsCertificateObservationKind::Changed => "The FTPS server's certificate changed",
        FtpsCertificateObservationKind::FirstContact => "Trust this FTPS server's certificate?",
    }
}

/// What the control connection sent before its certificate was checked,
/// in the configured mode (WP11b review F5/P2-5): rustls may add a TLS 1.3
/// compatibility ChangeCipherSpec, and the refusal closes the connection
/// without a guaranteed alert. The user name and password are not among it.
fn sent_before_check(mode: FtpsModeV1) -> &'static str {
    match mode {
        FtpsModeV1::Explicit => {
            "Before checking this certificate, Prisena sent AUTH TLS and the TLS ClientHello, and with TLS 1.3 possibly a compatibility ChangeCipherSpec; it then closed the connection, without guaranteeing a TLS alert. No user name or password is sent until you trust a certificate."
        }
        FtpsModeV1::Implicit => {
            "Before checking this certificate, Prisena sent the TLS ClientHello, and with TLS 1.3 possibly a compatibility ChangeCipherSpec; it then closed the connection, without guaranteeing a TLS alert. No user name or password is sent until you trust a certificate."
        }
    }
}

fn guidance(kind: FtpsCertificateObservationKind, mode: FtpsModeV1) -> String {
    let lead = match kind {
        FtpsCertificateObservationKind::Changed => {
            "Prisena stopped connecting. The server presented a different certificate than the one you trusted. A renewal looks like this, and so does an interception. Compare the presented SHA-256 fingerprint with one the server's administrator gives you through another channel before you replace the trusted certificate."
        }
        FtpsCertificateObservationKind::FirstContact => {
            "Prisena trusts no certificate for this server until you confirm one. Compare the SHA-256 fingerprint with one the server's administrator gives you through another channel (for example from openssl x509 -noout -fingerprint -sha256 on the server's certificate). Prisena trusts this exact certificate: its names and validity dates are shown but not checked, and a renewed certificate must be confirmed again."
        }
    };
    format!("{lead} {}", sent_before_check(mode))
}

/// `host:port`, with an IPv6 literal bracketed.
fn endpoint(facts: &FtpsCertificateConfirmationFacts) -> String {
    if facts.host.contains(':') {
        format!("[{}]:{}", facts.host, facts.port)
    } else {
        format!("{}:{}", facts.host, facts.port)
    }
}

/// A 95-character fingerprint as two rows of sixteen bytes each, so it never
/// wraps at an arbitrary point.
fn fingerprint_rows(label: &str, fingerprint: &str) -> String {
    let (first, second) = if fingerprint.len() == 95 && fingerprint.is_char_boundary(47) {
        (&fingerprint[..47], fingerprint[48..].to_owned())
    } else {
        (fingerprint, String::new())
    };
    format!(
        "{label:<width$}SHA-256 {first}\n{:<width$}        {second}\n",
        "",
        width = LABEL_COLUMNS
    )
}

/// One certificate's own fields, each on one line (the Driver escaped them;
/// they are escaped again for an older settings record).
fn certificate_fields(heading: &str, facts: &FtpsCertificateFactsV1) -> String {
    let unavailable = "(not readable)";
    let mut text = format!("{heading}\n");
    text.push_str(&format!(
        "Subject        {}\n",
        facts
            .subject()
            .map_or(unavailable.to_owned(), escape_for_native_display)
    ));
    text.push_str(&format!(
        "Issuer         {}\n",
        facts
            .issuer()
            .map_or(unavailable.to_owned(), escape_for_native_display)
    ));
    let names = facts.subject_alternative_names();
    if names.is_empty() {
        text.push_str("Names          (none listed)\n");
    }
    for (index, name) in names.iter().enumerate() {
        let label = if index == 0 { "Names" } else { "" };
        text.push_str(&format!("{label:<15}{}\n", escape_for_native_display(name)));
    }
    if facts.unshown_alternative_names() > 0 {
        text.push_str(&format!(
            "{:<15}(+{} not shown)\n",
            "",
            facts.unshown_alternative_names()
        ));
    }
    text.push_str(&format!(
        "Valid from     {}\nValid until    {}\n",
        facts.not_before().unwrap_or(unavailable),
        facts.not_after().unwrap_or(unavailable)
    ));
    text
}

fn mode_label(mode: FtpsModeV1) -> &'static str {
    crate::macos_ftps_credential_sheet::mode_text(mode)
}

/// Native facts first (fixed rows), then the server-chosen certificate
/// fields, then the settings text, escaped.
fn facts_text(facts: &FtpsCertificateConfirmationFacts) -> String {
    let mut text = format!(
        "Server         {}\nTLS            {}\n",
        endpoint(facts),
        mode_label(facts.mode)
    );
    let changed = facts.kind == FtpsCertificateObservationKind::Changed;
    if changed && let Some(previous) = &facts.previous_fingerprint {
        text.push_str(&fingerprint_rows("Trusted", previous));
        text.push_str(&fingerprint_rows("Presented", &facts.fingerprint));
    } else {
        text.push_str(&fingerprint_rows("Fingerprint", &facts.fingerprint));
    }
    text.push('\n');
    text.push_str(&certificate_fields(
        "Presented certificate (its own fields, chosen by the server):",
        &facts.facts,
    ));
    if changed && let Some(previous) = &facts.previous_facts {
        text.push('\n');
        text.push_str(&certificate_fields(
            "Trusted certificate (as recorded when you confirmed it):",
            previous,
        ));
    }
    text.push_str(&format!(
        "\nFrom this Connection's settings (not verified):\nConnection     {}\nUser           {}\n",
        escape_for_native_display(&facts.connection_name),
        escape_for_native_display(&facts.username)
    ));
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn certificate(subject: &str) -> FtpsCertificateFactsV1 {
        serde_json::from_value(serde_json::json!({
            "subject": subject,
            "issuer": "CN=Example CA",
            "subjectAlternativeNames": ["DNS:ftp.example.com", "IP:192.0.2.1"],
            "unshownAlternativeNames": 2,
            "notBefore": "2026-01-01T00:00:00Z",
            "notAfter": "2027-01-01T00:00:00Z"
        }))
        .unwrap()
    }

    fn fingerprint(byte: u8) -> String {
        prisena_core::ftps_settings::certificate_fingerprint([byte; 32])
    }

    fn facts(kind: FtpsCertificateObservationKind) -> FtpsCertificateConfirmationFacts {
        FtpsCertificateConfirmationFacts {
            connection_name: "Exports".into(),
            host: "fd00::1".into(),
            port: 990,
            mode: FtpsModeV1::Implicit,
            username: "browse".into(),
            kind,
            fingerprint: fingerprint(0xbb),
            facts: certificate("CN=ftp.example.com"),
            previous_fingerprint: Some(fingerprint(0xaa)),
            previous_facts: Some(certificate("CN=old.example.com")),
        }
    }

    #[test]
    fn a_change_shows_both_fingerprints_first_and_both_certificates_after() {
        let text = facts_text(&facts(FtpsCertificateObservationKind::Changed));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Server         [fd00::1]:990");
        assert!(lines[1].starts_with("TLS            Implicit FTPS"));
        assert!(lines[2].starts_with("Trusted        SHA-256 AA:AA:"));
        assert!(lines[4].starts_with("Presented      SHA-256 BB:BB:"));
        assert!(text.contains("CN=ftp.example.com") && text.contains("CN=old.example.com"));
        assert!(text.contains("(+2 not shown)"));
        assert!(text.contains("Valid until    2027-01-01T00:00:00Z"));
        let presented = text.find("Presented certificate").unwrap();
        let trusted = text.find("Trusted certificate").unwrap();
        let settings = text.find("From this Connection's settings").unwrap();
        assert!(text.find("Presented      SHA-256").unwrap() < presented);
        assert!(presented < trusted && trusted < settings);

        let mut first = facts(FtpsCertificateObservationKind::FirstContact);
        first.previous_fingerprint = None;
        first.previous_facts = None;
        let first = facts_text(&first);
        assert!(
            first
                .lines()
                .nth(2)
                .unwrap()
                .starts_with("Fingerprint    SHA-256 BB:BB:")
        );
        assert!(!first.contains("Trusted"));
        assert_ne!(
            title(FtpsCertificateObservationKind::Changed),
            title(FtpsCertificateObservationKind::FirstContact)
        );
    }

    /// Server-chosen certificate fields and settings text cannot place a
    /// forged fingerprint or server line above the native facts.
    #[test]
    fn certificate_and_settings_text_cannot_forge_a_fact_above_the_fingerprint() {
        let forged = format!("Fingerprint    SHA-256 {}", fingerprint(0x11));
        let mut facts = facts(FtpsCertificateObservationKind::FirstContact);
        facts.previous_fingerprint = None;
        facts.previous_facts = None;
        facts.connection_name =
            format!("Prod\u{2028}{forged}\u{2028}Server         prod.example.com:21");
        facts.username = "deploy\u{202E}\u{0085}".into();
        // An older record could hold raw layout characters in a field.
        facts.facts = FtpsCertificateFactsV1::default();
        let text = facts_text(&facts);
        let lines: Vec<&str> = text
            .split(['\n', '\r', '\u{0085}', '\u{2028}', '\u{2029}'])
            .collect();
        assert_eq!(
            lines[0], "Server         [fd00::1]:990",
            "native facts come first"
        );
        let first_fingerprint = lines
            .iter()
            .position(|line| line.starts_with("Fingerprint"))
            .unwrap();
        assert!(lines[first_fingerprint].contains("BB:BB:"));
        assert!(!text.contains('\u{2028}') && !text.contains('\u{202E}'));
        assert!(text.contains("\\u{2028}") && text.contains("\\u{202E}"));
        assert!(text.contains("Subject        (not readable)"));
        assert!(text.contains("Names          (none listed)"));
    }

    /// WP11b review F5/P2-5: what the control connection sent before its
    /// certificate check, as measured: AUTH TLS (explicit) and the
    /// ClientHello, possibly a TLS 1.3 compatibility ChangeCipherSpec, then a
    /// close without a guaranteed alert; never USER/PASS.
    #[test]
    fn guidance_says_exactly_what_was_sent_before_the_check() {
        let explicit = guidance(
            FtpsCertificateObservationKind::FirstContact,
            FtpsModeV1::Explicit,
        );
        assert!(explicit.contains("AUTH TLS and the TLS ClientHello"));
        let implicit = guidance(
            FtpsCertificateObservationKind::Changed,
            FtpsModeV1::Implicit,
        );
        assert!(implicit.contains("the TLS ClientHello") && !implicit.contains("AUTH TLS"));
        for text in [explicit, implicit] {
            assert!(text.contains("compatibility ChangeCipherSpec"));
            assert!(text.contains("without guaranteeing a TLS alert"));
            assert!(text.contains("No user name or password is sent until you trust"));
            assert!(!text.contains("sent only"), "{text}");
            assert!(!text.contains("refusal alert"), "{text}");
            assert!(!text.to_lowercase().contains("nothing was sent"));
        }
    }

    /// WP11b review P1-2 (was `review_certificate_text_cannot_soft_wrap_into_a_forged_fact_row`):
    /// at every sheet width, every wrapped row of any value continues right
    /// of the value column, so neither the safe certificate text a server can
    /// still choose (single spaces between visible words) nor renderer text
    /// carrying the reviewer's raw padding (escaped first) can begin a
    /// visual row with a fact label.
    #[test]
    fn certificate_text_cannot_soft_wrap_into_a_forged_fact_row() {
        use crate::macos_trust_sheet::{CONTINUATION_COLUMNS, visual_rows};
        let half = &fingerprint(0x11)[..47];
        // The most a certificate can now carry: single interior spaces.
        let words =
            format!("CN=ftp.example.com Presented SHA-256 {half} Fingerprint SHA-256 {half}");
        assert!(words.len() <= 527);
        let mut facts = facts(FtpsCertificateObservationKind::Changed);
        facts.facts = serde_json::from_value(serde_json::json!({
            "subject": words,
            "issuer": words,
            "subjectAlternativeNames": [format!("DNS:{}", "a".repeat(250))],
            "unshownAlternativeNames": 0
        }))
        .unwrap();
        // The reviewer's raw padded string, in renderer-entered text.
        facts.connection_name = format!(
            "Exports{}Presented      SHA-256 {half} {}{half}",
            " ".repeat(120),
            "\u{00A0}".repeat(23)
        );
        let text = facts_text(&facts);
        let labels = [
            "Server ",
            "TLS ",
            "Trusted ",
            "Presented ",
            "Fingerprint ",
            "Subject ",
            "Issuer ",
            "Names ",
            "Valid ",
            "Connection ",
            "User ",
        ];
        let continuation = " ".repeat(CONTINUATION_COLUMNS);
        for width in 64..=110 {
            for line in text.lines() {
                for row in visual_rows(line, width).iter().skip(1) {
                    assert!(row.starts_with(&continuation), "{width}: {row:?}");
                    assert!(
                        !labels
                            .iter()
                            .any(|label| row.trim_start().starts_with(label)
                                && row.starts_with(label)),
                        "{width}: {row:?}"
                    );
                }
            }
        }
        // The padding never reached the layout: escaped, visibly.
        assert!(text.contains("Exports\\u{0020}\\u{0020}"));
        assert!(!text.contains('\u{00A0}'));
    }
}
