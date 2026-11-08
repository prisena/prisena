// Copyright 2020-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

use std::sync::Mutex;

#[cfg(target_os = "macos")]
use objc2::runtime::ProtocolObject;
use objc2::{DeclaredClass, define_class, rc::Retained, runtime::Bool};
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSDraggingDestination, NSEvent};
use objc2_foundation::{NSObjectProtocol, NSUUID};

#[cfg(target_os = "ios")]
use crate::wkwebview::ios::WKWebView::WKWebView;
#[cfg(target_os = "macos")]
use crate::{
  DragDropEvent,
  wkwebview::{drag_drop, synthetic_mouse_events},
};
#[cfg(target_os = "ios")]
use objc2_ui_kit::UIEvent as NSEvent;
#[cfg(target_os = "macos")]
use objc2_web_kit::WKWebView;

/// SAME task registry, with a source-local exact allocation type. There is
/// no native side map/index/list and no stdnode layout estimate.
#[derive(Default)]
pub(crate) struct CustomTaskRegistry {
  head: Option<Box<CustomTaskEntry>>,
}
struct CustomTaskEntry {
  key: usize,
  uuid: Retained<NSUUID>,
  next: Option<Box<CustomTaskEntry>>,
}
impl CustomTaskRegistry {
  fn insert(&mut self, key: usize, uuid: Retained<NSUUID>) {
    let next = self.head.take();
    let node = Box::new(CustomTaskEntry { key, uuid, next });
    self.head = Some(node);
  }
  fn remove(&mut self, key: usize) {
    let mut link = &mut self.head;
    loop {
      if link.as_ref().is_none_or(|node| node.key == key) {
        break;
      }
      link = &mut link.as_mut().expect("checked actual node").next;
    }
    if let Some(node) = link.take() {
      let mut node = *node;
      *link = node.next.take();
      drop(node);
    }
  }
  fn get(&self, key: usize) -> Option<&Retained<NSUUID>> {
    let mut next = self.head.as_deref();
    while let Some(node) = next {
      if node.key == key {
        return Some(&node.uuid);
      }
      next = node.next.as_deref();
    }
    None
  }
}
impl Drop for CustomTaskRegistry {
  fn drop(&mut self) {
    while let Some(node) = self.head.take() {
      let mut node = *node;
      self.head = node.next.take();
      drop(node);
    }
  }
}

pub struct WryWebViewIvars {
  pub(crate) is_child: bool,
  #[cfg(target_os = "macos")]
  pub(crate) drag_drop_handler: Box<dyn Fn(DragDropEvent) -> bool>,
  #[cfg(target_os = "macos")]
  pub(crate) accept_first_mouse: objc2::runtime::Bool,
  #[cfg(target_os = "ios")]
  pub(crate) input_accessory_view_builder: Option<Box<crate::InputAccessoryViewBuilder>>,
  pub(crate) custom_protocol_task_ids: Mutex<CustomTaskRegistry>,
}

define_class!(
  #[unsafe(super(WKWebView))]
  #[ivars = WryWebViewIvars]
  pub struct WryWebView;

  /// Overridden NSView methods.
  impl WryWebView {
    #[unsafe(method(performKeyEquivalent:))]
    fn perform_key_equivalent(&self, event: &NSEvent) -> Bool {
      // This is a temporary workaround for https://github.com/tauri-apps/tauri/issues/9426
      // FIXME: When the webview is a child webview, performKeyEquivalent always return YES
      // and stop propagating the event to the window, hence the menu shortcut won't be
      // triggered. However, overriding this method also means the cmd+key event won't be
      // handled in webview, which means the key cannot be listened by JavaScript.
      if self.ivars().is_child {
        Bool::NO
      } else {
        unsafe { objc2::msg_send![super(self), performKeyEquivalent: event] }
      }
    }

    #[cfg(target_os = "macos")]
    #[unsafe(method(acceptsFirstMouse:))]
    fn accept_first_mouse(&self, _event: &NSEvent) -> Bool {
      self.ivars().accept_first_mouse
    }

    #[cfg(target_os = "ios")]
    #[unsafe(method_id(inputAccessoryView))]
    fn input_accessory_view(&self) -> Option<Retained<objc2_ui_kit::UIView>> {
      if let Some(builder) = &self.ivars().input_accessory_view_builder {
        builder(self)
      } else {
        unsafe { objc2::msg_send![super(self), inputAccessoryView] }
      }
    }
  }
  unsafe impl NSObjectProtocol for WryWebView {}

  // Drag & Drop
  #[cfg(target_os = "macos")]
  unsafe impl NSDraggingDestination for WryWebView {
    #[unsafe(method(draggingEntered:))]
    fn dragging_entered(
      &self,
      drag_info: &ProtocolObject<dyn objc2_app_kit::NSDraggingInfo>,
    ) -> objc2_app_kit::NSDragOperation {
      drag_drop::dragging_entered(self, drag_info)
    }

    #[unsafe(method(draggingUpdated:))]
    fn dragging_updated(
      &self,
      drag_info: &ProtocolObject<dyn objc2_app_kit::NSDraggingInfo>,
    ) -> objc2_app_kit::NSDragOperation {
      drag_drop::dragging_updated(self, drag_info)
    }

    #[unsafe(method(performDragOperation:))]
    fn perform_drag_operation(
      &self,
      drag_info: &ProtocolObject<dyn objc2_app_kit::NSDraggingInfo>,
    ) -> Bool {
      drag_drop::perform_drag_operation(self, drag_info)
    }

    #[unsafe(method(draggingExited:))]
    fn dragging_exited(&self, drag_info: &ProtocolObject<dyn objc2_app_kit::NSDraggingInfo>) {
      drag_drop::dragging_exited(self, drag_info)
    }
  }

  // Synthetic mouse events
  #[cfg(target_os = "macos")]
  impl WryWebView {
    #[unsafe(method(otherMouseDown:))]
    fn other_mouse_down(&self, event: &NSEvent) {
      synthetic_mouse_events::other_mouse_down(self, event)
    }

    #[unsafe(method(otherMouseUp:))]
    fn other_mouse_up(&self, event: &NSEvent) {
      synthetic_mouse_events::other_mouse_up(self, event)
    }
  }
);

// Custom Protocol Task Checker
impl WryWebView {
  #[cfg(target_os = "macos")]
  pub(crate) fn custom_task_entry_layout() -> std::alloc::Layout {
    std::alloc::Layout::new::<CustomTaskEntry>()
  }
  pub(crate) fn add_custom_task_key(&self, task_id: usize) -> Retained<NSUUID> {
    let task_uuid = NSUUID::new();
    let mut tasks = self.ivars().custom_protocol_task_ids.lock().unwrap();
    tasks.remove(task_id);
    tasks.insert(task_id, task_uuid.clone());
    task_uuid
  }
  pub(crate) fn remove_custom_task_key(&self, task_id: usize) {
    self
      .ivars()
      .custom_protocol_task_ids
      .lock()
      .unwrap()
      .remove(task_id);
  }
  pub(crate) fn get_custom_task_uuid(&self, task_id: usize) -> Option<Retained<NSUUID>> {
    self
      .ivars()
      .custom_protocol_task_ids
      .lock()
      .unwrap()
      .get(task_id)
      .cloned()
  }
}

#[cfg(test)]
mod custom_task_registry_tests {
  use super::*;
  #[test]
  fn same_registry_preserves_uuid_replacement_and_remove_semantics() {
    let mut tasks = CustomTaskRegistry::default();
    let first = NSUUID::new();
    let second = NSUUID::new();
    tasks.insert(1, first.clone());
    tasks.insert(2, second.clone());
    assert_eq!(tasks.get(1), Some(&first));
    assert_eq!(tasks.get(2), Some(&second));
    tasks.remove(1);
    tasks.insert(1, second.clone());
    assert_eq!(tasks.get(1), Some(&second));
    tasks.remove(2);
    assert!(tasks.get(2).is_none());
    tasks.remove(1);
    assert!(tasks.head.is_none());
  }
}
