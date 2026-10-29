//! Both endpoints retain the same original channel payment. Actual Tokio
//! endpoint Drop completes before its private payment alias is released.
use super::{ControlArc, HdfsAccessFailure, HdfsCheckCompletion, ledger};
use std::future::Future;
use std::mem::{align_of, size_of};
use std::pin::Pin;
use std::sync::atomic::AtomicUsize;
use std::task::{Context, Poll, Waker};
use tokio::sync::oneshot;

type Response = Result<HdfsCheckCompletion, HdfsAccessFailure>;
struct ResponseHold {
    _channel: ledger::Permit,
    _wrapper_controls: ledger::Permit,
    _own_backing: ledger::Permit,
}
pub(super) struct ResponseSender {
    inner: Option<oneshot::Sender<Response>>,
    _hold: ControlArc<ResponseHold>,
}
pub(super) struct ResponseReceiver {
    inner: oneshot::Receiver<Response>,
    _hold: ControlArc<ResponseHold>,
}
impl ResponseSender {
    pub(super) fn is_closed(&self) -> bool {
        self.inner.as_ref().is_none_or(oneshot::Sender::is_closed)
    }
    pub(super) fn send(mut self, response: Response) {
        if let Some(sender) = self.inner.take() {
            let _ = sender.send(response);
        }
    }
}
impl Future for ResponseReceiver {
    type Output = Result<Response, oneshot::error::RecvError>;
    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.get_mut().inner).poll(context)
    }
}
pub(super) fn channel(
    account: &ledger::OperationAccount,
) -> Result<(ResponseSender, ResponseReceiver), HdfsAccessFailure> {
    let channel = account
        .reserve_kerberos_owned(channel_arc_upper()?.max(4096))
        .map_err(|_| HdfsAccessFailure::Funding)?;
    // Preserve the original conservative4KiB channel selection. New private
    // wrappers and shared-holder allocation receive independent original claims,
    // never an assumed part of that channel quote's unused space.
    let wrappers = size_of::<ResponseSender>()
        .checked_add(size_of::<ResponseReceiver>())
        .ok_or(HdfsAccessFailure::Funding)?;
    let wrapper_controls = account
        .reserve_kerberos_owned(wrappers)
        .map_err(|_| HdfsAccessFailure::Funding)?;
    let own_backing = account
        .reserve_kerberos_owned(super::super::control_arc_layout::<ResponseHold>()?)
        .map_err(|_| HdfsAccessFailure::Funding)?;
    let hold = ControlArc::new(ResponseHold {
        _channel: channel,
        _wrapper_controls: wrapper_controls,
        _own_backing: own_backing,
    });
    let (sender, receiver) = oneshot::channel();
    Ok((
        ResponseSender {
            inner: Some(sender),
            _hold: hold.clone(),
        },
        ResponseReceiver {
            inner: receiver,
            _hold: hold,
        },
    ))
}
/// Tokio1.53.1 stable oneshot Inner<Response> has exactly four production fields:
/// AtomicUsize, UnsafeCell<Option<Response>>, and two Task(Waker) slots. Pad each
/// source term to8: this bounds every ordinary Rust field order without relying
/// on a private ABI. ArcInner adds its two atomic headers. Public endpoint shapes
/// reject additional instrumented/tracing ownership before any allocation.
fn channel_arc_upper() -> Result<usize, HdfsAccessFailure> {
    if !cfg!(all(
        target_os = "macos",
        target_arch = "aarch64",
        target_pointer_width = "64"
    )) || size_of::<AtomicUsize>() != 8
        || align_of::<AtomicUsize>() != 8
        || size_of::<Waker>() != 16
        || align_of::<Waker>() != 8
        || align_of::<Option<Response>>() > 8
        || size_of::<oneshot::Sender<Response>>() != 8
        || size_of::<oneshot::Receiver<Response>>() != 8
    {
        return Err(HdfsAccessFailure::Funding);
    }
    let payload = size_of::<Option<Response>>()
        .checked_add(7)
        .map(|bytes| bytes / 8 * 8)
        .ok_or(HdfsAccessFailure::Funding)?;
    size_of::<[AtomicUsize; 2]>()
        .checked_add(size_of::<AtomicUsize>())
        .and_then(|bytes| bytes.checked_add(payload))
        .and_then(|bytes| bytes.checked_add(2 * size_of::<Waker>()))
        .ok_or(HdfsAccessFailure::Funding)
}
