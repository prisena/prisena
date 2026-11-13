//! Same custom-protocol source, visited before any Rust request/task owner.
//! A visit alone has no consuming outcome, source authority or financial power.
use crate::{RequestAsyncResponder, WebViewId, WryWebView};
use http::Request;
use objc2::rc::Retained;
use objc2_foundation::{NSData, NSObjectProtocol, NSString, NSURLRequest, ns_string};
use std::{alloc::Layout, marker::PhantomData, rc::Rc};

/// Replaces the existing protocol Fn object, preserving ordinary Fn behavior.
pub trait NativeHttpProtocolSource: 'static {
  fn on_request(
    &self,
    id: WebViewId<'_>,
    request: Request<Vec<u8>>,
    responder: RequestAsyncResponder,
  );
  fn before_owned_native_http(
    &self,
    _id: WebViewId<'_>,
    _input: &NativeHttpBorrowedInput<'_>,
  ) -> NativeHttpPreparation {
    NativeHttpPreparation::Ordinary
  }
}
impl<F> NativeHttpProtocolSource for F
where
  F: Fn(WebViewId<'_>, Request<Vec<u8>>, RequestAsyncResponder) + 'static,
{
  fn on_request(
    &self,
    id: WebViewId<'_>,
    request: Request<Vec<u8>>,
    responder: RequestAsyncResponder,
  ) {
    self(id, request, responder);
  }
}
/// Original UI-stack observation; native handles and owned Rust copies cannot escape.
pub struct NativeHttpBorrowedInput<'a> {
  view: &'a WryWebView,
  request: &'a NSURLRequest,
  uri: Retained<NSString>,
  method: Retained<NSString>,
  body: Option<Retained<NSData>>,
  handler: &'a dyn NativeHttpProtocolSource,
  _thread: PhantomData<Rc<()>>,
}
impl<'a> NativeHttpBorrowedInput<'a> {
  pub(crate) fn from_source(
    view: &'a WryWebView,
    request: &'a NSURLRequest,
    handler: &'a dyn NativeHttpProtocolSource,
  ) -> Option<Self> {
    if objc2::MainThreadMarker::new().is_none() || request.HTTPBodyStream().is_some() {
      return None;
    }
    let uri = request.URL()?.absoluteString()?;
    let method = request.HTTPMethod()?;
    let body = request.HTTPBody();
    Some(Self {
      view,
      request,
      uri,
      method,
      body,
      handler,
      _thread: PhantomData,
    })
  }
  fn matches(actual: &NSString, expected: &str) -> bool {
    expected.is_ascii()
      && actual.length() == expected.len()
      && expected
        .bytes()
        .enumerate()
        .all(|(i, b)| actual.characterAtIndex(i) == u16::from(b))
  }
  pub fn method_is_post(&self) -> bool {
    Self::matches(&self.method, "POST")
  }
  pub fn uri_len(&self) -> usize {
    self.uri.length()
  }
  pub fn uri_ascii(&self, index: usize) -> Option<u8> {
    (index < self.uri.length())
      .then(|| self.uri.characterAtIndex(index))
      .and_then(|v| u8::try_from(v).ok())
      .filter(u8::is_ascii)
  }
  /// NSData is immutable and borrowed only during this synchronous UI visit.
  pub fn body(&self) -> Option<&[u8]> {
    self
      .body
      .as_ref()
      .map(|data| unsafe { data.as_bytes_unchecked() })
  }
  pub fn header_matches(&self, name: &str, expected: &str) -> bool {
    let key = match name {
      "Tauri-Invoke-Key" => ns_string!("Tauri-Invoke-Key"),
      "Content-Type" => ns_string!("Content-Type"),
      "Origin" => ns_string!("Origin"),
      _ => return false,
    };
    self
      .request
      .valueForHTTPHeaderField(key)
      .is_some_and(|v| Self::matches(&v, expected))
  }
  /// Actual loaded document equality, separate from configured origin and ACL.
  pub fn origin_is_loaded_root(&self) -> bool {
    unsafe { self.view.URL() }.is_some_and(|loaded| {
      self
        .request
        .mainDocumentURL()
        .is_some_and(|origin| origin.isEqual(Some(&loaded)))
    })
  }
  pub fn origin_matches_ascii(&self, expected: &str) -> bool {
    unsafe { self.view.URL() }
      .and_then(|v| v.absoluteString())
      .is_some_and(|v| Self::matches(&v, expected))
  }
  /// Actual same registered source object; this is a quote observation only.
  pub fn handler_layout(&self) -> Layout {
    Layout::for_value(self.handler)
  }
}

pub enum NativeHttpPreparation {
  Ordinary,
  /// Same authorized borrowed WK task; immutable static refusal only.
  /// No current, task, registry entry or controlled response owner is created.
  MinimumRefusal,
  /// Original was poisoned and retained after an owning source failure. No delivery/free fact.
  Unsent,
  Response(crate::native_response::NativeOwnedResponseBody),
  Prepared(Box<dyn NativeHttpPrepared>),
}
pub trait NativeHttpPrepared: Send + 'static {
  fn reserve_transport(
    &self,
    layout: Layout,
    ipc: usize,
  ) -> Result<
    crate::native_response::NativeResponseReservation,
    crate::native_response::NativeResponseError,
  >;
  fn retain_transport(&mut self, original: &mut dyn std::any::Any) -> bool;
  fn handoff_http(self: Box<Self>, responder: RequestAsyncResponder);
  fn refuse_http(self: Box<Self>) -> Option<crate::native_response::NativeOwnedResponseBody>;
  fn retain_unknown(self: Box<Self>);
}
