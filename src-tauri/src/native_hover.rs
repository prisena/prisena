//! Display-only hover readings above the invoking Window, including outside
//! its WebView. Panels never activate, accept input or acquire source authority.

use prisena_core::host_api::NativeHoverRequest;
use tauri::{AppHandle, Runtime, WebviewWindow, WindowEvent};

#[tauri::command]
pub(crate) async fn update_native_hover<R: Runtime>(
    window: WebviewWindow<R>,
    request: NativeHoverRequest,
) -> Result<(), String> {
    request.validate().map_err(str::to_owned)?;
    #[cfg(target_os = "macos")]
    {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let owner = window.clone();
        window
            .run_on_main_thread(move || {
                let result = macos::update(&owner, request);
                let _ = sender.send(result);
            })
            .map_err(|error| format!("Cannot present the hover reading: {error}"))?;
        receiver
            .await
            .map_err(|_| "The hover Window closed".to_owned())?
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, request);
        Err("Native hover readings require macOS".to_owned())
    }
}

pub(crate) fn observe_window_event<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
    event: &WindowEvent,
) {
    if matches!(event, WindowEvent::Focused(false) | WindowEvent::Destroyed) {
        let label = label.to_owned();
        let _ = app.run_on_main_thread(move || {
            #[cfg(target_os = "macos")]
            macos::dismiss(&label);
            #[cfg(not(target_os = "macos"))]
            let _ = label;
        });
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained};
    use objc2_app_kit::{
        NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
        NSBackingStoreType, NSBox, NSBoxType, NSColor, NSFont, NSFontWeightRegular,
        NSFontWeightSemibold, NSLineBreakMode, NSPanel, NSTextAlignment, NSTextField,
        NSTitlePosition, NSView, NSWindow, NSWindowCollectionBehavior, NSWindowOrderingMode,
        NSWindowStyleMask,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
    use prisena_core::host_api::{NativeHoverAppearance, NativeHoverRequest, NativeHoverTip};
    use std::{cell::RefCell, collections::HashMap};
    use tauri::{Runtime, WebviewWindow};

    const WIDTH: f64 = 300.0;
    const ROW: f64 = 18.0;

    struct HoverPanel {
        panel: Retained<NSPanel>,
        tip: NativeHoverTip,
    }

    thread_local! {
        // Main-thread only, exactly one panel per live owner. Dismissal removes
        // its child relationship and retained contents, including on destruction.
        static PANELS: RefCell<HashMap<String, HoverPanel>> = RefCell::new(HashMap::new());
    }

    pub(super) fn dismiss(label: &str) {
        if MainThreadMarker::new().is_none() {
            return;
        }
        PANELS.with(|panels| {
            if let Some(entry) = panels.borrow_mut().remove(label) {
                entry.panel.orderOut(None);
                if let Some(parent) = entry.panel.parentWindow() {
                    parent.removeChildWindow(&entry.panel);
                }
            }
        });
    }

    pub(super) fn update<R: Runtime>(
        window: &WebviewWindow<R>,
        request: NativeHoverRequest,
    ) -> Result<(), String> {
        let NativeHoverRequest::Show { tip } = request else {
            dismiss(window.label());
            return Ok(());
        };
        let main = MainThreadMarker::new().ok_or("Hover presentation requires the main thread")?;
        let pointer = window.ns_window().map_err(|error| error.to_string())?;
        if pointer.is_null() {
            return Err("The hover owner Window is unavailable".to_owned());
        }
        // Tauri keeps this owner alive during the main-thread callback.
        let owner = unsafe { &*pointer.cast::<NSWindow>() };
        if !owner.isKeyWindow() {
            dismiss(window.label());
            return Ok(());
        }
        let content = owner
            .contentView()
            .ok_or("The hover owner's content view is unavailable")?;
        let content_size = content.frame().size;
        if tip.anchor.x > content_size.width || tip.anchor.y > content_size.height {
            return Err("The hover anchor is outside the invoking WebView".to_owned());
        }
        let screen = owner
            .screen()
            .ok_or("The hover owner's screen is unavailable")?;
        let visible = screen.visibleFrame();
        let owner_frame = owner.frame();
        let anchor = NSPoint::new(
            owner_frame.origin.x + tip.anchor.x,
            owner_frame.origin.y + owner_frame.size.height
                - crate::editor_window_presentation::document_top_offset(owner)
                - tip.anchor.y,
        );
        let height = 54.0 + ROW * tip.lines.len() as f64;
        let origin = panel_origin(anchor, NSSize::new(WIDTH, height), visible);
        PANELS.with(|panels| {
            let mut panels = panels.borrow_mut();
            let entry = panels.entry(window.label().to_owned()).or_insert_with(|| {
                let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
                    NSPanel::alloc(main),
                    rect(0.0, 0.0, WIDTH, height),
                    NSWindowStyleMask::NonactivatingPanel,
                    NSBackingStoreType::Buffered,
                    false,
                );
                panel.setBecomesKeyOnlyIfNeeded(true);
                panel.setIgnoresMouseEvents(true);
                panel.setHidesOnDeactivate(true);
                panel.setOpaque(false);
                panel.setBackgroundColor(Some(&NSColor::clearColor()));
                panel.setHasShadow(true);
                panel.setCollectionBehavior(
                    NSWindowCollectionBehavior::Transient
                        | NSWindowCollectionBehavior::IgnoresCycle
                        | NSWindowCollectionBehavior::FullScreenAuxiliary,
                );
                // A real child Window, above this owner only, not a global overlay.
                unsafe { owner.addChildWindow_ordered(&panel, NSWindowOrderingMode::Above) };
                draw(&panel, &tip, height, main);
                HoverPanel {
                    panel,
                    tip: tip.clone(),
                }
            });
            // Pointer movement changes only the panel's origin, never its text.
            if entry.tip.kind != tip.kind
                || entry.tip.label != tip.label
                || entry.tip.lines != tip.lines
                || entry.tip.appearance != tip.appearance
            {
                entry.panel.setContentSize(NSSize::new(WIDTH, height));
                draw(&entry.panel, &tip, height, main);
            }
            entry.tip = tip;
            entry.panel.setFrameOrigin(origin);
            entry.panel.orderFront(None);
        });
        Ok(())
    }

    fn draw(panel: &NSPanel, tip: &NativeHoverTip, height: f64, main: MainThreadMarker) {
        let name = unsafe {
            match tip.appearance {
                NativeHoverAppearance::Light => NSAppearanceNameAqua,
                NativeHoverAppearance::Dark => NSAppearanceNameDarkAqua,
            }
        };
        panel.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
        let box_view = NSBox::initWithFrame(NSBox::alloc(main), rect(0.0, 0.0, WIDTH, height));
        box_view.setBoxType(NSBoxType::Custom);
        box_view.setTitlePosition(NSTitlePosition::NoTitle);
        box_view.setContentViewMargins(NSSize::new(0.0, 0.0));
        box_view.setCornerRadius(6.0);
        box_view.setBorderWidth(1.0);
        box_view.setBorderColor(&NSColor::separatorColor());
        box_view.setFillColor(&NSColor::windowBackgroundColor());
        let content = NSView::initWithFrame(NSView::alloc(main), rect(0.0, 0.0, WIDTH, height));
        label(
            &content,
            &tip.kind,
            rect(11.0, height - 24.0, WIDTH - 22.0, ROW),
            false,
            false,
            main,
        );
        label(
            &content,
            &tip.label,
            rect(11.0, height - 44.0, WIDTH - 22.0, ROW),
            true,
            false,
            main,
        );
        for (index, line) in tip.lines.iter().enumerate() {
            let y = height - 64.0 - index as f64 * ROW;
            label(
                &content,
                &line.term,
                rect(11.0, y, 172.0, ROW),
                false,
                false,
                main,
            );
            label(
                &content,
                &line.value,
                rect(185.0, y, WIDTH - 196.0, ROW),
                false,
                true,
                main,
            );
        }
        box_view.setContentView(Some(&content));
        panel.setContentView(Some(&box_view));
    }

    fn label(
        content: &NSView,
        text: &str,
        frame: NSRect,
        strong: bool,
        end: bool,
        main: MainThreadMarker,
    ) {
        let field = NSTextField::labelWithString(&NSString::from_str(text), main);
        field.setFrame(frame);
        let font = if strong {
            NSFont::monospacedSystemFontOfSize_weight(12.0, unsafe { NSFontWeightSemibold })
        } else {
            NSFont::systemFontOfSize_weight(11.0, unsafe { NSFontWeightRegular })
        };
        field.setFont(Some(&font));
        let color = if strong || end {
            NSColor::labelColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        field.setTextColor(Some(&color));
        field.setUsesSingleLineMode(true);
        field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        if end {
            field.setAlignment(NSTextAlignment::Right);
        }
        content.addSubview(&field);
    }

    fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
    }

    /// The screen bounds constrain the panel; the owner Window's bounds do not.
    fn panel_origin(anchor: NSPoint, size: NSSize, screen: NSRect) -> NSPoint {
        let left = screen.origin.x + 8.0;
        let bottom = screen.origin.y + 8.0;
        let right = (screen.origin.x + screen.size.width - size.width - 8.0).max(left);
        let top = (screen.origin.y + screen.size.height - size.height - 8.0).max(bottom);
        let desired_x = if anchor.x + 14.0 + size.width > screen.origin.x + screen.size.width - 8.0
        {
            anchor.x - size.width - 14.0
        } else {
            anchor.x + 14.0
        };
        let desired_y = if anchor.y - size.height - 16.0 < bottom {
            anchor.y + 16.0
        } else {
            anchor.y - size.height - 16.0
        };
        NSPoint::new(desired_x.clamp(left, right), desired_y.clamp(bottom, top))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn hover_can_extend_beyond_owner_and_flips_at_screen_edges() {
            let screen = rect(-1920.0, 0.0, 1920.0, 1080.0);
            let size = NSSize::new(300.0, 150.0);
            // A point near an owner Window's right edge has room on the screen.
            assert_eq!(
                panel_origin(NSPoint::new(-800.0, 700.0), size, screen),
                NSPoint::new(-786.0, 534.0)
            );
            let edge = panel_origin(NSPoint::new(-20.0, 20.0), size, screen);
            assert_eq!(edge, NSPoint::new(-334.0, 36.0));
        }
    }
}
