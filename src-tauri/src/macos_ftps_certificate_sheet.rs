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
//! bidi or format character can forge or reorder a fact (the WP10b review
//! rule). The sheet never defaults to trusting: Return cancels, and trusting
//! needs an explicit click on its button.

use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSAutoresizingMaskOptions, NSFont,
    NSFontWeightRegular, NSModalResponse, NSScrollView, NSTextView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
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
        let _ = sender.send(Err("ftpsCertificateSheetUnavailable"));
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

fn title(kind: FtpsCertificateObservationKind) -> &'static str {
    match kind {
        FtpsCertificateObservationKind::Changed => "The FTPS server's certificate changed",
        FtpsCertificateObservationKind::FirstContact => "Trust this FTPS server's certificate?",
    }
}

/// What was sent before the certificate check, in the configured mode: the
/// password and user name are not among it (the WP10b review rule).
fn sent_before_check(mode: FtpsModeV1) -> &'static str {
    match mode {
        FtpsModeV1::Explicit => {
            "To see this certificate, Prisena sent only AUTH TLS and the TLS ClientHello; no user name or password is sent until you decide."
        }
        FtpsModeV1::Implicit => {
            "To see this certificate, Prisena sent only the TLS ClientHello; no user name or password is sent until you decide."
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
    format!("{label:<15}SHA-256 {first}\n{:<15}        {second}\n", "")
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

fn rect(width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height))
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
        assert!(implicit.contains("only the TLS ClientHello") && !implicit.contains("AUTH TLS"));
        for text in [explicit, implicit] {
            assert!(text.contains("no user name or password is sent"));
            assert!(!text.to_lowercase().contains("nothing was sent"));
        }
    }

    /// Greedy visual rows of one logical line at `width` columns, the way a
    /// wrapping NSTextView lays it out: a row breaks before a word that would
    /// overflow, and the run of spaces before that word hangs at the end of
    /// the row (it never starts the next one). A word longer than a row is
    /// cut at the row width.
    fn review_visual_rows(line: &str, width: usize) -> Vec<String> {
        let mut rows = Vec::new();
        let mut row = String::new();
        let mut rest = line;
        while !rest.is_empty() {
            let spaces = rest.len() - rest.trim_start_matches(' ').len();
            let (gap, after) = rest.split_at(spaces);
            let word_end = after.find(' ').unwrap_or(after.len());
            let (word, tail) = after.split_at(word_end);
            rest = tail;
            if word.is_empty() {
                row.push_str(gap);
                continue;
            }
            let used = row.trim_end_matches(' ').chars().count();
            if !row.is_empty() && used + gap.chars().count() + word.chars().count() > width {
                rows.push(row.trim_end_matches(' ').to_owned());
                row = String::new();
            } else {
                row.push_str(gap);
            }
            let mut word = word.to_owned();
            while word.chars().count() > width {
                let cut: String = word.chars().take(width).collect();
                word = word.chars().skip(width).collect();
                rows.push(cut);
            }
            row.push_str(&word);
        }
        rows.push(row);
        rows
    }

    /// review_ (WP11b review, finding: server text forges fact rows): the
    /// facts are 11 pt monospaced text in a 560 pt wrapping text view (about
    /// 80 columns). Plain spaces are neither refused nor escaped, so a
    /// certificate subject padded past the end of its row wraps onto a new
    /// visual row that starts with a fact label of Prisena's own rows, here a
    /// second "Presented      SHA-256" fingerprint row below the real one.
    #[test]
    fn review_certificate_text_cannot_soft_wrap_into_a_forged_fact_row() {
        let forged = format!("Presented      SHA-256 {}", &fingerprint(0x11)[..47]);
        let subject = format!("CN=ftp.example.com{}{forged}", " ".repeat(120));
        assert!(subject.len() <= 527, "within the record's subject bound");
        let mut facts = facts(FtpsCertificateObservationKind::Changed);
        facts.facts = certificate(&subject);
        let text = facts_text(&facts);
        let labels = ["Server ", "TLS ", "Trusted ", "Presented ", "Fingerprint "];
        let mut forged_rows = Vec::new();
        for width in 64..=110 {
            for line in text.lines() {
                for (index, row) in review_visual_rows(line, width).iter().enumerate() {
                    if index > 0 && labels.iter().any(|label| row.starts_with(label)) {
                        forged_rows.push((width, row.clone()));
                    }
                }
            }
        }
        eprintln!(
            "review: {} forged visual rows across widths 64..=110; e.g. {:?}",
            forged_rows.len(),
            forged_rows.first()
        );
        assert!(
            forged_rows.is_empty(),
            "server-chosen text wraps into a row that starts like a native fact: {:?}",
            forged_rows.first()
        );
    }
}
