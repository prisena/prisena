//! Trusted pre-callback native invocation seam. No registration or return value
//! qualifies a Source/profile, original payment, native platform or responder.
use crate::{Runtime, UriSchemeResponder, Webview, webview::InvokeRequest};

/// Borrowed only after the real source performs local-origin, invoke-key and
/// Window/Webview ACL checks. There is no public constructor or owned input.
pub struct NativeInvokeContext<'a, R: Runtime> {
  pub(crate) webview: &'a Webview<R>,
  pub(crate) request: &'a InvokeRequest,
  pub(crate) uri: &'a http::Uri,
}
impl<R: Runtime> NativeInvokeContext<'_, R> {
  /// The actual already-authorized Webview, borrowed without a new owner.
  pub fn webview(&self) -> &Webview<R> {
    self.webview
  }
  /// The original command name, borrowed without cloning.
  pub fn command(&self) -> &str {
    &self.request.cmd
  }
  /// The original first-decoded body, never deserialized again here.
  pub fn body(&self) -> &super::InvokeBody {
    &self.request.body
  }
  /// The full original URI supplied on this custom-protocol request.
  pub fn original_uri(&self) -> &http::Uri {
    self.uri
  }
}
/// # Safety
/// The concrete controller Box and every new capture must be prepaid from the
/// one actual current before construction. Its consuming method must physically
/// free its shell before returning its original loan. Handoff may use only a
/// completely qualified native responder; existing framework controls are NOT
/// adopted by this API. An unqualified preparer must return Ordinary BEFORE
/// issuing a current, so the existing actionable refusal remains unchanged.
/// No original Map/Uri may be captured; the protocol destroys both beforehand.
pub unsafe trait PreparedNativeInvoke: Send + 'static {
  /// Consume the paid controller after original input destruction and use
  /// only the completely qualified native response path.
  fn handoff(self: Box<Self>, responder: UriSchemeResponder);
}
/// Native pre-callback disposition. An unqualified caller must choose the
/// ordinary path before issuing a current; it cannot consume a request silently.
pub enum NativeInvokePreparation {
  /// Leave the original request unchanged on its ordinary route.
  Ordinary,
  /// Qualified setup did not reach native dispatch; settle once with a fixed
  /// ordinary pre-admission refusal, never reenter the command/new current.
  RejectedBeforeNativeDispatch,
  /// A genuine original-paid immediate owned rejection, no blocking RPC/task.
  Response(tauri_runtime::native_response::NativeOwnedResponseBody),
  /// Genuine prepaid concrete controller; no implicit Box allocation here.
  Prepared(Box<dyn PreparedNativeInvoke>),
}
/// Install once with existing Builder::manage, before requests. Two plain code
/// pointers allocate no per-call registry, closure, Arc, account or allowance.
/// Only custom non-plugin commands and the native custom-protocol lane qualify
/// for these checks; post-message fallback remains outside the native family.
pub struct NativeInvokePreparer<R: Runtime> {
  /// Source-checked allocation-free selection on the borrowed command.
  pub matches: fn(&str) -> bool,
  /// Authorize and prepay every new owner using this actual borrowed context.
  pub prepare: for<'a> fn(NativeInvokeContext<'a, R>) -> NativeInvokePreparation,
  #[cfg(all(target_os = "macos", feature = "wry"))]
  pub prepare_http:
    for<'a> fn(NativeHttpInvokeContext<'a, R>) -> tauri_runtime::webview::NativeHttpPreparation,
}

/// Install this static selector only with the complete original-paid actual
/// Channel preparer. Absence keeps this borrowed input lane closed.
#[cfg(all(target_os = "macos", feature = "wry"))]
pub struct NativeReaderTestChannelInput<R: Runtime> {
  /// Exact source-selected custom command, never an account or Source token.
  pub command: &'static str,
  /// Same UI stack, true original finance and constructor payment before any native owner.
  pub prepare: for<'a> fn(
    NativeReaderTestChannelContext<'a, R>,
  ) -> Result<super::Channel<super::InvokeResponseBody>, &'static str>,
}
#[cfg(all(target_os = "macos", feature = "wry"))]
/// Actual authorized UI input borrowed on the same original handler stack.
/// Construction is source-private; this context alone grants no money or Source.
pub struct NativeReaderTestChannelContext<'a, R: Runtime> {
  pub(crate) webview: &'a Webview<R>,
  pub(crate) input: &'a dyn tauri_runtime::webview::ReaderTestBorrowedInput,
  pub(crate) matched: super::borrowed_reader_channel::ReaderInputMatch,
}
#[cfg(all(target_os = "macos", feature = "wry"))]
impl<R: Runtime> NativeReaderTestChannelContext<'_, R> {
  /// Actual authorized Webview, borrowed from the ordinary input route.
  pub fn webview(&self) -> &Webview<R> {
    self.webview
  }
  /// Compare only with an actual stored pending Open id; this issues no money.
  pub fn matches_open(&self, actual: &str) -> bool {
    self.matched.matches_open(self.input, actual)
  }
  /// Fixed native control selector, not source or financial authority.
  pub fn phase(&self) -> tauri_runtime_wry::wry::native_reader_test::ReaderTestPhase {
    self.matched.phase
  }
  /// Callback of this same borrowed input; only a code route identifier.
  pub fn channel_id(&self) -> super::JavaScriptChannelId {
    super::JavaScriptChannelId(super::CallbackFn(self.matched.callback))
  }
  /// Actual dispatch Promise callbacks, only when the complete existing finite
  /// empty-Open grammar also matches. IDs grant no Source, Task or finance.
  pub fn fixed_metadata_callbacks(&self) -> Option<(u32, u32)> {
    let key = crate::sealed::ManagerBase::manager(self.webview).invoke_key();
    let matched = super::borrowed_reader_channel::fixed_metadata_input(
      self.input,
      key,
      "dispatch_format_operation",
    )?;
    if matched.callback() != self.matched.callback {
      return None;
    }
    Some((matched.promise, matched.error))
  }
  /// Called ONLY inside the actual paid Channel constructor, after all genuine
  /// original reservations. No native owner existed before this stack visit.
  pub fn bind_channel(
    &self,
    slot: &mut Option<tauri_runtime_wry::wry::native_reader_test::ReaderTestBinding>,
  ) -> Result<(), tauri_runtime_wry::wry::native_response::NativeResponseError> {
    if slot.is_some() {
      return Err(tauri_runtime_wry::wry::native_response::NativeResponseError::Closed);
    }
    let taken = self
      .input
      .bind_channel(self.matched.callback, 0, &mut |value| {
        if let Some(binding) = value
          .downcast_mut::<Option<tauri_runtime_wry::wry::native_reader_test::ReaderTestBinding>>()
        {
          *slot = binding.take();
        }
      });
    if taken && slot.is_some() {
      Ok(())
    } else {
      Err(tauri_runtime_wry::wry::native_response::NativeResponseError::Closed)
    }
  }
}

#[cfg(all(target_os = "macos", feature = "wry"))]
pub(crate) struct ReaderTestInvokeBinding {
  claimed: std::sync::atomic::AtomicBool,
  present: bool,
  binding:
    std::cell::UnsafeCell<Option<tauri_runtime_wry::wry::native_reader_test::ReaderTestBinding>>,
}
#[cfg(all(target_os = "macos", feature = "wry"))]
impl ReaderTestInvokeBinding {
  pub(crate) fn new(
    binding: Option<tauri_runtime_wry::wry::native_reader_test::ReaderTestBinding>,
  ) -> Self {
    Self {
      claimed: std::sync::atomic::AtomicBool::new(false),
      present: binding.is_some(),
      binding: std::cell::UnsafeCell::new(binding),
    }
  }
  pub(crate) fn is_present(&self) -> bool {
    self.present && !self.claimed.load(std::sync::atomic::Ordering::Acquire)
  }
  pub(crate) fn with_paid_slot<T>(
    &self,
    f: impl FnOnce(&mut Option<tauri_runtime_wry::wry::native_reader_test::ReaderTestBinding>) -> T,
  ) -> Option<T> {
    use std::sync::atomic::Ordering;
    self
      .claimed
      .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
      .ok()?;
    let slot = unsafe { &mut *self.binding.get() };
    let result = f(slot);
    // Known pre-constructor refusal preserves the exact capsule and reopens
    // its private one-shot; committed/unknown ownership can never be reclaimed.
    if slot.is_some() {
      self.claimed.store(false, Ordering::Release);
    }
    Some(result)
  }
}
// SAFETY: Atomic claim gives exclusive Option access; Drop has exclusive self.
// The actual binding is Send and exposes no off-UI WK/NSURL operation.
#[cfg(all(target_os = "macos", feature = "wry"))]
unsafe impl Sync for ReaderTestInvokeBinding {}

#[cfg(all(target_os = "macos", feature = "wry"))]
impl std::fmt::Debug for ReaderTestInvokeBinding {
  fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    formatter.write_str("ReaderTestInvokeBinding")
  }
}

#[cfg(all(target_os = "macos", feature = "wry"))]
pub(crate) struct ReaderTestInvokeChannel {
  claimed: std::sync::atomic::AtomicBool,
  channel: std::cell::UnsafeCell<Option<super::Channel<super::InvokeResponseBody>>>,
}
#[cfg(all(target_os = "macos", feature = "wry"))]
impl ReaderTestInvokeChannel {
  pub(crate) fn new(channel: Option<super::Channel<super::InvokeResponseBody>>) -> Self {
    Self {
      claimed: std::sync::atomic::AtomicBool::new(false),
      channel: std::cell::UnsafeCell::new(channel),
    }
  }
  pub(crate) fn take<T>(&self, callback: u32) -> Option<super::Channel<T>> {
    use std::sync::atomic::Ordering;
    self
      .claimed
      .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
      .ok()?;
    let slot = unsafe { &mut *self.channel.get() };
    if slot.as_ref().is_none_or(|channel| channel.id() != callback) {
      self.claimed.store(false, Ordering::Release);
      return None;
    }
    slot.take().map(super::Channel::reader_test_into_send)
  }
}
// SAFETY: same atomic once claim serializes Option access, exclusive Drop owns
// the slot. The actual Channel already owns its original-paid CFSource cleanup.
#[cfg(all(target_os = "macos", feature = "wry"))]
unsafe impl Sync for ReaderTestInvokeChannel {}
#[cfg(all(target_os = "macos", feature = "wry"))]
impl std::fmt::Debug for ReaderTestInvokeChannel {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str("ReaderTestInvokeChannel")
  }
}

/// Fixed metadata input borrowed before the ordinary decoder. Its constructor
/// stays source-private; only true key/local root/Window ACL may create it.
#[cfg(all(target_os = "macos", feature = "wry"))]
pub struct NativeReaderMetadataContext<'a, R: Runtime> {
  pub(crate) webview: &'a Webview<R>,
  pub(crate) input: &'a dyn tauri_runtime::webview::ReaderTestBorrowedInput,
  pub(crate) matched: super::borrowed_reader_channel::FixedReaderMetadataMatch,
}
#[cfg(all(target_os = "macos", feature = "wry"))]
impl<R: Runtime> NativeReaderMetadataContext<'_, R> {
  pub fn webview(&self) -> &Webview<R> {
    self.webview
  }
  pub fn matches_open(&self, actual: &str) -> bool {
    self.matched.matches_open(self.input, actual)
  }
  pub fn matches_operation(&self, actual: &str) -> bool {
    self.matched.matches_operation(self.input, actual)
  }
  pub fn phase(&self) -> Option<tauri_runtime_wry::wry::native_reader_test::ReaderTestPhase> {
    self.matched.phase()
  }
  /// Borrowed explicit native fault selector; no Task or Source is minted.
  pub fn withhold_dispatch_ack(&self)->bool {self.matched.withhold_dispatch_ack()}

  pub fn promise_callbacks(&self) -> (u32, u32) {
    (self.matched.promise, self.matched.error)
  }
  pub fn channel_id(&self) -> super::JavaScriptChannelId {
    super::JavaScriptChannelId(super::CallbackFn(self.matched.callback()))
  }
  pub fn bind_channel(
    &self,
    slot: &mut Option<tauri_runtime_wry::wry::native_reader_test::ReaderTestBinding>,
  ) -> Result<(), tauri_runtime_wry::wry::native_response::NativeResponseError> {
    use tauri_runtime_wry::wry::native_response::NativeResponseError as E;
    if slot.is_some() {
      return Err(E::Closed);
    }
    let taken = self
      .input
      .bind_channel(self.matched.callback(), 0, &mut |value| {
        if let Some(binding) = value
          .downcast_mut::<Option<tauri_runtime_wry::wry::native_reader_test::ReaderTestBinding>>()
        {
          *slot = binding.take();
        }
      });
    if taken && slot.is_some() {
      Ok(())
    } else {
      Err(E::Closed)
    }
  }
}

/// Fixed before-owned native source selector. It remains unregistered until
/// its actual input, push/Reached/Release/retirement cohorts are qualified.
#[cfg(all(target_os = "macos", feature = "wry"))]
pub struct NativeReaderMetadataInput<R: Runtime> {
  pub command: &'static str,
  pub prepare: for<'a> fn(
    NativeReaderMetadataContext<'a, R>,
  ) -> Option<
    tauri_runtime_wry::wry::native_reader_metadata_input::ReaderMetadataInputOutcome,
  >,
}
#[cfg(all(target_os = "macos", feature = "wry"))]
impl<R: Runtime> NativeReaderMetadataContext<'_, R> {
  #[cfg(feature = "native-reader-test-oracle")]
  pub fn observe_before_owned_fixture(&self) {
    self.input.observe_metadata_fixture();
  }
  #[cfg(feature = "native-reader-test-oracle")]
  pub fn probe_foreign_metadata_visitor(&self) -> bool {
    !self.input.handoff_metadata(&mut |target| {
      if let Some(slot) = target.downcast_mut::<Option<u8>>() {
        *slot = Some(1);
      }
    })
  }
  pub fn channel_callback(&self) -> u32 {
    self.matched.callback()
  }
  pub fn recipient_current(&self) -> bool {
    self
      .webview
      .permits_borrowed_reader_channel(self.input, "dispatch_format_operation")
  }
}

/// Authenticated borrowed release on the FIRST selected WK message. No owned
/// request/URI/JSON is built, and this context is never a financial witness.
#[cfg(all(target_os = "macos", feature = "wry"))]
pub struct NativeReaderReleaseContext<'a, R: Runtime> {
  pub(crate) webview: &'a Webview<R>,
  pub(crate) input: &'a dyn tauri_runtime::webview::ReaderTestBorrowedInput,
  pub(crate) matched: super::borrowed_reader_channel::FixedReaderReleaseMatch,
}
#[cfg(all(target_os = "macos", feature = "wry"))]
impl<R: Runtime> NativeReaderReleaseContext<'_, R> {
  pub fn webview(&self) -> &Webview<R> {
    self.webview
  }
  pub fn matches_job(&self, job: &str) -> bool {
    self.matched.matches_job(self.input, job)
  }
  pub fn matches_echo(
    &self,
    echo: tauri_runtime_wry::wry::native_reader_test_channel_source::ReaderTestEchoView<'_>,
  ) -> bool {
    self.matched.matches_echo(self.input, echo)
  }
  pub fn callbacks(&self) -> (u32, u32) {
    (self.matched.promise, self.matched.error)
  }
  pub fn abort(&self) -> bool {
    self.matched.abort
  }
}
/// Remains unregistered until complete source/caller/native qualification.
#[cfg(all(target_os = "macos", feature = "wry"))]
pub struct NativeReaderReleaseInput<R: Runtime> {
  pub command: &'static str,
  pub prepare: for<'a> fn(
    NativeReaderReleaseContext<'a, R>,
  ) -> Option<
    tauri_runtime_wry::wry::native_reader_metadata_input::ReaderMetadataInputOutcome,
  >,
}

/// Borrowed finite result action. Selector bytes never become payment authority.
#[cfg(all(target_os = "macos", feature = "wry"))]
pub struct NativeHttpInvokeContext<'a, R: Runtime> {
  pub(crate) webview: &'a Webview<R>,
  pub(crate) input: &'a dyn tauri_runtime::webview::NativeHttpBorrowedInput,
  pub(crate) matched: NativeHttpResultMatch<'a>,
}
#[cfg(all(target_os = "macos", feature = "wry"))]
impl<R: Runtime> NativeHttpInvokeContext<'_, R> {
  pub fn webview(&self) -> &Webview<R> {
    self.webview
  }
  pub fn command(&self) -> &'static str {
    self.matched.command()
  }
  pub fn projection_operation(&self) -> Option<&str> {
    self.matched.operation
  }
  pub fn projection_payload(&self) -> Option<&[u8]> {
    self.matched.payload
  }
  pub fn job_id(&self) -> &str {
    self.matched.job
  }
  pub fn evidence_chunk(&self) -> Option<u32> {
    self.matched.chunk
  }
  pub fn original_uri_len(&self) -> usize {
    self.input.uri_len()
  }
  pub fn original_uri_ascii(&self, index: usize) -> Option<u8> {
    self.input.uri_ascii(index)
  }
  pub fn actual_protocol_handler_layout(&self) -> std::alloc::Layout {
    self.input.handler_layout()
  }
}
#[cfg(all(target_os = "macos", feature = "wry"))]
#[path = "borrowed_http_result.rs"]
mod borrowed_http_result;
#[cfg(all(target_os = "macos", feature = "wry"))]
pub(crate) use borrowed_http_result::{NativeHttpResultMatch, borrowed_http_result};

/// Exact native framework invoices carried by the SAME existing Controller.
/// This enum is process-only and is never serialized or accepted from IPC.
#[cfg(all(target_os = "macos", feature = "wry"))]
pub enum NativeHttpTransportLoan {
  Framework(tauri_runtime::native_response::NativeResponseReservation),
  Backend(tauri_runtime_wry::wry::native_response::NativeResponseReservation),
}
#[cfg(all(target_os = "macos", feature = "wry"))]
impl NativeHttpTransportLoan {
  pub fn take_source(source: &mut dyn std::any::Any) -> Option<Self> {
    if let Some(slot) =
      source.downcast_mut::<Option<tauri_runtime::native_response::NativeResponseReservation>>()
    {
      return slot.take().map(Self::Framework);
    }
    source
      .downcast_mut::<Option<tauri_runtime_wry::wry::native_response::NativeResponseReservation>>()?
      .take()
      .map(Self::Backend)
  }
  pub fn poison_original(&self) {
    match self {
      Self::Framework(loan) => loan.poison_original(),
      Self::Backend(loan) => loan.poison_original(),
    }
  }
}

#[cfg(all(target_os = "macos", feature = "wry"))]
pub use tauri_runtime::webview::{
  NativeHttpPreparation, NativeHttpPrepared, UriSchemeProtocolResponse as NativeHttpResponse,
};

/// Pure source quantities of the selected runtime bridge; no native owner.
#[cfg(all(target_os = "macos", feature = "wry"))]
pub use tauri_runtime_wry::{
  native_retained_http_source_layouts,
  native_retained_response_bridge_source_layouts,
};

/// Component-only actual bridge, absent from production/default exports.
#[cfg(all(target_os = "macos", feature = "wry", feature = "native-reader-test-oracle"))]
#[doc(hidden)]
pub use tauri_runtime_wry::native_retained_financial_bridge;
