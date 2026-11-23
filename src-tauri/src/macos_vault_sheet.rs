//! Native-only master-password input. No secret enters WebView IPC.
use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSModalResponseCancel,
    NSSecureTextField, NSTextField, NSView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use prisena_credential_vault::MAX_PASSWORD_BYTES;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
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

thread_local! {
    static SHEETS: RefCell<HashMap<u64, Retained<NSAlert>>> = RefCell::default();
}
static NEXT_SHEET: AtomicU64 = AtomicU64::new(1);

// Dropping the Job's unlock future also dismisses its native sheet. The flag
// covers cancellation before the queued main-thread presentation begins.
struct SheetGuard<R: Runtime> {
    window: WebviewWindow<R>,
    id: u64,
    canceled: Arc<AtomicBool>,
}
impl<R: Runtime> Drop for SheetGuard<R> {
    fn drop(&mut self) {
        self.canceled.store(true, Ordering::Release);
        let id = self.id;
        let _ = self.window.run_on_main_thread(move || {
            let sheet = SHEETS.with(|sheets| sheets.borrow_mut().remove(&id));
            if let Some(alert) = sheet
                && let Some(parent) = alert.window().sheetParent()
            {
                parent.endSheet_returnCode(&alert.window(), NSModalResponseCancel);
            }
        });
    }
}

pub(crate) async fn present<R: Runtime>(
    window: &WebviewWindow<R>,
    prompt: VaultPrompt,
) -> Result<VaultAnswer, String> {
    let limits = vec![MAX_PASSWORD_BYTES; prompt.fields.len()];
    present_for_owner(window, prompt, limits, || true).await
}

pub(crate) async fn present_for_owner<R: Runtime>(
    window: &WebviewWindow<R>,
    prompt: VaultPrompt,
    limits: Vec<usize>,
    owner_is_live: impl Fn() -> bool + Send + 'static,
) -> Result<VaultAnswer, String> {
    if limits.len() != prompt.fields.len() {
        return Err("vaultSheetUnavailable".to_owned());
    }
    let id = NEXT_SHEET
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .map_err(|_| "vaultSheetUnavailable".to_owned())?;
    let canceled = Arc::new(AtomicBool::new(false));
    let _guard = SheetGuard {
        window: window.clone(),
        id,
        canceled: canceled.clone(),
    };
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let owner_window = window.clone();
    window
        .run_on_main_thread(move || {
            if canceled.load(Ordering::Acquire) {
                return;
            }
            if !owner_is_live() {
                let _ = sender.send(Err("connectionOwnerUnavailable".to_owned()));
                return;
            }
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
                SHEETS.with(|sheets| sheets.borrow_mut().remove(&id));
                let answer = if response == NSAlertFirstButtonReturn {
                    fields
                        .iter()
                        .zip(&limits)
                        .map(|(field, &limit)| read_field(&field.stringValue(), limit))
                        .collect::<Result<Vec<_>, _>>()
                        .map(VaultAnswer::Accepted)
                } else if has_alternative && response == NSAlertSecondButtonReturn {
                    Ok(VaultAnswer::Alternative)
                } else {
                    Ok(VaultAnswer::Canceled)
                };
                for field in &fields {
                    field.setStringValue(&NSString::from_str(""));
                }
                if let Some(sender) = sender.borrow_mut().take() {
                    let _ = sender.send(answer);
                }
            });
            SHEETS.with(|sheets| sheets.borrow_mut().insert(id, alert.clone()));
            alert.beginSheetModalForWindow_completionHandler(owner, Some(&completion));
        })
        .map_err(|_| "vaultSheetUnavailable".to_owned())?;
    receiver
        .await
        .map_err(|_| "vaultSheetUnavailable".to_owned())?
}

pub(crate) fn read_field(value: &NSString, maximum: usize) -> Result<Zeroizing<String>, String> {
    let units = value.len_utf16();
    if units > maximum {
        return Err("vaultInvalidPassword".to_owned());
    }
    let bytes = value.len();
    if bytes > maximum || (bytes == 0 && units != 0) {
        return Err("vaultInvalidPassword".to_owned());
    }
    Ok(Zeroizing::new(value.to_string()))
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_the_native_utf8_bound_before_converting_passwords() {
        let maximum = NSString::from_str(&"é".repeat(MAX_PASSWORD_BYTES / 2));
        assert_eq!(
            read_field(&maximum, MAX_PASSWORD_BYTES).unwrap().len(),
            MAX_PASSWORD_BYTES
        );
        for too_long in [
            "a".repeat(MAX_PASSWORD_BYTES + 1),
            "é".repeat(MAX_PASSWORD_BYTES / 2 + 1),
        ] {
            assert_eq!(
                read_field(&NSString::from_str(&too_long), MAX_PASSWORD_BYTES).unwrap_err(),
                "vaultInvalidPassword"
            );
        }
    }
}
