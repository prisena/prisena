//! Owner-Window AppKit credential sheet.
//!
//! The WebView can request this presenter but cannot provide or receive any
//! credential field. AppKit fields are read only inside the completion block,
//! cleared immediately, and moved into the core's zeroizing native type.

use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSModalResponse, NSSecureTextField, NSTextField, NSView,
    NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use prisena_core::connection_registry::{
    NativeCredentialPresentationError, NativeStaticCredential, NativeStaticCredentialPresenter,
    NativeStaticCredentialPromptOutcome,
};
use std::cell::RefCell;
use tauri::{Runtime, WebviewWindow};

const FORM_WIDTH: f64 = 420.0;
const FORM_HEIGHT: f64 = 136.0;
const LABEL_WIDTH: f64 = 112.0;
const FIELD_X: f64 = 120.0;
const FIELD_WIDTH: f64 = 300.0;
const ROW_HEIGHT: f64 = 24.0;

pub(crate) fn native_static_credential_presenter<R: Runtime>(
    owner_window: WebviewWindow<R>,
) -> NativeStaticCredentialPresenter {
    NativeStaticCredentialPresenter::new(move || async move {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let main_thread_window = owner_window.clone();
        owner_window
            .run_on_main_thread(move || {
                let Some(main_thread) = MainThreadMarker::new() else {
                    let _ =
                        sender.send(Err(NativeCredentialPresentationError::PlatformUnavailable));
                    return;
                };
                let Ok(owner_pointer) = main_thread_window.ns_window() else {
                    let _ = sender.send(Err(
                        NativeCredentialPresentationError::OwnerWindowUnavailable,
                    ));
                    return;
                };
                if owner_pointer.is_null() {
                    let _ = sender.send(Err(
                        NativeCredentialPresentationError::OwnerWindowUnavailable,
                    ));
                    return;
                }
                let owner = unsafe { &*owner_pointer.cast::<NSWindow>() };
                present_sheet(owner, main_thread, sender);
            })
            .map_err(|_| NativeCredentialPresentationError::PlatformUnavailable)?;
        receiver
            .await
            .map_err(|_| NativeCredentialPresentationError::PlatformUnavailable)?
    })
}

fn present_sheet(
    owner: &NSWindow,
    main_thread: MainThreadMarker,
    sender: tokio::sync::oneshot::Sender<
        Result<NativeStaticCredentialPromptOutcome, NativeCredentialPresentationError>,
    >,
) {
    let alert = NSAlert::new(main_thread);
    alert.setMessageText(&NSString::from_str("Store S3 credentials"));
    alert.setInformativeText(&NSString::from_str(
        "Credentials are saved in Prisena's credential vault using its selected protection mode. They never enter the Prisena web view.",
    ));
    alert.addButtonWithTitle(&NSString::from_str("Save"));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));

    let accessory = NSView::initWithFrame(
        NSView::alloc(main_thread),
        rectangle(0.0, 0.0, FORM_WIDTH, FORM_HEIGHT),
    );
    let access_label = field_label("Access key ID", 108.0, main_thread);
    let secret_label = field_label("Secret access key", 76.0, main_thread);
    let token_label = field_label("Session token", 44.0, main_thread);
    let expiry_label = field_label("Expires at", 12.0, main_thread);
    let access_key = NSTextField::textFieldWithString(&NSString::from_str(""), main_thread);
    access_key.setFrame(rectangle(FIELD_X, 104.0, FIELD_WIDTH, ROW_HEIGHT));
    access_key.setPlaceholderString(Some(&NSString::from_str("Required")));
    let secret_key = NSSecureTextField::initWithFrame(
        NSSecureTextField::alloc(main_thread),
        rectangle(FIELD_X, 72.0, FIELD_WIDTH, ROW_HEIGHT),
    );
    secret_key.setPlaceholderString(Some(&NSString::from_str("Required")));
    let session_token = NSSecureTextField::initWithFrame(
        NSSecureTextField::alloc(main_thread),
        rectangle(FIELD_X, 40.0, FIELD_WIDTH, ROW_HEIGHT),
    );
    session_token.setPlaceholderString(Some(&NSString::from_str("Optional")));
    let declared_expiry = NSTextField::textFieldWithString(&NSString::from_str(""), main_thread);
    declared_expiry.setFrame(rectangle(FIELD_X, 8.0, FIELD_WIDTH, ROW_HEIGHT));
    declared_expiry.setPlaceholderString(Some(&NSString::from_str(
        "Optional RFC 3339, e.g. 2026-12-31T23:59:59Z",
    )));

    accessory.addSubview(&access_label);
    accessory.addSubview(&secret_label);
    accessory.addSubview(&token_label);
    accessory.addSubview(&expiry_label);
    accessory.addSubview(&access_key);
    accessory.addSubview(&secret_key);
    accessory.addSubview(&session_token);
    accessory.addSubview(&declared_expiry);
    alert.setAccessoryView(Some(&accessory));
    alert.layout();
    let _ = alert.window().makeFirstResponder(Some(&access_key));

    let sender = RefCell::new(Some(sender));
    let completion = RcBlock::new(move |response: NSModalResponse| {
        let outcome = if response == NSAlertFirstButtonReturn {
            let access_key_id = access_key.stringValue().to_string();
            let secret_access_key = secret_key.stringValue().to_string();
            let token = session_token.stringValue().to_string();
            let expiry = declared_expiry.stringValue().to_string();
            clear_fields(&access_key, &secret_key, &session_token, &declared_expiry);
            NativeStaticCredential::new_with_declared_expiry(
                access_key_id,
                secret_access_key,
                (!token.is_empty()).then_some(token),
                (!expiry.trim().is_empty()).then(|| expiry.trim().to_owned()),
            )
            .map(NativeStaticCredentialPromptOutcome::Submitted)
            .map_err(|_| NativeCredentialPresentationError::InvalidInput)
        } else {
            clear_fields(&access_key, &secret_key, &session_token, &declared_expiry);
            Ok(NativeStaticCredentialPromptOutcome::Canceled)
        };
        if let Some(sender) = sender.borrow_mut().take() {
            let _ = sender.send(outcome);
        }
    });
    alert.beginSheetModalForWindow_completionHandler(owner, Some(&completion));
}

fn field_label(
    text: &str,
    y: f64,
    main_thread: MainThreadMarker,
) -> objc2::rc::Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str(text), main_thread);
    label.setFrame(rectangle(0.0, y, LABEL_WIDTH, ROW_HEIGHT));
    label
}

fn clear_fields(
    access_key: &NSTextField,
    secret_key: &NSSecureTextField,
    session_token: &NSSecureTextField,
    declared_expiry: &NSTextField,
) {
    let empty = NSString::from_str("");
    access_key.setStringValue(&empty);
    secret_key.setStringValue(&empty);
    session_token.setStringValue(&empty);
    declared_expiry.setStringValue(&empty);
}

fn rectangle(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}
