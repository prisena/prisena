//! ADR-0267 public native UI boundary. Controlled buffers/exposed CF owners are
//! original-paid; opaque system implementation metadata/caches are external.
use crate::native_public_cf::{Metadata, NativeData};
use crate::native_response::{
  NativeOwnedResponseBody, NativeResponseError, NativeResponseMetadata, NativeResponseOutcome,
  NativeResponseOwner, NativeResponsePayer, NativeResponseReservation,
};
use objc2::{AllocAnyThread, rc::Retained};
use objc2_foundation::{NSData, NSHTTPURLResponse};
use std::{
  alloc::Layout,
  mem,
  panic::AssertUnwindSafe,
  ptr::{self, NonNull},
};
const URI_UNITS: usize = 8192;
const DECIMAL_UNITS: usize = 20;
struct Inputs {
  uri: [u16; URI_UNITS],
  uri_len: usize,
  decimal: [u16; DECIMAL_UNITS],
  decimal_start: usize,
  is_error: bool,
  is_json: bool,
}
struct InputsOwner {
  original: NativeOwnedResponseBody,
  inputs: Option<Box<Inputs>>,
  fee: Option<NativeResponseReservation>,
}
#[inline(never)]
fn free_inputs(value: Box<Inputs>) {
  drop(value);
}
impl Drop for InputsOwner {
  fn drop(&mut self) {
    if std::thread::panicking() {
      let inputs = mem::ManuallyDrop::new(self.inputs.take());
      let fee = mem::ManuallyDrop::new(self.fee.take());
      let _ = std::panic::catch_unwind(AssertUnwindSafe(|| {
        if let Some(fee) = fee.as_ref() {
          fee.poison_original();
        }
      }));
      let _ = inputs;
      return;
    }
    if let Some(inputs) = self.inputs.take() {
      free_inputs(inputs);
    }
    drop(self.fee.take());
  }
}
impl NativeResponseOwner for InputsOwner {
  fn borrow_bytes(&self) -> &[u8] {
    self.original.borrow_bytes()
  }
  fn native_metadata(&self) -> Option<NativeResponseMetadata<'_>> {
    self.original.native_metadata()
  }
}
struct OriginalPayer(NativeOwnedResponseBody);
impl NativeResponsePayer for OriginalPayer {
  type Loan = NativeResponseReservation;
  fn reserve(&self, layout: Layout, ipc: usize) -> Result<Self::Loan, NativeResponseError> {
    self.0.reserve_future(layout, ipc)
  }
  fn poison_original(&self) {
    self.0.poison_original();
  }
}
// Native metadata uses the explicit system allocator under ADR-0267. The
// controlled InputBox is paid BEFORE native entry; no metadata allocation
// callback can refuse and feed NULL into Foundation's unchecked copy paths.
pub(crate) struct PreparedNativeResponse {
  data: NativeData,
  body: NativeOwnedResponseBody,
  inputs: NonNull<Inputs>,
}
impl PreparedNativeResponse {
  pub(crate) fn new(
    body: NativeOwnedResponseBody,
  ) -> Result<Self, (NativeResponseError, NativeOwnedResponseBody)> {
    let Some(metadata) = body.native_metadata() else {
      return Err((NativeResponseError::Invariant, body));
    };
    if metadata.uri.is_empty()
      || metadata.uri.len() > URI_UNITS
      || metadata.uri.bytes().any(|v| v == 0)
      || body.borrow_bytes().is_empty()
    {
      return Err((NativeResponseError::Capacity, body));
    }
    let ipc = (URI_UNITS + DECIMAL_UNITS) * mem::size_of::<u16>();
    let fee = match body.reserve_future(Layout::new::<Inputs>(), ipc) {
      Ok(v) => v,
      Err(e) => return Err((e, body)),
    };
    // Direct paid heap initialization avoids an unpriced large stack/heap copy.
    let mut uninitialized = Box::<Inputs>::new_uninit();
    let raw = uninitialized.as_mut_ptr();
    unsafe {
      ptr::write_bytes(raw, 0, 1);
    }
    for (at, character) in metadata.uri.encode_utf16().enumerate() {
      unsafe {
        (*raw).uri[at] = character;
        (*raw).uri_len = at + 1;
      }
    }
    unsafe {
      (*raw).is_error = metadata.outcome == NativeResponseOutcome::JsonError;
      (*raw).is_json = metadata.outcome != NativeResponseOutcome::RawOk;
    }
    let mut count = body.borrow_bytes().len();
    let mut at = DECIMAL_UNITS;
    loop {
      at -= 1;
      unsafe {
        (*raw).decimal[at] = u16::from(b'0' + (count % 10) as u8);
      }
      count /= 10;
      if count == 0 {
        break;
      }
    }
    unsafe {
      (*raw).decimal_start = at;
    }
    let inputs = unsafe { uninitialized.assume_init() };
    let address = NonNull::from(&*inputs);
    let payer = OriginalPayer(body.clone());
    let owner = InputsOwner {
      original: body,
      inputs: Some(inputs),
      fee: Some(fee),
    };
    let body = match NativeOwnedResponseBody::new(owner, payer) {
      Ok(body) => body,
      Err((error, mut owner, _payer)) => {
        let original = owner.original.clone();
        if let Some(inputs) = owner.inputs.take() {
          free_inputs(inputs);
        }
        drop(owner.fee.take());
        drop(owner);
        return Err((error, original));
      }
    };
    let data = match NativeData::new(body.clone()) {
      Ok(value) => value,
      Err((error, returned)) => {
        drop(returned);
        return Err((error, body));
      }
    };
    Ok(Self {
      data,
      body,
      inputs: address,
    })
  }
  #[cfg(any(test, feature = "native-reader-test-oracle"))]
  pub(crate) fn test_controlled_identities(&self) -> [(usize, Layout); 4] {
    let body = self.body.test_backing_identities();
    [
      (self.inputs.as_ptr() as usize, Layout::new::<Inputs>()),
      self.data.controlled_identity(),
      body[0],
      body[1],
    ]
  }
  #[cfg(feature = "native-reader-test-oracle")]
  pub(crate) fn financial_data_alias(&self) -> Result<NativeData, NativeResponseError> {
    self.data.try_clone()
  }
  fn inputs(&self) -> &Inputs {
    unsafe { self.inputs.as_ref() }
  }
  pub(crate) fn objects(&self) -> Result<NativeObjects, NativeResponseError> {
    let inputs = self.inputs();
    // These public basic CFString factories COPY the exact bounded UTF16
    // input. Header/URI metadata may copy again later using SYSTEM metadata
    // allocation; it never refers back to a finite refusing custom allocator.
    let uri = Metadata::string(&inputs.uri[..inputs.uri_len])?;
    let url = Metadata::url(&uri)?;
    let length = Metadata::string(&inputs.decimal[inputs.decimal_start..])?;
    let content_type = if inputs.is_json {
      &APPLICATION_JSON[..]
    } else {
      &APPLICATION_BINARY[..]
    };
    let result = if inputs.is_error { &ERROR[..] } else { &OK[..] };
    let content_type = Metadata::string(content_type)?;
    let result = Metadata::string(result)?;
    let origin = Metadata::string(&STAR)?;
    let expose = Metadata::string(&TAURI_RESPONSE)?;
    let k_type = Metadata::string(&CONTENT_TYPE)?;
    let k_len = Metadata::string(&CONTENT_LENGTH)?;
    let k_result = Metadata::string(&TAURI_RESPONSE)?;
    let k_origin = Metadata::string(&ALLOW_ORIGIN)?;
    let k_expose = Metadata::string(&EXPOSE_HEADERS)?;
    let headers = Metadata::dictionary(&[
      (&k_type, &content_type),
      (&k_len, &length),
      (&k_result, &result),
      (&k_origin, &origin),
      (&k_expose, &expose),
    ])?;
    let version = Metadata::string(&HTTP_VERSION)?;
    let data = self.data.try_clone()?; // same actual NoCopy CFData, no body copy
    // Public Foundation creates opaque metadata only. Original URI/header inputs
    // and all exposed CF requests above stay independently original-controlled.
    let response = objc2::exception::catch(AssertUnwindSafe(|| unsafe {
      let url = url.url_ref();
      let version = version.string_ref();
      let headers = headers.dictionary_ref();
      NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
        NSHTTPURLResponse::alloc(),
        url,
        200,
        Some(version),
        Some(headers),
      )
    }))
    .map_err(|_| NativeResponseError::Invariant)?
    .ok_or(NativeResponseError::Invariant)?;
    Ok(NativeObjects {
      response,
      data,
      _uri: uri,
      _url: url,
      _headers: headers,
      _version: version,
      uri_no_copy: false,
      length_no_copy: false,
    })
  }
  pub(crate) fn poison_original(&self) {
    self.body.poison_original();
  }
}
pub(crate) struct NativeObjects {
  pub(crate) response: Retained<NSHTTPURLResponse>,
  data: NativeData,
  _uri: Metadata,
  _url: Metadata,
  _headers: Metadata,
  _version: Metadata,
  pub(crate) uri_no_copy: bool,
  pub(crate) length_no_copy: bool,
}
impl NativeObjects {
  /// Bounded FFI borrow only. Native consumers retain their own real aliases;
  /// no NSData bytes copy or plain Vec/Cow conversion occurs in this source.
  pub(crate) fn data(&self) -> &NSData {
    self.data.data()
  }
}
const fn utf16<const N: usize>(bytes: &[u8; N]) -> [u16; N] {
  let mut out = [0; N];
  let mut at = 0;
  while at < N {
    out[at] = bytes[at] as u16;
    at += 1;
  }
  out
}
static CONTENT_TYPE: [u16; 12] = utf16(b"Content-Type");
static CONTENT_LENGTH: [u16; 14] = utf16(b"Content-Length");
static TAURI_RESPONSE: [u16; 14] = utf16(b"Tauri-Response");
static ALLOW_ORIGIN: [u16; 27] = utf16(b"Access-Control-Allow-Origin");
static EXPOSE_HEADERS: [u16; 29] = utf16(b"Access-Control-Expose-Headers");
static APPLICATION_BINARY: [u16; 24] = utf16(b"application/octet-stream");
static APPLICATION_JSON: [u16; 16] = utf16(b"application/json");
static HTTP_VERSION: [u16; 8] = utf16(b"HTTP/1.1");
static STAR: [u16; 1] = utf16(b"*");
static OK: [u16; 2] = utf16(b"ok");
static ERROR: [u16; 5] = utf16(b"error");

/// The exact same Inputs, InputsOwner body and ByteInfo constructors above.
pub(crate) fn source_requests() -> Result<[(Layout, usize); 4], NativeResponseError> {
  let [arc, body] = NativeOwnedResponseBody::construction_layouts::<InputsOwner, OriginalPayer>()?;
  Ok([
    (Layout::new::<Inputs>(), (URI_UNITS + DECIMAL_UNITS) * mem::size_of::<u16>()),
    (arc, 0),
    (body, 0),
    (crate::native_public_cf::byte_info_source_layout(), 0),
  ])
}
