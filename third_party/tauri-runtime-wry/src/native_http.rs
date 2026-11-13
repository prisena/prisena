//! Same early source/prepared Controller; one additional exact paid ABI Box.
use std::{alloc::Layout, any::Any};
use tauri_runtime::{native_response as original, webview as runtime};
use wry::{native_http_input as native, native_response as response};
fn error(e: original::NativeResponseError) -> response::NativeResponseError {
  match e {
    original::NativeResponseError::Capacity => response::NativeResponseError::Capacity,
    original::NativeResponseError::Closed => response::NativeResponseError::Closed,
    original::NativeResponseError::Invariant => response::NativeResponseError::Invariant,
  }
}
struct Loan(original::NativeResponseReservation);
impl response::NativeResponseLoan for Loan {
  fn poison_original(&self) {
    self.0.poison_original();
  }
}
struct Prepared {
  inner: Option<Box<dyn runtime::NativeHttpPrepared>>,
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
  *value
}
impl Drop for Prepared {
  fn drop(&mut self) {
    if let Some(inner) = self.inner.take() {
      inner.retain_unknown();
    }
  }
}
impl native::NativeHttpPrepared for Prepared {
  fn reserve_transport(
    &self,
    l: Layout,
    ipc: usize,
  ) -> Result<response::NativeResponseReservation, response::NativeResponseError> {
    response::NativeResponseReservation::from_source(l, ipc, |l, i| {
      self
        .inner
        .as_ref()
        .ok_or(response::NativeResponseError::Closed)?
        .reserve_transport(l, i)
        .map(Loan)
        .map_err(error)
    })
  }
  fn retain_transport(&mut self, fee: &mut dyn Any) -> bool {
    self
      .inner
      .as_mut()
      .is_some_and(|inner| inner.retain_transport(fee))
  }
  fn handoff_http(self: Box<Self>, responder: wry::RequestAsyncResponder) {
    let mut owned = unbox(self);
    let mut inner = owned.inner.take().expect("one source controller");
    let fee = match inner.reserve_transport(Layout::new::<ResponseCallback>(), 0) {
      Ok(fee) => fee,
      Err(_) => {
        drop(responder);
        if let Some(body) = inner.refuse_http() {
          body.retain_unqualified();
        }
        return;
      }
    };
    let mut fee = Some(fee);
    if !inner.retain_transport(&mut fee) {
      if let Some(fee) = fee {
        fee.poison_original();
        std::mem::forget(fee);
      }
      std::mem::forget(responder);
      inner.retain_unknown();
      return;
    }
    let owned = ResponseCallback(responder);
    let callback = response_callback(owned);
    let fee = match inner.reserve_transport(Layout::for_value(&callback), 0) {
      Ok(fee) => fee,
      Err(_) => {
        drop(callback);
        if let Some(body) = inner.refuse_http() {
          body.retain_unqualified();
        }
        return;
      }
    };
    let mut fee = Some(fee);
    if !inner.retain_transport(&mut fee) {
      if let Some(fee) = fee {
        fee.poison_original();
        std::mem::forget(fee);
      }
      inner.retain_unknown();
      std::mem::forget(callback);
      return;
    }
    inner.handoff_http(Box::new(callback));
  }
  fn refuse_http(self: Box<Self>) -> Option<response::NativeOwnedResponseBody> {
    let mut owned = unbox(self);
    let inner = owned.inner.take()?;
    match crate::native_response::bridge(inner.refuse_http()?) {
      Ok(body) => Some(body),
      Err(body) => {
        body.retain_unqualified();
        None
      }
    }
  }
  fn retain_unknown(mut self: Box<Self>) {
    if let Some(inner) = self.inner.take() {
      inner.retain_unknown();
    }
    std::mem::forget(self);
  }
}
pub(crate) fn prepare(input: runtime::NativeHttpPreparation) -> native::NativeHttpPreparation {
  match input {
    runtime::NativeHttpPreparation::Ordinary => native::NativeHttpPreparation::Ordinary,
    runtime::NativeHttpPreparation::MinimumRefusal => native::NativeHttpPreparation::MinimumRefusal,
    runtime::NativeHttpPreparation::Unsent => native::NativeHttpPreparation::Unsent,
    runtime::NativeHttpPreparation::Response(body) => match crate::native_response::bridge(body) {
      Ok(body) => native::NativeHttpPreparation::Response(body),
      Err(body) => {
        body.retain_unqualified();
        native::NativeHttpPreparation::Unsent
      }
    },
    runtime::NativeHttpPreparation::Prepared(mut inner) => {
      let fee = match inner.reserve_transport(Layout::new::<Prepared>(), 0) {
        Ok(fee) => fee,
        Err(_) => {
          return match inner.refuse_http().and_then(|body| {
            match crate::native_response::bridge(body) {
              Ok(body) => Some(body),
              Err(body) => {
                body.retain_unqualified();
                None
              }
            }
          }) {
            Some(body) => native::NativeHttpPreparation::Response(body),
            None => native::NativeHttpPreparation::Unsent,
          };
        }
      };
      let mut fee = Some(fee);
      if !inner.retain_transport(&mut fee) {
        if let Some(fee) = fee {
          fee.poison_original();
          std::mem::forget(fee);
        }
        inner.retain_unknown();
        return native::NativeHttpPreparation::Unsent;
      }
      native::NativeHttpPreparation::Prepared(Box::new(Prepared { inner: Some(inner) }))
    }
  }
}

struct ResponseCallback(wry::RequestAsyncResponder);
impl ResponseCallback {
  fn respond(self, reply: runtime::UriSchemeProtocolResponse) {
    match reply {
      runtime::UriSchemeProtocolResponse::Ordinary(_) => {}
      runtime::UriSchemeProtocolResponse::Native(body) => {
        match crate::native_response::bridge(body) {
          Ok(body) => self.0.respond_native(body),
          Err(body) => body.retain_unqualified(),
        }
      }
    }
  }
}
fn response_callback(
  owned: ResponseCallback,
) -> impl FnOnce(runtime::UriSchemeProtocolResponse) + Send {
  move |reply| owned.respond(reply)
}
pub(crate) fn source_layouts() -> [Layout; 4] {
  fn closure<F>(_: fn(ResponseCallback) -> F) -> Layout {
    Layout::new::<F>()
  }
  [
    Layout::new::<Prepared>(),
    Layout::new::<ResponseCallback>(),
    closure(response_callback),
    response::NativeOwnedResponseBody::reservation_shell_layout::<Loan>(),
  ]
}
