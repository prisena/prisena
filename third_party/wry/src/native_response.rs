//! Source-owned native response custody. Syntax/traits create no account or
//! source authority. A selected caller must supply its genuine original payer.
use std::{alloc::Layout, fmt, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeResponseError {
  Capacity,
  Closed,
  Invariant,
}

/// Move-only original payment. Unknown physical retirement poisons that same
/// original; implementations must not mint credit from wire descriptors.
/// Test-only source constructor observations; these never issue currency,
/// admission or Source authority. The feature is absent from product builds.
#[cfg(feature = "native-reader-test-oracle")]
#[derive(Clone, Copy)]
pub enum NativeConstructorObservation {
  /// Real payment already exists, immediately before its actual heap ctor.
  Begin {
    /// Exact complete requested layout.
    layout: Layout,
  },
  /// Same constructor has returned its actual allocation identity.
  Bind {
    /// Diagnostic identity only, not ownership or currency.
    pointer: usize,
    /// Same exact requested layout.
    layout: Layout,
  },
  /// Paid logical stack/control span; never an actual System-free receipt.
  NonHeapSpan {
    /// Exact actual span type.
    layout: Layout,
  },
  /// Ordinary owner predates the payment and is adopted before first use.
  Adopt {
    /// Diagnostic identity, never raw Arc ownership.
    pointer: usize,
    /// Exact selected old allocation layout.
    layout: Layout,
  },
}
pub trait NativeResponseLoan: Send + Sync + 'static {
  /// Test-only observation of this SAME original loan's actual destination.
  /// Implementations must allocate nothing and may not retain/dereference the
  /// diagnostic pointer. Default/product builds contain no pointer hook.
  #[cfg(feature = "native-reader-test-oracle")]
  fn observe_constructor(&self, _event: NativeConstructorObservation) {}

  fn poison_original(&self);
}
/// Reservations come from the actual current or its prior finite future
/// escrow. This interface cannot reopen a sealed current or import an amount.
pub trait NativeResponsePayer: Send + Sync + 'static {
  type Loan: NativeResponseLoan;
  fn reserve(&self, requested: Layout, ipc_bytes: usize)
  -> Result<Self::Loan, NativeResponseError>;
  fn poison_original(&self);
}
/// A genuine already-owned outcome. There is no Vec/opaque Arc blanket impl,
/// raw ownership export or implicit serialization implementation.
pub trait NativeResponseOwner: Send + Sync + 'static {
  #[cfg(target_os = "macos")]
  fn reader_test_channel_scope(
    &self,
  ) -> Option<&dyn crate::native_reader_test_channel_source::ReaderTestChannelScope> {
    None
  }
  fn borrow_bytes(&self) -> &[u8];
  /// Actual owned original request URI and fixed response disposition. An
  /// absent value keeps native UI dispatch closed; no URL is reconstructed.
  fn native_metadata(&self) -> Option<NativeResponseMetadata<'_>> {
    None
  }
}
/// Closed native HTTP result grammar; no arbitrary header map or JSON-in-JSON.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeResponseOutcome {
  RawOk,
  JsonOk,
  JsonError,
}
/// Borrowed actual source-owned input. Its owner is held by this same carrier.
#[derive(Clone, Copy, Debug)]
pub struct NativeResponseMetadata<'a> {
  pub uri: &'a str,
  pub outcome: NativeResponseOutcome,
}

trait ErasedLoan: Send + Sync {
  #[cfg(feature = "native-reader-test-oracle")]
  fn observe_destination(&self, event: NativeConstructorObservation);
  fn poison(&self);
  fn destroy(self: Box<Self>);
}
struct Loan<L: NativeResponseLoan>([Option<L>; 2]);
#[allow(clippy::boxed_local)]
#[inline(never)]
fn unbox<T>(value: Box<T>) -> T {
  *value
}
impl<L: NativeResponseLoan> ErasedLoan for Loan<L> {
  #[cfg(feature = "native-reader-test-oracle")]
  fn observe_destination(&self, event: NativeConstructorObservation) {
    if let Some(destination) = &self.0[0] {
      destination.observe_constructor(event);
    }
  }
  fn poison(&self) {
    for original in self.0.iter().flatten() {
      original.poison_original();
    }
  }
  fn destroy(self: Box<Self>) {
    let mut value = unbox(self); // actual Box backing is gone first
    for original in value.0.iter_mut().filter_map(Option::take) {
      if std::thread::panicking() {
        original.poison_original();
        std::mem::forget(original);
      } else {
        drop(original);
      }
    }
  }
}
/// Opaque same-original reservation including the paid erasure shell itself.
/// It owns no body or payer back-edge and cannot be cloned or decoded.
pub struct NativeResponseReservation(Option<Box<dyn ErasedLoan>>);
impl NativeResponseReservation {
  /// Quote both the actual destination and this existing erasure shell before
  /// either constructor. The source callback must return genuine SAME-current
  /// loans; this function creates no account, amount importer or allowance.
  pub fn from_source<L: NativeResponseLoan>(
    requested: Layout,
    ipc: usize,
    mut reserve: impl FnMut(Layout, usize) -> Result<L, NativeResponseError>,
  ) -> Result<Self, NativeResponseError> {
    if ipc > requested.size() {
      return Err(NativeResponseError::Capacity);
    }
    let destination = reserve(requested, ipc)?;
    let shell = reserve(Layout::new::<Loan<L>>(), 0)?;
    Ok(Self(Some(Box::new(Loan([Some(destination), Some(shell)])))))
  }

  /// Test feature only: bind a real constructor to its existing original
  /// destination loan, recursively through paid erasure shells.
  #[cfg(feature = "native-reader-test-oracle")]
  pub fn observe_constructor(&self, event: NativeConstructorObservation) {
    <Self as NativeResponseLoan>::observe_constructor(self, event);
  }

  /// Actual fee-box identity for the independent System oracle only.
  #[cfg(any(test, all(target_os = "macos", feature = "native-reader-test-oracle")))]
  pub fn test_backing_identity(&self) -> (usize, Layout) {
    let value = self.0.as_deref().expect("live original reservation");
    (
      value as *const dyn ErasedLoan as *const () as usize,
      Layout::for_value(value),
    )
  }
  pub fn poison_original(&self) {
    if let Some(value) = self.0.as_deref() {
      value.poison();
    }
  }
}
impl Drop for NativeResponseReservation {
  fn drop(&mut self) {
    if let Some(value) = self.0.take() {
      value.destroy();
    }
  }
}
impl NativeResponseLoan for NativeResponseReservation {
  #[cfg(feature = "native-reader-test-oracle")]
  fn observe_constructor(&self, event: NativeConstructorObservation) {
    if let Some(loan) = self.0.as_deref() {
      loan.observe_destination(event);
    }
  }

  fn poison_original(&self) {
    self.poison_original();
  }
}

trait ErasedBody: Send + Sync {
  #[cfg(feature = "native-reader-test-oracle")]
  fn observe_arc(&self, event: NativeConstructorObservation);
  #[cfg(target_os = "macos")]
  fn reader_test_channel_scope(
    &self,
  ) -> Option<&dyn crate::native_reader_test_channel_source::ReaderTestChannelScope>;
  fn bytes(&self) -> &[u8];
  fn metadata(&self) -> Option<NativeResponseMetadata<'_>>;
  fn reserve(
    &self,
    layout: Layout,
    ipc: usize,
  ) -> Result<NativeResponseReservation, NativeResponseError>;
  fn poison(&self);
  fn seal_future_admission(&mut self) -> Result<(), NativeResponseError>;
  fn destroy(self: Box<Self>);
}
struct Body<T: NativeResponseOwner, P: NativeResponsePayer> {
  owner: Option<T>,
  payer: Option<P>,
  loans: [Option<P::Loan>; 2],
}
impl<T: NativeResponseOwner, P: NativeResponsePayer> ErasedBody for Body<T, P> {
  #[cfg(feature = "native-reader-test-oracle")]
  fn observe_arc(&self, event: NativeConstructorObservation) {
    if let Some(loan) = &self.loans[0] {
      loan.observe_constructor(event);
    }
  }

  #[cfg(target_os = "macos")]
  fn reader_test_channel_scope(
    &self,
  ) -> Option<&dyn crate::native_reader_test_channel_source::ReaderTestChannelScope> {
    self
      .owner
      .as_ref()
      .and_then(NativeResponseOwner::reader_test_channel_scope)
  }
  fn bytes(&self) -> &[u8] {
    self
      .owner
      .as_ref()
      .expect("live native owner")
      .borrow_bytes()
  }
  fn metadata(&self) -> Option<NativeResponseMetadata<'_>> {
    self
      .owner
      .as_ref()
      .and_then(NativeResponseOwner::native_metadata)
  }
  fn reserve(
    &self,
    requested: Layout,
    ipc: usize,
  ) -> Result<NativeResponseReservation, NativeResponseError> {
    if ipc > requested.size() {
      return Err(NativeResponseError::Capacity);
    }
    let payer = self.payer.as_ref().ok_or(NativeResponseError::Closed)?;
    // These are two actual separate allocation requests, never an estimated
    // padded sum or a descriptor-created budget. Each is paid before its use.
    let destination = payer.reserve(requested, ipc)?;
    let shell = payer.reserve(Layout::new::<Loan<P::Loan>>(), 0)?;
    #[cfg(feature = "native-reader-test-oracle")]
    shell.observe_constructor(NativeConstructorObservation::Begin {
      layout: Layout::new::<Loan<P::Loan>>(),
    });
    let loan = Box::new(Loan([Some(destination), Some(shell)]));
    #[cfg(feature = "native-reader-test-oracle")]
    loan.0[1]
      .as_ref()
      .expect("actual shell loan")
      .observe_constructor(NativeConstructorObservation::Bind {
        pointer: std::ptr::from_ref(&*loan) as usize,
        layout: Layout::new::<Loan<P::Loan>>(),
      });
    Ok(NativeResponseReservation(Some(loan)))
  }
  fn poison(&self) {
    if let Some(payer) = &self.payer {
      payer.poison_original();
    }
    for loan in self.loans.iter().flatten() {
      loan.poison_original();
    }
  }
  fn seal_future_admission(&mut self) -> Result<(), NativeResponseError> {
    let payer = self.payer.take().ok_or(NativeResponseError::Closed)?;
    if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(payer))) {
      // Keep the actual original obligations if a source finalizer is unknown.
      self.poison();
      std::panic::resume_unwind(panic);
    }
    Ok(())
  }
  fn destroy(self: Box<Self>) {
    let mut body = unbox(self); // actual erased Box frees before its loans
    let original = std::mem::take(&mut body.loans);
    let destroyed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
      drop(body.owner.take());
      drop(body.payer.take());
    }));
    if let Err(panic) = destroyed {
      for original in original.into_iter().flatten() {
        original.poison_original();
        std::mem::forget(original);
      }
      std::panic::resume_unwind(panic);
    }
    if std::thread::panicking() {
      for original in original.into_iter().flatten() {
        original.poison_original();
        std::mem::forget(original);
      }
    } else {
      drop(original);
    }
  }
}
struct Inner {
  body: Option<Box<dyn ErasedBody>>,
}
/// The only physical Arc is private and sized. Clone merely increments its
/// existing strong count. No Weak/raw Arc or plain-byte conversion is exposed.
pub struct NativeOwnedResponseBody(Option<Arc<Inner>>);
impl Clone for NativeOwnedResponseBody {
  fn clone(&self) -> Self {
    Self(Some(Arc::clone(
      self.0.as_ref().expect("live native response"),
    )))
  }
}
impl fmt::Debug for NativeOwnedResponseBody {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str("NativeOwnedResponseBody")
  }
}
impl PartialEq for NativeOwnedResponseBody {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(
      self.0.as_ref().expect("live native response"),
      other.0.as_ref().expect("live native response"),
    )
  }
}
impl Eq for NativeOwnedResponseBody {}
impl NativeOwnedResponseBody {
  /// Actual sealed source quantities, never payer/source authority. The
  /// constructor below consumes these same concrete Arc/Body<T,P> types.
  pub fn construction_layouts<T: NativeResponseOwner, P: NativeResponsePayer>()
  -> Result<[Layout; 2], NativeResponseError> {
    let arc = Layout::new::<[usize; 2]>()
      .extend(Layout::new::<Inner>())
      .map_err(|_| NativeResponseError::Capacity)?
      .0
      .pad_to_align();
    Ok([arc, Layout::new::<Body<T, P>>()])
  }
  /// Exact erasure Box of the concrete source loan type; quantities only.
  pub fn reservation_shell_layout<L: NativeResponseLoan>() -> Layout {
    Layout::new::<Loan<L>>()
  }
  #[cfg(target_os = "macos")]
  pub(crate) fn reader_test_channel_scope(
    &self,
  ) -> Option<&dyn crate::native_reader_test_channel_source::ReaderTestChannelScope> {
    self
      .0
      .as_deref()
      .and_then(|inner| inner.body.as_deref())
      .and_then(ErasedBody::reader_test_channel_scope)
  }
  pub fn new<T: NativeResponseOwner, P: NativeResponsePayer>(
    owner: T,
    payer: P,
  ) -> Result<Self, (NativeResponseError, T, P)> {
    let arc_layout = Layout::new::<[usize; 2]>().extend(Layout::new::<Inner>());
    let Ok((arc_layout, _)) = arc_layout else {
      return Err((NativeResponseError::Capacity, owner, payer));
    };
    let arc_loan = match payer.reserve(arc_layout.pad_to_align(), 0) {
      Ok(original) => original,
      Err(error) => return Err((error, owner, payer)),
    };
    let box_loan = match payer.reserve(Layout::new::<Body<T, P>>(), 0) {
      Ok(original) => original,
      Err(error) => return Err((error, owner, payer)),
    };
    // Both exact source-controlled shells are paid before construction.
    #[cfg(feature = "native-reader-test-oracle")]
    box_loan.observe_constructor(NativeConstructorObservation::Begin {
      layout: Layout::new::<Body<T, P>>(),
    });
    let body = Box::new(Body {
      owner: Some(owner),
      payer: Some(payer),
      loans: [Some(arc_loan), Some(box_loan)],
    });
    #[cfg(feature = "native-reader-test-oracle")]
    {
      body.loans[1]
        .as_ref()
        .expect("actual body Box loan")
        .observe_constructor(NativeConstructorObservation::Bind {
          pointer: std::ptr::from_ref(&*body) as usize,
          layout: Layout::new::<Body<T, P>>(),
        });
      body.loans[0]
        .as_ref()
        .expect("actual body Arc loan")
        .observe_constructor(NativeConstructorObservation::Begin {
          layout: arc_layout.pad_to_align(),
        });
    }
    let arc = Arc::new(Inner { body: Some(body) });
    #[cfg(feature = "native-reader-test-oracle")]
    {
      let offset = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<Inner>())
        .expect("already quoted Arc")
        .1;
      arc
        .body
        .as_deref()
        .expect("actual body")
        .observe_arc(NativeConstructorObservation::Bind {
          pointer: Arc::as_ptr(&arc) as usize - offset,
          layout: arc_layout.pad_to_align(),
        });
    }
    Ok(Self(Some(arc)))
  }
  /// Exact allocation identities for the independent System oracle only.
  #[cfg(any(test, all(target_os = "macos", feature = "native-reader-test-oracle")))]
  pub fn test_backing_identities(&self) -> [(usize, Layout); 2] {
    let arc = self.0.as_ref().expect("live native response");
    let (arc_layout, offset) = Layout::new::<[usize; 2]>()
      .extend(Layout::new::<Inner>())
      .unwrap();
    let data = Arc::as_ptr(arc) as usize;
    let body = arc.body.as_deref().expect("live native body");
    [
      (data - offset, arc_layout.pad_to_align()),
      (
        body as *const dyn ErasedBody as *const () as usize,
        Layout::for_value(body),
      ),
    ]
  }
  pub fn borrow_bytes(&self) -> &[u8] {
    self
      .0
      .as_deref()
      .and_then(|inner| inner.body.as_deref())
      .expect("live native response")
      .bytes()
  }
  /// Borrow source-owned URI metadata without allocating or erasing custody.
  pub fn native_metadata(&self) -> Option<NativeResponseMetadata<'_>> {
    self
      .0
      .as_deref()
      .and_then(|v| v.body.as_deref())
      .and_then(ErasedBody::metadata)
  }
  pub fn reserve_future(
    &self,
    requested: Layout,
    ipc: usize,
  ) -> Result<NativeResponseReservation, NativeResponseError> {
    self
      .0
      .as_deref()
      .and_then(|inner| inner.body.as_deref())
      .ok_or(NativeResponseError::Invariant)?
      .reserve(requested, ipc)
  }
  /// Seal a uniquely owned, already prepaid named native body before sharing
  /// it with a deferred metadata alias. Existing loans/backing stay unchanged;
  /// removing its payer prevents both later controlled allocation and a strong
  /// event-payer/control back-edge. This creates no escrow or native-free fact.
  pub fn seal_future_admission(&mut self) -> Result<(), NativeResponseError> {
    let inner = self
      .0
      .as_mut()
      .and_then(Arc::get_mut)
      .ok_or(NativeResponseError::Closed)?;
    inner
      .body
      .as_deref_mut()
      .ok_or(NativeResponseError::Closed)?
      .seal_future_admission()
  }
  pub fn poison_original(&self) {
    if let Some(body) = self.0.as_deref().and_then(|inner| inner.body.as_deref()) {
      body.poison();
    }
  }
  /// An unqualified native/fallback path cannot claim native physical free.
  /// Preserve the genuine owner and debt; selected callers remain closed.
  pub fn retain_unqualified(self) {
    self.poison_original();
    std::mem::forget(self);
  }
}
impl Drop for NativeOwnedResponseBody {
  fn drop(&mut self) {
    let Some(arc) = self.0.take() else {
      return;
    };
    if std::thread::panicking() {
      if let Some(body) = arc.body.as_deref() {
        body.poison();
      }
      std::mem::forget(arc);
      return;
    }
    if let Some(mut inner) = Arc::into_inner(arc) {
      // No Weak escapes: ArcInner has physically freed before Some(T).
      let body = inner.body.take();
      drop(inner);
      if let Some(body) = body {
        body.destroy();
      }
    }
  }
}

/// Exact, move-only proof of one source-enumerated ordinary callback Box before
/// its first HDFS native use. It is not an arbitrary input/map adoption token.
pub struct OrdinaryCallbackOrigin {
  layout: Layout,
}
impl OrdinaryCallbackOrigin {
  /// # Safety
  /// Caller is the actual selected framework input constructor, before any
  /// HDFS-owned use, with complete concrete closure/captured-owner census.
  /// Every controlled nested owner has its own prior-payment/free boundary.
  pub unsafe fn from_source_callback<C: ?Sized>(callback: &C) -> Self {
    Self {
      layout: Layout::for_value(callback),
    }
  }
}
/// Refusal preserves the real ordinary callback and genuine argument unchanged.
pub struct CallbackRefused<C: ?Sized, A> {
  pub error: NativeResponseError,
  pub callback: Box<C>,
  pub argument: A,
  pub origin: OrdinaryCallbackOrigin,
}
#[inline(never)]
fn consume_callback<C: FnOnce(A) + ?Sized, A>(callback: Box<C>, argument: A) {
  callback(argument);
} // actual Box/captured Rust owners gone before this function returns
/// Adopt only the exact selected ordinary callback before its FIRST native use.
/// This function creates no allowance and never converts the body into bytes.
///
/// # Safety
/// origin must be minted by its real source constructor with complete nested
/// owner provenance; the selected native caller/ordinary-input cohort is checked.
pub unsafe fn invoke_ordinary_callback<C: FnOnce(A) + ?Sized, A>(
  callback: Box<C>,
  origin: OrdinaryCallbackOrigin,
  argument: A,
  payer: &NativeOwnedResponseBody,
) -> Result<(), CallbackRefused<C, A>> {
  if Layout::for_value(&*callback) != origin.layout {
    return Err(CallbackRefused {
      error: NativeResponseError::Invariant,
      callback,
      argument,
      origin,
    });
  }
  let fee = match payer.reserve_future(origin.layout, 0) {
    Ok(fee) => fee,
    Err(error) => {
      return Err(CallbackRefused {
        error,
        callback,
        argument,
        origin,
      });
    }
  };
  #[cfg(feature = "native-reader-test-oracle")]
  fee.observe_constructor(NativeConstructorObservation::Adopt {
    pointer: std::ptr::from_ref(&*callback).cast::<()>() as usize,
    layout: origin.layout,
  });
  // Protect complete actual custody BEFORE a callback or poison hook can panic.
  let fee = std::mem::ManuallyDrop::new(fee);
  let payer = std::mem::ManuallyDrop::new(payer.clone());
  if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
    consume_callback(callback, argument)
  })) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| payer.poison_original()));
    std::panic::resume_unwind(panic);
  }
  drop(std::mem::ManuallyDrop::into_inner(fee));
  drop(std::mem::ManuallyDrop::into_inner(payer));
  Ok(())
}

/// Actual fixed controlled destinations of the public native retained response.
/// Source measurements only; opaque system metadata remains ADR-0267 residual.
#[cfg(target_os = "macos")]
pub fn retained_ui_source_requests() -> Result<[(Layout, usize); 4], NativeResponseError> {
  crate::native_ui_response::source_requests()
}
/// Exact Wry erasure shell for the actual Inputs-owner payer.
#[cfg(target_os = "macos")]
pub fn retained_ui_reservation_shell_layout() -> Layout {
  NativeOwnedResponseBody::reservation_shell_layout::<NativeResponseReservation>()
}
/// Existing native HTTP registry, callback span and callback Box destinations.
/// This returns actual source types and creates no callback or registry entry.
#[cfg(target_os = "macos")]
pub fn retained_http_source_layouts() -> [Layout; 3] {
  crate::wkwebview::native_retained_http_source_layouts()
}

/// Same-source native component test entries; no product ABI or source authority.
#[cfg(all(target_os = "macos", feature = "native-reader-test-oracle"))]
#[doc(hidden)]
#[path = "native_retained_financial.rs"]
pub mod financial;
