// Copyright 2020-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

use std::{
  borrow::Cow,
  ffi::{CStr, c_char, c_void},
  panic::AssertUnwindSafe,
  ptr::NonNull,
};

use http::{
  Request, Response as HttpResponse, StatusCode, Version,
  header::{CONTENT_LENGTH, CONTENT_TYPE},
};
use objc2::{
  AllocAnyThread, ClassType, Message,
  rc::Retained,
  runtime::{AnyClass, AnyObject, ClassBuilder, ProtocolObject},
};
use objc2_foundation::{
  NSData, NSDictionary, NSHTTPURLResponse, NSMutableDictionary, NSObject, NSObjectProtocol,
  NSString, NSURL, NSUUID, ns_string,
};
use objc2_web_kit::{WKURLSchemeHandler, WKURLSchemeTask};

use crate::{RequestAsyncResponder, WryWebView, wkwebview::WEBVIEW_STATE};

pub fn create(name: &str) -> &AnyClass {
  unsafe {
    // Include the address of WEBVIEW_STATE in the class name so that each dylib in the process
    // gets its own ObjC class with method pointers into its own code and data segments.
    let unique_id = std::ptr::addr_of!(WEBVIEW_STATE) as usize;
    let scheme_name = format!("{name}URLSchemeHandler_{unique_id:x}\0");
    let scheme_name = CStr::from_bytes_with_nul(scheme_name.as_bytes()).unwrap();
    let cls = ClassBuilder::new(scheme_name, NSObject::class());
    match cls {
      Some(mut cls) => {
        cls.add_ivar::<*mut c_char>(c"webview_id");
        cls.add_ivar::<usize>(c"protocol_index");
        cls.add_method(
          objc2::sel!(webView:startURLSchemeTask:),
          start_task as extern "C" fn(_, _, _, _),
        );
        cls.add_method(
          objc2::sel!(webView:stopURLSchemeTask:),
          stop_task as extern "C" fn(_, _, _, _),
        );
        cls.register()
      }
      None => AnyClass::get(scheme_name).expect("Failed to get the class definition"),
    }
  }
}

// Task handler for custom protocol
extern "C" fn start_task(
  this: &AnyObject,
  _sel: objc2::runtime::Sel,
  webview: &WryWebView,
  task: &ProtocolObject<dyn WKURLSchemeTask>,
) {
  unsafe {
    #[cfg(feature = "tracing")]
    let span = tracing::info_span!(parent: None, "wry::custom_protocol::handle", uri = tracing::field::Empty)
      .entered();

    let ivar = this.class().instance_variable(c"webview_id").unwrap();
    let webview_id_ptr: *mut c_char = *ivar.load(this);
    let webview_id = CStr::from_ptr(webview_id_ptr)
      .to_str()
      .ok()
      .unwrap_or_default();

    let ivar = this.class().instance_variable(c"protocol_index").unwrap();
    let protocol_index: usize = *ivar.load(this);

    let function = WEBVIEW_STATE
      .read()
      .unwrap()
      .get(webview_id)
      .and_then(|v| v.protocol_ptrs.get(protocol_index))
      .cloned();

    if let Some(function) = function {
      // Source visit is before task.hash/add_custom_task_key, URI/headers/body
      // owners, RequestBuilder, responder Box and RequestAsyncResponder.
      let request = task.request();
      #[cfg(target_os = "macos")]
      if let Some(input) = crate::native_http_input::NativeHttpBorrowedInput::from_source(
        webview, &request, &*function,
      ) {
        match function.before_owned_native_http(webview_id, &input) {
          crate::native_http_input::NativeHttpPreparation::Ordinary => {}
          crate::native_http_input::NativeHttpPreparation::MinimumRefusal => {
            native_minimum_refusal(webview, task, webview_id);
            return;
          }
          crate::native_http_input::NativeHttpPreparation::Unsent => return,
          crate::native_http_input::NativeHttpPreparation::Response(body) => {
            native_immediate(webview, task, webview_id, body);
            return;
          }
          crate::native_http_input::NativeHttpPreparation::Prepared(prepared) => {
            native_handoff(webview, task, webview_id, prepared);
            return;
          }
        }
      }
      let task_key = task.hash();
      let task_uuid = webview.add_custom_task_key(task_key);
      let url = request.URL().unwrap();

      let uri = url.absoluteString().unwrap().to_string();

      #[cfg(feature = "tracing")]
      span.record("uri", uri.clone());

      // Get request method (GET, POST, PUT etc...)
      let method = request.HTTPMethod().unwrap().to_string();

      // Prepare our HttpRequest
      let mut http_request = Request::builder().uri(uri).method(method.as_str());

      // Get body
      let mut sent_form_body = Vec::new();
      let body = request.HTTPBody();
      let body_stream = request.HTTPBodyStream();
      if let Some(body) = body {
        sent_form_body = body.to_vec();
      } else if let Some(body_stream) = body_stream {
        body_stream.open();

        while body_stream.hasBytesAvailable() {
          sent_form_body.reserve(128);
          let p = sent_form_body.as_mut_ptr().add(sent_form_body.len());
          let read_length = sent_form_body.capacity() - sent_form_body.len();
          let count = body_stream.read_maxLength(NonNull::new(p).unwrap(), read_length);
          sent_form_body.set_len(sent_form_body.len() + count as usize);
        }

        body_stream.close();
      }

      // Extract all headers fields
      let all_headers = request.allHTTPHeaderFields();

      // get all our headers values and inject them in our request
      if let Some(all_headers) = all_headers {
        for current_header in all_headers.allKeys().iter() {
          let header_value = all_headers.valueForKey(&current_header).unwrap();
          // inject the header into the request
          http_request = http_request.header(current_header.to_string(), header_value.to_string());
        }
      }

      let respond_with_404 = || {
        let urlresponse = NSHTTPURLResponse::alloc();
        let response = NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
          urlresponse,
          &url,
          StatusCode::NOT_FOUND.as_u16().try_into().unwrap(),
          Some(&NSString::from_str(
            format!("{:#?}", Version::HTTP_11).as_str(),
          )),
          None,
        )
        .unwrap();
        task.didReceiveResponse(&response);
        // Finish
        task.didFinish();
      };

      fn check_webview_id_valid(webview_id: &str) -> crate::Result<()> {
        if !WEBVIEW_STATE.read().unwrap().contains_key(webview_id) {
          return Err(crate::Error::CustomProtocolTaskInvalid);
        }
        Ok(())
      }

      /// Task may not live longer than async custom protocol handler.
      ///
      /// There are roughly 2 ways to cause segfault:
      /// 1. Task has stopped. pointer of the task not valid anymore.
      /// 2. Task had stopped, but the pointer of the task has allocated to a new task.
      ///    Outdated custom handler may call to the new task instance and cause segfault.
      fn check_task_is_valid(
        webview: &WryWebView,
        task_key: usize,
        current_uuid: Retained<NSUUID>,
      ) -> crate::Result<()> {
        let latest_task_uuid = webview.get_custom_task_uuid(task_key);
        let Some(latest_uuid) = latest_task_uuid else {
          return Err(crate::Error::CustomProtocolTaskInvalid);
        };
        if latest_uuid != current_uuid {
          return Err(crate::Error::CustomProtocolTaskInvalid);
        }
        Ok(())
      }

      // send response
      match http_request.body(sent_form_body) {
        Ok(final_request) => {
          let webview = webview.retain();
          let task = task.retain();
          let responder: Box<dyn FnOnce(crate::CustomProtocolResponse)> =
            Box::new(move |sent_response| {
              let sent_response = match sent_response {
                crate::CustomProtocolResponse::Ordinary(response) => response,
                crate::CustomProtocolResponse::Native(body) => {
                  drop(url);
                  respond_native_task(&task, &webview, task_key, &task_uuid, webview_id, body);
                  return;
                }
              };
              // Consolidate checks before calling into `did*` methods.
              let validate = || -> crate::Result<()> {
                check_webview_id_valid(webview_id)?;
                check_task_is_valid(&webview, task_key, task_uuid.clone())?;
                Ok(())
              };

              // Perform an upfront validation
              if let Err(_e) = validate() {
                #[cfg(feature = "tracing")]
                tracing::warn!("Task invalid before sending response: {:?}", _e);
                return; // If invalid, return early without calling task methods.
              }

              unsafe fn response(
                // FIXME: though we give it a static lifetime, it's not guaranteed to be valid.
                task: Retained<ProtocolObject<dyn WKURLSchemeTask>>,
                // FIXME: though we give it a static lifetime, it's not guaranteed to be valid.
                webview: Retained<WryWebView>,
                task_key: usize,
                task_uuid: Retained<NSUUID>,
                webview_id: &str,
                url: Retained<NSURL>,
                sent_response: HttpResponse<Cow<'_, [u8]>>,
              ) -> crate::Result<()> {
                // Validate
                check_webview_id_valid(webview_id)?;
                check_task_is_valid(&webview, task_key, task_uuid.clone())?;

                let content = sent_response.body();
                // default: application/octet-stream, but should be provided by the client
                let wanted_mime = sent_response.headers().get(CONTENT_TYPE);
                // default to 200
                let wanted_status_code = sent_response.status().as_u16() as i32;
                // default to HTTP/1.1
                let wanted_version = format!("{:#?}", sent_response.version());

                let headers = NSMutableDictionary::new();
                if let Some(mime) = wanted_mime {
                  headers.insert(
                    &*NSString::from_str(CONTENT_TYPE.as_str()),
                    &*NSString::from_str(mime.to_str().unwrap()),
                  );
                }
                headers.insert(
                  &*NSString::from_str(CONTENT_LENGTH.as_str()),
                  &*NSString::from_str(&content.len().to_string()),
                );

                // add headers
                for (name, value) in sent_response.headers().iter() {
                  if let Ok(value) = value.to_str() {
                    headers.insert(
                      &*NSString::from_str(name.as_str()),
                      &*NSString::from_str(value),
                    );
                  }
                }

                let urlresponse = NSHTTPURLResponse::alloc();
                let response = NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
                  urlresponse,
                  &url,
                  wanted_status_code.try_into().unwrap(),
                  Some(&NSString::from_str(&wanted_version)),
                  Some(&headers),
                )
                .unwrap();

                // Re-validate before calling didReceiveResponse
                check_webview_id_valid(webview_id)?;
                check_task_is_valid(&webview, task_key, task_uuid.clone())?;

                // Use map_err to convert Option<Retained<Exception>> to crate::Error
                objc2::exception::catch(AssertUnwindSafe(|| {
                  task.didReceiveResponse(&response);
                }))
                .map_err(|_e| crate::Error::CustomProtocolTaskInvalid)?;

                // Send data
                let data = NSData::alloc();
                // MIGRATE NOTE: we copied the content to the NSData because content will be freed
                // when out of scope but NSData will also free the content when it's done and cause doube free.
                let data = NSData::initWithBytes_length(
                  data,
                  content.as_ptr() as *mut c_void,
                  content.len(),
                );

                // Check validity again
                check_webview_id_valid(webview_id)?;
                check_task_is_valid(&webview, task_key, task_uuid.clone())?;

                objc2::exception::catch(AssertUnwindSafe(|| {
                  task.didReceiveData(&data);
                }))
                .map_err(|_e| crate::Error::CustomProtocolTaskInvalid)?;

                check_webview_id_valid(webview_id)?;
                check_task_is_valid(&webview, task_key, task_uuid)?;

                objc2::exception::catch(AssertUnwindSafe(|| {
                  task.didFinish();
                }))
                .map_err(|_e| crate::Error::CustomProtocolTaskInvalid)?;

                if WEBVIEW_STATE.read().unwrap().contains_key(webview_id) {
                  webview.remove_custom_task_key(task_key);
                  Ok(())
                } else {
                  Err(crate::Error::CustomProtocolTaskInvalid)
                }
              }

              #[cfg(feature = "tracing")]
              let _span = tracing::info_span!("wry::custom_protocol::call_handler").entered();

              if let Err(_e) = response(
                task,
                webview,
                task_key,
                task_uuid,
                webview_id,
                url,
                sent_response,
              ) {
                #[cfg(feature = "tracing")]
                tracing::error!("Error responding to task: {:?}", _e);
              }
            });

          #[cfg(feature = "tracing")]
          let _span = tracing::info_span!("wry::custom_protocol::call_handler").entered();

          #[cfg(target_os = "macos")]
          function.on_request(
            webview_id,
            final_request,
            RequestAsyncResponder {
              responder,
              #[cfg(target_os = "macos")]
              native_http_prepaid: false,
            },
          );
          #[cfg(not(target_os = "macos"))]
          function(
            webview_id,
            final_request,
            RequestAsyncResponder {
              responder,
              #[cfg(target_os = "macos")]
              native_http_prepaid: false,
            },
          );
        }
        Err(_) => respond_with_404(),
      };
    } else {
      #[cfg(feature = "tracing")]
      tracing::warn!(
        "Either WebView or WebContext instance is dropped! This handler shouldn't be called."
      );
    };
  }
}

extern "C" fn stop_task(
  _this: &ProtocolObject<dyn WKURLSchemeHandler>,
  _sel: objc2::runtime::Sel,
  webview: &WryWebView,
  task: &ProtocolObject<dyn WKURLSchemeTask>,
) {
  webview.remove_custom_task_key(task.hash());
}

/// Pre-current refusal on the SAME authorized borrowed UI task. Every input is
/// immutable static storage or the original NSURLRequest URL. This path creates
/// no controlled body/URI backing, Rust owner, registry entry, current or Task.
/// Foundation owns only opaque public response metadata (ADR-0267); none of
/// these selectors can manufacture Reader completion or Source qualification.
#[cfg(target_os = "macos")]
unsafe fn native_minimum_refusal(
  webview: &WryWebView,
  task: &ProtocolObject<dyn WKURLSchemeTask>,
  id: &str,
) {
  const BODY: &[u8] = b"{\"code\":\"capacityExceeded\",\"subject\":\"worker-capacity\"}";
  // No registry alias exists yet, and no asynchronous handoff occurs. Recheck
  // the original loaded document and registered Window at each callback.
  let live = || {
    WEBVIEW_STATE
      .read()
      .is_ok_and(|state| state.contains_key(id))
      && unsafe { webview.URL() }.is_some_and(|loaded| {
        task
          .request()
          .mainDocumentURL()
          .is_some_and(|origin| origin.isEqual(Some(&loaded)))
      })
  };
  if !live() {
    return;
  }
  let _attempt = objc2::exception::catch(AssertUnwindSafe(|| unsafe {
    let Some(url) = task.request().URL() else {
      return;
    };
    let headers = NSDictionary::from_slices(
      &[
        ns_string!("Content-Type"),
        ns_string!("Tauri-Response"),
        ns_string!("Access-Control-Allow-Origin"),
        ns_string!("Access-Control-Expose-Headers"),
      ],
      &[
        ns_string!("application/json"),
        ns_string!("error"),
        ns_string!("*"),
        ns_string!("Tauri-Response"),
      ],
    );
    let Some(response) = NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
      NSHTTPURLResponse::alloc(),
      &url,
      200,
      Some(ns_string!("HTTP/1.1")),
      Some(&headers),
    ) else {
      return;
    };
    // NSData never frees or mutates this process-lifetime immutable byte span.
    // No copying constructor, allocator callback or app-owned CF shell exists.
    let bytes =
      NonNull::new(BODY.as_ptr().cast_mut().cast::<c_void>()).expect("nonempty static refusal");
    let data = NSData::dataWithBytesNoCopy_length_freeWhenDone(bytes, BODY.len(), false);
    if !live() {
      return;
    }
    task.didReceiveResponse(&response);
    if !live() {
      return;
    }
    task.didReceiveData(&data);
    if !live() {
      return;
    }
    task.didFinish();
  }));
  // An exception/lost recipient is an unsent attempt, never an End/NoEffect fact.
}

/// The existing native response implementation, shared by both custom protocol
/// entries. Source owners retain the real URI/body and original future loans.
#[cfg(target_os = "macos")]
unsafe fn respond_native_task(
  task: &ProtocolObject<dyn WKURLSchemeTask>,
  webview: &WryWebView,
  key: usize,
  uuid: &NSUUID,
  id: &str,
  body: crate::native_response::NativeOwnedResponseBody,
) {
  unsafe {
    let valid = || {
      WEBVIEW_STATE.read().unwrap().contains_key(id)
        && webview
          .get_custom_task_uuid(key)
          .is_some_and(|actual| &*actual == uuid)
    };
    if !valid() {
      return;
    }
    let prepared = match crate::native_ui_response::PreparedNativeResponse::new(body) {
      Ok(value) => value,
      Err((_, body)) => {
        body.retain_unqualified();
        return;
      }
    };
    let objects = match prepared.objects() {
      Ok(value) => value,
      Err(_) => {
        prepared.poison_original();
        return;
      }
    };
    let _input_aliases = (objects.uri_no_copy, objects.length_no_copy);
    let sent = objc2::exception::catch(AssertUnwindSafe(|| {
      if !valid() {
        return false;
      }
      task.didReceiveResponse(&objects.response);
      if !valid() {
        return false;
      }
      task.didReceiveData(objects.data());
      if !valid() {
        return false;
      }
      task.didFinish();
      true
    }));
    match sent {
      Ok(true) => webview.remove_custom_task_key(key),
      Ok(false) => {}
      Err(_) => prepared.poison_original(),
    }
  }
}
#[cfg(target_os = "macos")]
struct NativeTaskCallback {
  webview: Retained<WryWebView>,
  task: Retained<ProtocolObject<dyn WKURLSchemeTask>>,
  key: usize,
  uuid: Retained<NSUUID>,
  id: [u8; 128],
  id_len: usize,
}
#[cfg(target_os = "macos")]
impl NativeTaskCallback {
  fn respond(self, response: crate::CustomProtocolResponse) {
    match response {
      crate::CustomProtocolResponse::Native(body) => unsafe {
        respond_native_task(
          &self.task,
          &self.webview,
          self.key,
          &self.uuid,
          std::str::from_utf8(&self.id[..self.id_len]).expect("source checked ASCII id"),
          body,
        )
      },
      crate::CustomProtocolResponse::Ordinary(_) => {}
    }
  }
}
#[cfg(target_os = "macos")]
impl Drop for NativeTaskCallback {
  fn drop(&mut self) {
    if self
      .webview
      .get_custom_task_uuid(self.key)
      .is_some_and(|actual| actual == self.uuid)
    {
      self.webview.remove_custom_task_key(self.key);
    }
  }
}
#[cfg(target_os = "macos")]
unsafe fn native_handoff(
  webview: &WryWebView,
  task: &ProtocolObject<dyn WKURLSchemeTask>,
  id: &str,
  mut prepared: Box<dyn crate::native_http_input::NativeHttpPrepared>,
) {
  unsafe {
    use std::alloc::Layout;
    let reserve = |prepared: &dyn crate::native_http_input::NativeHttpPrepared, layout| {
      prepared.reserve_transport(layout, 0)
    };
    let registry_fee = match reserve(&*prepared, WryWebView::custom_task_entry_layout()) {
      Ok(fee) => fee,
      Err(_) => {
        if let Some(body) = prepared.refuse_http() {
          native_immediate(webview, task, id, body);
        }
        return;
      }
    };
    let stack_fee = match reserve(&*prepared, Layout::new::<NativeTaskCallback>()) {
      Ok(fee) => fee,
      Err(_) => {
        drop(registry_fee);
        if let Some(body) = prepared.refuse_http() {
          native_immediate(webview, task, id, body);
        }
        return;
      }
    };
    if id.len() > 128 || !id.is_ascii() {
      drop(registry_fee);
      drop(stack_fee);
      prepared.retain_unknown();
      return;
    }
    for fee in [registry_fee, stack_fee] {
      let mut fee = Some(fee);
      if !prepared.retain_transport(&mut fee) {
        if let Some(fee) = fee {
          fee.poison_original();
          std::mem::forget(fee);
        }
        prepared.retain_unknown();
        return;
      }
    }
    // BOTH real node and controlled native wrapper are already paid. No URI,
    // method/header String, body Vec, RequestBuilder or owned JSON is constructed.
    let key = task.hash();
    let uuid = webview.add_custom_task_key(key);
    let mut copied_id = [0u8; 128];
    copied_id[..id.len()].copy_from_slice(id.as_bytes());
    let owned = NativeTaskCallback {
      webview: webview.retain(),
      task: task.retain(),
      key,
      uuid,
      id: copied_id,
      id_len: id.len(),
    };
    let callback = native_task_callback(owned);
    let fee = match reserve(&*prepared, Layout::for_value(&callback)) {
      Ok(fee) => fee,
      Err(_) => {
        drop(callback);
        if let Some(body) = prepared.refuse_http() {
          native_immediate(webview, task, id, body);
        }
        return;
      }
    };
    let mut fee = Some(fee);
    if !prepared.retain_transport(&mut fee) {
      if let Some(fee) = fee {
        fee.poison_original();
        std::mem::forget(fee);
      }
      drop(callback);
      prepared.retain_unknown();
      return;
    }
    let responder = RequestAsyncResponder {
      responder: Box::new(callback),
      native_http_prepaid: true,
    };
    prepared.handoff_http(responder);
  }
}
#[cfg(target_os = "macos")]
unsafe fn native_immediate(
  webview: &WryWebView,
  task: &ProtocolObject<dyn WKURLSchemeTask>,
  id: &str,
  body: crate::native_response::NativeOwnedResponseBody,
) {
  unsafe {
    use std::alloc::Layout;
    let fee = match body.reserve_future(WryWebView::custom_task_entry_layout(), 0) {
      Ok(fee) => fee,
      Err(_) => {
        body.retain_unqualified();
        return;
      }
    };
    let stack_fee = match body.reserve_future(Layout::new::<NativeTaskCallback>(), 0) {
      Ok(fee) => fee,
      Err(_) => {
        drop(fee);
        body.retain_unqualified();
        return;
      }
    };
    if id.len() > 128 || !id.is_ascii() {
      body.retain_unqualified();
      std::mem::forget(fee);
      std::mem::forget(stack_fee);
      return;
    }
    let key = task.hash();
    let uuid = webview.add_custom_task_key(key);
    let mut copied_id = [0u8; 128];
    copied_id[..id.len()].copy_from_slice(id.as_bytes());
    let owned = NativeTaskCallback {
      webview: webview.retain(),
      task: task.retain(),
      key,
      uuid,
      id: copied_id,
      id_len: id.len(),
    };
    owned.respond(crate::CustomProtocolResponse::Native(body));
    drop(stack_fee);
    drop(fee);
  }
}

#[cfg(target_os = "macos")]
fn native_task_callback(
  owned: NativeTaskCallback,
) -> impl FnOnce(crate::CustomProtocolResponse) {
  move |response| owned.respond(response)
}
#[cfg(target_os = "macos")]
pub(crate) fn native_retained_http_source_layouts() -> [std::alloc::Layout; 3] {
  fn closure<F>(_: fn(NativeTaskCallback) -> F) -> std::alloc::Layout {
    std::alloc::Layout::new::<F>()
  }
  [
    WryWebView::custom_task_entry_layout(),
    std::alloc::Layout::new::<NativeTaskCallback>(),
    closure(native_task_callback),
  ]
}
