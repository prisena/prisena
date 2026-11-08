// Copyright 2020-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

use std::{ffi::CStr, panic::AssertUnwindSafe};

use http::Request;
use objc2::{
    DeclaredClass, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, ProtocolObject},
};
use objc2_foundation::{MainThreadMarker, NSObjectProtocol, NSString, ns_string};
use objc2_web_kit::{WKScriptMessage, WKScriptMessageHandler, WKUserContentController};

pub const IPC_MESSAGE_HANDLER_NAME: &str = "ipc";

pub struct WryWebViewDelegateIvars {
    pub controller: Retained<WKUserContentController>,
    #[cfg(target_os = "macos")]
    pub ipc_handler: Box<dyn crate::native_reader_test_input::ReaderTestIpcSourceHandler>,
    #[cfg(not(target_os = "macos"))]
    pub ipc_handler: Box<dyn Fn(Request<String>)>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = WryWebViewDelegateIvars]
    pub struct WryWebViewDelegate;

    unsafe impl NSObjectProtocol for WryWebViewDelegate {}

    unsafe impl WKScriptMessageHandler for WryWebViewDelegate {
        // Function for ipc handler
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn did_receive(
            this: &WryWebViewDelegate,
            _controller: &WKUserContentController,
            msg: &WKScriptMessage,
        ) {
            // Safety: objc runtime calls are unsafe
            unsafe {
                #[cfg(feature = "tracing")]
                let _span = tracing::info_span!(parent: None, "wry::ipc::handle").entered();

                let ipc_handler = &this.ivars().ipc_handler;
                let body = msg.body();
                if let Ok(body) = body.downcast::<NSString>() {
                    let frame_info = msg.frameInfo();
                    let request = frame_info.request();
                    let url = request.URL().unwrap();
                    // The original native body/URL/view are borrowed BEFORE UTF8String,
                    // Rust http::Uri, js.to_string or a new JSON owner exists. Default
                    // Fn handlers return Ordinary without entering any native work.
                    #[cfg(target_os = "macos")]
                    let reader_view=msg.webView().and_then(|v|v.downcast::<crate::WryWebView>().ok());
                    #[cfg(target_os = "macos")]
                    let reader_metadata_slot=crate::native_reader_test_input::ReaderMetadataInputSlot::new();
                    #[cfg(target_os = "macos")]
                    let reader_input=reader_view.as_ref().and_then(|view|crate::native_reader_test_input::ReaderTestBorrowedInput::from_source(view,&body,&url,frame_info.isMainFrame(),&**ipc_handler,&reader_metadata_slot));
                    #[cfg(target_os = "macos")]
                    let mut reader_test_binding=None;
                    #[cfg(target_os = "macos")]
                    if let Some(input)=reader_input {
                        use crate::native_reader_test_input::ReaderTestIpcDisposition;
                        match ipc_handler.before_owned_reader_test_input(input) {
                            ReaderTestIpcDisposition::Ordinary=>{},
                            ReaderTestIpcDisposition::OrdinaryBound(binding)=>{reader_test_binding=Some(binding);},
                            ReaderTestIpcDisposition::RetainUnknown(outcome)=>{outcome.retain_unqualified();return;},
                        }
                    }
                    #[cfg(target_os="macos")]
                    if let Some(outcome)=reader_metadata_slot.take(){
                        // Only an actual original-paid source receipt, never a
                        // disposition bool/Any/echo, can skip all owned decode.
                        reader_metadata_slot.note_consumed();outcome.consume();return;
                    }
                    #[cfg(target_os="macos")]
                    reader_metadata_slot.note_owned_decode();
                    let js_utf8 = body.UTF8String();
                    let absolute_url = url.absoluteString().unwrap();
                    let url_utf8 = absolute_url.UTF8String();

                    if let (Ok(url), Ok(js)) = (
                        CStr::from_ptr(url_utf8).to_str(),
                        CStr::from_ptr(js_utf8).to_str(),
                    ) {
                        if let Ok(r) = Request::builder().uri(url).body(js.to_string()) {
                            #[cfg(target_os = "macos")]
                            if let Some(binding) = reader_test_binding {
                                ipc_handler.on_bound_message(r, binding);
                            } else if let Some(input)=reader_input {
                                ipc_handler.on_message_from_borrowed(r,input);
                            } else {
                                ipc_handler.on_message(r);
                            }
                            #[cfg(not(target_os = "macos"))]
                            ipc_handler(r);
                        } else {
                            #[cfg(feature = "tracing")]
                            tracing::warn!("WebView received invalid IPC request: {}", js);
                        }
                        return;
                    }
                }

                #[cfg(feature = "tracing")]
                tracing::warn!("WebView received invalid IPC call.");
            }
        }
    }
);

impl WryWebViewDelegate {
    pub fn new(
        controller: Retained<WKUserContentController>,
        #[cfg(target_os = "macos")] ipc_handler: Box<
            dyn crate::native_reader_test_input::ReaderTestIpcSourceHandler,
        >,
        #[cfg(not(target_os = "macos"))] ipc_handler: Box<dyn Fn(Request<String>)>,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let delegate = mtm
            .alloc::<WryWebViewDelegate>()
            .set_ivars(WryWebViewDelegateIvars {
                ipc_handler,
                controller,
            });

        let delegate: Retained<Self> = unsafe { msg_send![super(delegate), init] };

        let proto_delegate = ProtocolObject::from_ref(&*delegate);
        unsafe {
            // this will increase the retain count of the delegate
            let _res = objc2::exception::catch(AssertUnwindSafe(|| {
                delegate.ivars().controller.addScriptMessageHandler_name(
                    proto_delegate,
                    ns_string!(IPC_MESSAGE_HANDLER_NAME),
                );
            }));
        }

        delegate
    }
}
