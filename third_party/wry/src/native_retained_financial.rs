//! Thin, oracle-feature-only calls into the existing retained native path.
//! No Source, payment factory, extra wrapper allocation, custom Drop or unsafe Send.
use crate::{
  native_public_cf::NativeData,
  native_response::{NativeOwnedResponseBody, NativeResponseError},
  native_ui_response::{NativeObjects, PreparedNativeResponse},
};
use objc2::{Message, rc::Retained};
use objc2_foundation::NSData;
use std::{alloc::Layout, fmt};

/// Actual prepared response, with its original private ownership unchanged.
pub struct Prepared(PreparedNativeResponse);
impl Prepared {
  /// Forward to the actual Inputs/ByteInfo constructor, including owning errors.
  pub fn new(
    body: NativeOwnedResponseBody,
  ) -> Result<Self, (NativeResponseError, NativeOwnedResponseBody)> {
    PreparedNativeResponse::new(body).map(Self)
  }
  /// Exact Inputs, ByteInfo, Inputs-owner Arc and Body identities, quantities only.
  pub fn controlled_identities(&self) -> [(usize, Layout); 4] {
    self.0.test_controlled_identities()
  }
  /// Forward to the existing public Foundation object factory.
  pub fn objects(&self) -> Result<Objects, NativeResponseError> {
    self.0.objects().map(Objects)
  }
  /// Existing explicit Rust/CF wrapper clone, without a second release protocol.
  pub fn data_alias(&self) -> Result<DataAlias, NativeResponseError> {
    self.0.financial_data_alias().map(DataAlias)
  }
}
impl fmt::Debug for Prepared {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str("FinancialPrepared")
  }
}
/// Actual existing objects; default field destruction owns all native release.
pub struct Objects(NativeObjects);
impl Objects {
  /// Retain the actual immutable native NSData, never copy original bytes.
  pub fn native_alias(&self) -> NativeAlias {
    NativeAlias(self.0.data().retain())
  }
}
/// Actual existing NativeData::try_clone result. Its !Send owner stays intact.
pub struct DataAlias(NativeData);
impl DataAlias {
  /// Inject one mismatched byte argument into the actual live CF callback.
  /// This is a component fault stimulus, not a reported native CF failure.
  pub fn inject_mismatched_deallocator_for_test(&self) -> Result<(), NativeResponseError> {
    self.0.inject_mismatched_deallocator_for_test()
  }
  /// Exact ByteInfo allocation identity; diagnostic only.
  pub fn controlled_identity(&self) -> (usize, Layout) {
    self.0.controlled_identity()
  }
  /// Borrowed immutable NoCopy bytes' identity and extent; no ownership export.
  pub fn bytes_identity(&self) -> (usize, usize) {
    identity(self.0.data())
  }
}
/// A genuine retained native NSData alias; no custom reference/release logic.
pub struct NativeAlias(Retained<NSData>);
impl NativeAlias {
  /// Borrowed immutable bytes' identity and extent, never a plain payload copy.
  pub fn bytes_identity(&self) -> (usize, usize) {
    identity(&self.0)
  }
}
fn identity(data: &NSData) -> (usize, usize) {
  // SAFETY: this is the immutable CFData produced by the existing NoCopy
  // constructor. No mutable reference or mutable native object is exposed.
  let bytes = unsafe { data.as_bytes_unchecked() };
  (bytes.as_ptr() as usize, bytes.len())
}
