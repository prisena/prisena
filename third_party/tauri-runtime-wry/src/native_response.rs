//! Typed bridge, never an amount importer or plain Vec/Cow conversion.
use std::alloc::Layout;
use tauri_runtime::native_response as original;
use wry::native_response as native;
struct Body(original::NativeOwnedResponseBody);
impl native::NativeResponseOwner for Body {
  fn borrow_bytes(&self) -> &[u8] {
    self.0.borrow_bytes()
  }
  fn native_metadata(&self) -> Option<native::NativeResponseMetadata<'_>> {
    self
      .0
      .native_metadata()
      .map(|v| native::NativeResponseMetadata {
        uri: v.uri,
        outcome: match v.outcome {
          original::NativeResponseOutcome::RawOk => native::NativeResponseOutcome::RawOk,
          original::NativeResponseOutcome::JsonOk => native::NativeResponseOutcome::JsonOk,
          original::NativeResponseOutcome::JsonError => native::NativeResponseOutcome::JsonError,
        },
      })
  }
}
struct Payer(original::NativeOwnedResponseBody);
struct Loan(original::NativeResponseReservation);
impl native::NativeResponseLoan for Loan {
  fn poison_original(&self) {
    self.0.poison_original();
  }
}
impl native::NativeResponsePayer for Payer {
  type Loan = Loan;
  fn reserve(&self, layout: Layout, ipc: usize) -> Result<Loan, native::NativeResponseError> {
    self
      .0
      .reserve_future(layout, ipc)
      .map(Loan)
      .map_err(|error| match error {
        original::NativeResponseError::Capacity => native::NativeResponseError::Capacity,
        original::NativeResponseError::Closed => native::NativeResponseError::Closed,
        original::NativeResponseError::Invariant => native::NativeResponseError::Invariant,
      })
  }
  fn poison_original(&self) {
    self.0.poison_original();
  }
}
pub(crate) fn bridge(
  body: original::NativeOwnedResponseBody,
) -> Result<native::NativeOwnedResponseBody, original::NativeOwnedResponseBody> {
  // This clone is only an existing private physical Arc count, no allocation.
  let payer = Payer(body.clone());
  native::NativeOwnedResponseBody::new(Body(body), payer).map_err(|(_, body, _)| body.0)
}

/// Same concrete bridge Body/Payer and its Wry erasure shell; quantities only.
pub(crate) fn source_layouts() -> Result<[Layout; 3], native::NativeResponseError> {
  let [arc, body] = native::NativeOwnedResponseBody::construction_layouts::<Body, Payer>()?;
  Ok([arc, body, native::NativeOwnedResponseBody::reservation_shell_layout::<Loan>()])
}
