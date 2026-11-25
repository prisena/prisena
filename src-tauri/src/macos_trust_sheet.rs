//! The facts view and keys shared by the SFTP host-key and FTPS certificate
//! sheets (WP11b review P1-2 and the Escape finding).
//!
//! Facts are fixed `label: value` rows of 11 pt monospaced text: labels fill
//! columns 0–14, values start at column 15 ([`LABEL_COLUMNS`]). A value that
//! does not fit wraps, and every wrapped row starts at column 17
//! ([`CONTINUATION_COLUMNS`]) through the text view's hanging indent: no
//! continuation can begin where a label begins, nor where a value begins, so
//! text a server or the renderer chose cannot lay itself out as another fact
//! row. The text itself is escaped first (`escape_for_native_display`, and
//! server certificate text is already printable ASCII), so no line break,
//! padding run or invisible character reaches the layout either.
//!
//! Cancel is the default button. A sheet-scoped key handler delivers Return
//! to Cancel even when the selectable facts have focus. A zero-size button
//! in the accessory view handles Escape.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAlert, NSAlertSecondButtonReturn, NSAutoresizingMaskOptions, NSButton, NSEvent, NSEventMask,
    NSEventModifierFlags, NSFont, NSFontWeightRegular, NSModalResponse, NSMutableParagraphStyle,
    NSScrollView, NSTextView, NSView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::cell::RefCell;
use std::ptr::{NonNull, null_mut};
use tokio::sync::oneshot;

/// Labels are padded to this many columns; values start here.
pub(crate) const LABEL_COLUMNS: usize = 15;
/// Every wrapped row of a value starts here: right of the value column, so
/// it reads as a continuation and can never pass for a label or a value.
pub(crate) const CONTINUATION_COLUMNS: usize = LABEL_COLUMNS + 2;

fn rect(width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height))
}

pub(crate) fn present_confirmation(
    alert: &NSAlert,
    owner: &NSWindow,
    trust_title: &str,
    facts: &str,
    facts_size: NSSize,
    sender: oneshot::Sender<Result<bool, &'static str>>,
    unavailable: &'static str,
) {
    // NSAlert routes Return to the first button. Keep the button order and
    // response handling together so only the second button can grant trust.
    let cancel = alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    cancel.setKeyEquivalent(&NSString::from_str("\r"));
    let trust = alert.addButtonWithTitle(&NSString::from_str(trust_title));
    trust.setKeyEquivalent(&NSString::from_str(""));
    let Some(accessory) = facts_accessory(
        alert.mtm(),
        facts,
        facts_size.width,
        facts_size.height,
        &cancel,
    ) else {
        let _ = sender.send(Err(unavailable));
        return;
    };
    alert.setAccessoryView(Some(&accessory));
    alert.layout();

    let sheet = alert.window();
    let return_key = RcBlock::new(move |event: NonNull<NSEvent>| {
        // SAFETY: AppKit passes a live event for the duration of this call.
        let key = unsafe { event.as_ref() };
        let modifiers = NSEventModifierFlags::Shift
            | NSEventModifierFlags::Control
            | NSEventModifierFlags::Option
            | NSEventModifierFlags::Command;
        // Handle Return before the selectable text view consumes it.
        // Leave events for other windows and inactive sheets alone.
        if sheet.isKeyWindow()
            && key.windowNumber() == sheet.windowNumber()
            && !key.modifierFlags().intersects(modifiers)
            && key.characters().is_some_and(|characters| {
                characters.length() == 1 && characters.characterAtIndex(0) == u16::from(b'\r')
            })
        {
            // SAFETY: NSButton accepts a nil sender for performClick:.
            unsafe { cancel.performClick(None) };
            null_mut()
        } else {
            event.as_ptr()
        }
    });
    // SAFETY: the callback returns the input event or nil and is registered
    // only for key-down events.
    let monitor = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &return_key)
    };
    let Some(monitor) = monitor else {
        let _ = sender.send(Err(unavailable));
        return;
    };
    let sender = RefCell::new(Some(sender));
    let monitor = RefCell::new(Some(monitor));
    let completion = RcBlock::new(move |response: NSModalResponse| {
        let installed = monitor.borrow_mut().take();
        if let Some(installed) = installed {
            // SAFETY: this is the token returned by AppKit for this sheet.
            unsafe { NSEvent::removeMonitor(&installed) };
        }
        if let Some(sender) = sender.borrow_mut().take() {
            let _ = sender.send(Ok(response == NSAlertSecondButtonReturn));
        }
    });
    alert.beginSheetModalForWindow_completionHandler(owner, Some(&completion));
}

/// The selectable, always-scrollable monospaced facts with the hanging
/// indent, plus the zero-size Escape button that clicks `cancel`.
fn facts_accessory(
    main_thread: MainThreadMarker,
    facts: &str,
    width: f64,
    height: f64,
    cancel: &NSButton,
) -> Option<Retained<NSView>> {
    let accessory = NSView::initWithFrame(NSView::alloc(main_thread), rect(width, height));
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(main_thread), rect(width, height));
    scroll.setHasVerticalScroller(true);
    // A visible scroller tells more text follows; the facts are on top.
    scroll.setAutohidesScrollers(false);
    let content_width = scroll.contentSize().width;
    let text =
        NSTextView::initWithFrame(NSTextView::alloc(main_thread), rect(content_width, height));
    text.setEditable(false);
    text.setSelectable(true);
    text.setRichText(false);
    text.setImportsGraphics(false);
    text.setAutomaticLinkDetectionEnabled(false);
    text.setDrawsBackground(false);
    text.setHorizontallyResizable(false);
    text.setVerticallyResizable(true);
    text.setMinSize(NSSize::new(0.0, height));
    text.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
    text.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    // SAFETY: the freshly initialized retained text view remains alive here;
    // its default container is retained locally throughout this configuration.
    let container = unsafe { text.textContainer() }?;
    container.setContainerSize(NSSize::new(content_width, f64::MAX));
    container.setWidthTracksTextView(true);
    // SAFETY: a system font constant read on the main thread.
    let font = NSFont::monospacedSystemFontOfSize_weight(11.0, unsafe { NSFontWeightRegular });
    // A monospaced font's maximum advancement is its one glyph advance.
    let column = font.maximumAdvancement().width;
    let style = NSMutableParagraphStyle::new();
    style.setHeadIndent(column * CONTINUATION_COLUMNS as f64);
    text.setFont(Some(&font));
    // Set before the string, so the plain text view lays all of it out with
    // the hanging indent (the WP11b AppKit probe checks exactly this order).
    text.setDefaultParagraphStyle(Some(&style));
    text.setString(&NSString::from_str(facts));
    scroll.setDocumentView(Some(&text));
    accessory.addSubview(&scroll);

    let escape = NSButton::initWithFrame(NSButton::alloc(main_thread), rect(0.0, 0.0));
    escape.setBordered(false);
    escape.setTitle(&NSString::from_str(""));
    escape.setKeyEquivalent(&NSString::from_str("\u{1b}"));
    // SAFETY: the Cancel button outlives this sheet's accessory view (both
    // belong to the same retained alert), and performClick: is its own
    // NSControl action taking the sender.
    unsafe {
        escape.setTarget(Some(cancel as &AnyObject));
        escape.setAction(Some(sel!(performClick:)));
    }
    accessory.addSubview(&escape);
    Some(accessory)
}

/// The visual rows of one logical facts line at `width` columns, the way a
/// wrapping text view with this hanging indent lays it out: a row breaks
/// before a word that would overflow (the spaces before it stay at the end of
/// the row), a word longer than a row is cut, and every row after the first
/// starts at [`CONTINUATION_COLUMNS`]. The indent is part of each returned row.
#[cfg(test)]
pub(crate) fn visual_rows(line: &str, width: usize) -> Vec<String> {
    let indent = " ".repeat(CONTINUATION_COLUMNS);
    let mut rows = Vec::new();
    let mut row = String::new();
    let mut rest = line;
    let room = |rows: &Vec<String>| {
        if rows.is_empty() {
            width
        } else {
            width - CONTINUATION_COLUMNS
        }
    };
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
        if !row.is_empty() && used + gap.chars().count() + word.chars().count() > room(&rows) {
            rows.push(row.trim_end_matches(' ').to_owned());
            row = String::new();
        } else {
            row.push_str(gap);
        }
        let mut word = word.to_owned();
        while word.chars().count() > room(&rows) - row.chars().count() {
            let take = room(&rows) - row.chars().count();
            if take == 0 {
                rows.push(row.trim_end_matches(' ').to_owned());
                row = String::new();
                continue;
            }
            let cut: String = word.chars().take(take).collect();
            word = word.chars().skip(take).collect();
            row.push_str(&cut);
            rows.push(std::mem::take(&mut row));
        }
        row.push_str(&word);
    }
    // Trailing spaces hang past the margin; they never start a row.
    rows.push(row.trim_end_matches(' ').to_owned());
    rows.into_iter()
        .enumerate()
        .map(|(index, row)| {
            if index == 0 {
                row
            } else {
                format!("{indent}{row}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuation_rows_start_right_of_the_value_column() {
        let line = format!("Subject        {}", "word ".repeat(60));
        for width in 40..=110 {
            let rows = visual_rows(&line, width);
            assert!(rows.len() > 1);
            for row in &rows[1..] {
                assert!(
                    row.starts_with(&" ".repeat(CONTINUATION_COLUMNS)),
                    "{width}: {row:?}"
                );
                assert!(row.chars().count() <= width, "{width}: {row:?}");
            }
            assert!(rows[0].starts_with("Subject"));
        }
        // A word longer than a row is cut, never lost.
        let long = format!("Subject        {}", "x".repeat(300));
        let rows = visual_rows(&long, 80);
        let kept: usize = rows.iter().map(|row| row.trim_start().len()).sum::<usize>();
        assert_eq!(kept, "Subject".len() + 300);
    }
}
