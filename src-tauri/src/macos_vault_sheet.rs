//! Native-only master-password input. No secret enters WebView IPC.
use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSSecureTextField, NSTextField,
    NSView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::cell::RefCell;
use tauri::{Runtime, WebviewWindow};
use zeroize::Zeroizing;

pub(crate) struct VaultPrompt {
    pub title: &'static str,
    pub message: &'static str,
    pub fields: Vec<&'static str>,
    pub accept: &'static str,
    pub alternative: Option<&'static str>,
}

pub(crate) enum VaultAnswer {
    Accepted(Vec<Zeroizing<String>>),
    Alternative,
    Canceled,
}

pub(crate) async fn present<R: Runtime>(
    window: &WebviewWindow<R>,
    prompt: VaultPrompt,
) -> Result<VaultAnswer, String> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let owner_window = window.clone();
    window
        .run_on_main_thread(move || {
            let Some(main) = MainThreadMarker::new() else {
                let _ = sender.send(Err("vaultSheetUnavailable".to_owned()));
                return;
            };
            let Ok(pointer) = owner_window.ns_window() else {
                let _ = sender.send(Err("vaultSheetUnavailable".to_owned()));
                return;
            };
            if pointer.is_null() {
                let _ = sender.send(Err("vaultSheetUnavailable".to_owned()));
                return;
            }
            // SAFETY: obtained from this live owner WebviewWindow on the main thread.
            let owner = unsafe { &*pointer.cast::<NSWindow>() };
            let alert = NSAlert::new(main);
            alert.setMessageText(&NSString::from_str(prompt.title));
            alert.setInformativeText(&NSString::from_str(prompt.message));
            alert.addButtonWithTitle(&NSString::from_str(prompt.accept));
            if let Some(alternative) = prompt.alternative {
                alert.addButtonWithTitle(&NSString::from_str(alternative));
            }
            alert.addButtonWithTitle(&NSString::from_str("Cancel"));
            let height = prompt.fields.len() as f64 * 36.0;
            let view = NSView::initWithFrame(NSView::alloc(main), rect(0.0, 0.0, 440.0, height));
            let mut fields = Vec::new();
            for (index, text) in prompt.fields.iter().enumerate() {
                let y = height - (index + 1) as f64 * 36.0;
                let label = NSTextField::labelWithString(&NSString::from_str(text), main);
                label.setFrame(rect(0.0, y + 2.0, 150.0, 24.0));
                let field = NSSecureTextField::initWithFrame(
                    NSSecureTextField::alloc(main),
                    rect(155.0, y, 280.0, 26.0),
                );
                field.setPlaceholderString(Some(&NSString::from_str(text)));
                view.addSubview(&label);
                view.addSubview(&field);
                fields.push(field);
            }
            if !fields.is_empty() {
                alert.setAccessoryView(Some(&view));
            }
            alert.layout();
            if let Some(field) = fields.first() {
                alert.window().makeFirstResponder(Some(field));
            }
            let has_alternative = prompt.alternative.is_some();
            let sender = RefCell::new(Some(sender));
            let completion = RcBlock::new(move |response| {
                let answer = if response == NSAlertFirstButtonReturn {
                    VaultAnswer::Accepted(
                        fields
                            .iter()
                            .map(|f| Zeroizing::new(f.stringValue().to_string()))
                            .collect(),
                    )
                } else if has_alternative && response == NSAlertSecondButtonReturn {
                    VaultAnswer::Alternative
                } else {
                    VaultAnswer::Canceled
                };
                for field in &fields {
                    field.setStringValue(&NSString::from_str(""));
                }
                if let Some(sender) = sender.borrow_mut().take() {
                    let _ = sender.send(Ok(answer));
                }
            });
            alert.beginSheetModalForWindow_completionHandler(owner, Some(&completion));
        })
        .map_err(|_| "vaultSheetUnavailable".to_owned())?;
    receiver
        .await
        .map_err(|_| "vaultSheetUnavailable".to_owned())?
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}
