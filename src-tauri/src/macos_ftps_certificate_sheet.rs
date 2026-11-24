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
use prisena_core::connection_registry::FtpsCertificateObservationKind;
use prisena_core::ftps_certificate::FtpsCertificateReview;
use prisena_core::workspace_root::{FtpsCertificateFactsV1, FtpsModeV1, escape_for_native_display};
use std::cell::RefCell;
use tauri::{Runtime, WebviewWindow};

const FACTS_WIDTH: f64 = 560.0;
/// Room for the fixed fact rows, both certificates' fields and the settings
/// section at 11 pt monospaced; more scrolls behind a visible scroller.
const FACTS_HEIGHT: f64 = 240.0;

/// Ok(true) only when the user explicitly chose to trust the shown certificate.
pub(crate) async fn confirm_certificate<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    facts: FtpsCertificateReview,
    owner_is_live: impl FnOnce() -> bool + Send + 'static,
) -> Result<bool, &'static str> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let main_thread_window = owner_window.clone();
    owner_window
        .run_on_main_thread(move || {
            if !owner_is_live() {
                let _ = sender.send(Err("connectionOwnerUnavailable"));
                return;
            }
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
    facts: &FtpsCertificateReview,
    sender: tokio::sync::oneshot::Sender<Result<bool, &'static str>>,
) {
    let changed = facts.observed.kind == FtpsCertificateObservationKind::Changed;
    let alert = NSAlert::new(main_thread);
    alert.setAlertStyle(if changed {
        NSAlertStyle::Critical
    } else {
        NSAlertStyle::Warning
    });
    alert.setMessageText(&NSString::from_str(title(facts.observed.kind)));
    alert.setInformativeText(&NSString::from_str(&guidance(
        facts.observed.kind,
        facts.observed.mode,
    )));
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
    let _ = alert.window().makeFirstResponder(Some(&cancel));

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
            "Prisena stopped connecting. The server presented a different certificate than the one you trusted. A renewal looks like this, and so does an interception. Compare the presented SHA-256 fingerprint with one the server's administrator gives you through another channel before you replace the trusted certificate. The names and dates are shown for comparison. The trust check uses the exact certificate fingerprint."
        }
        FtpsCertificateObservationKind::FirstContact => {
            "Prisena trusts no certificate for this server until you confirm one. Compare the SHA-256 fingerprint with one the server's administrator gives you through another channel (for example from openssl x509 -noout -fingerprint -sha256 on the server's certificate). Prisena trusts this exact certificate: its names and validity dates are shown but not checked, and a renewed certificate must be confirmed again."
        }
    };
    format!("{lead} {}", sent_before_check(mode))
}

/// `host:port`, with an IPv6 literal bracketed.
fn endpoint(facts: &FtpsCertificateReview) -> String {
    if facts.observed.host.contains(':') {
        format!("[{}]:{}", facts.observed.host, facts.observed.port)
    } else {
        format!("{}:{}", facts.observed.host, facts.observed.port)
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
fn facts_text(facts: &FtpsCertificateReview) -> String {
    let mut text = format!(
        "Server         {}\nTLS            {}\n",
        endpoint(facts),
        mode_label(facts.observed.mode)
    );
    let changed = facts.observed.kind == FtpsCertificateObservationKind::Changed;
    if changed && let Some(previous) = &facts.trusted {
        text.push_str(&fingerprint_rows("Trusted", previous.fingerprint()));
        text.push_str(&fingerprint_rows("Presented", &facts.observed.fingerprint));
    } else {
        text.push_str(&fingerprint_rows(
            "Fingerprint",
            &facts.observed.fingerprint,
        ));
    }
    text.push('\n');
    text.push_str(&certificate_fields(
        "Presented certificate (its own fields, chosen by the server):",
        &facts.observed.facts,
    ));
    if changed && let Some(previous) = &facts.trusted {
        text.push('\n');
        text.push_str(&certificate_fields(
            "Trusted certificate (as recorded when you confirmed it):",
            previous.facts(),
        ));
    }
    text.push_str(&format!(
        "\nFrom this Connection's settings (not verified):\nConnection     {}\nUser           {}\n",
        escape_for_native_display(&facts.connection_name),
        escape_for_native_display(&facts.username)
    ));
    text
}
