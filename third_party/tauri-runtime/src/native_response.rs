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
pub trait NativeResponseLoan: Send + Sync + 'static {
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

  /// Actual fee-box identity for the independent System oracle only.
  #[cfg(test)]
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
  fn poison_original(&self) {
    self.poison_original();
  }
}

trait ErasedBody: Send + Sync {
  fn bytes(&self) -> &[u8];
  fn metadata(&self) -> Option<NativeResponseMetadata<'_>>;
  fn reserve(
    &self,
    layout: Layout,
    ipc: usize,
  ) -> Result<NativeResponseReservation, NativeResponseError>;
  fn poison(&self);
  fn destroy(self: Box<Self>);
}
struct Body<T: NativeResponseOwner, P: NativeResponsePayer> {
  owner: Option<T>,
  payer: Option<P>,
  loans: [Option<P::Loan>; 2],
}
impl<T: NativeResponseOwner, P: NativeResponsePayer> ErasedBody for Body<T, P> {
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
    let payer = self.payer.as_ref().ok_or(NativeResponseError::Invariant)?;
    // These are two actual separate allocation requests, never an estimated
    // padded sum or a descriptor-created budget. Each is paid before its use.
    let destination = payer.reserve(requested, ipc)?;
    let shell = payer.reserve(Layout::new::<Loan<P::Loan>>(), 0)?;
    Ok(NativeResponseReservation(Some(Box::new(Loan([
      Some(destination),
      Some(shell),
    ])))))
  }
  fn poison(&self) {
    if let Some(payer) = &self.payer {
      payer.poison_original();
    }
    for loan in self.loans.iter().flatten() {
      loan.poison_original();
    }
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
  /// Actual private Arc and concrete erased Body types used by `new` below.
  /// This source-only measurement constructs no owner, payer or authority.
  pub fn construction_layouts<T: NativeResponseOwner, P: NativeResponsePayer>()
  -> Result<[Layout; 2], NativeResponseError> {
    let arc = Layout::new::<[usize; 2]>()
      .extend(Layout::new::<Inner>())
      .map_err(|_| NativeResponseError::Capacity)?
      .0
      .pad_to_align();
    Ok([arc, Layout::new::<Body<T, P>>()])
  }
  /// Exact erasure Box for a real source loan type; quantities only.
  pub fn reservation_shell_layout<L: NativeResponseLoan>() -> Layout {
    Layout::new::<Loan<L>>()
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
    let body = Box::new(Body {
      owner: Some(owner),
      payer: Some(payer),
      loans: [Some(arc_loan), Some(box_loan)],
    });
    Ok(Self(Some(Arc::new(Inner { body: Some(body) }))))
  }
  /// Exact allocation identities for the independent System oracle only.
  #[cfg(test)]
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
