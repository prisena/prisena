//! Both endpoints retain the same original channel payment. Actual Tokio
//! endpoint Drop completes before its private payment alias is released.
use super::{Completion, ControlArc, HdfsAccessFailure, ledger};
use std::future::Future;
use std::mem::size_of;
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::sync::oneshot;

type Response = Result<Completion, HdfsAccessFailure>;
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
/// The real ordinary oneshot source, including its private Inner/Arc shape
/// and constructor temporary. Endpoint wrappers retain their separate claims.
/// The existing conservative 4KiB channel selection in `channel` is preserved.
fn channel_arc_upper() -> Result<usize, HdfsAccessFailure> {
    tokio::sync::oneshot::ordinary_channel_requested_layouts::<Response>()
        .map_err(|_| HdfsAccessFailure::Funding)?
        .into_iter()
        .try_fold(0usize, |bytes, layout| bytes.checked_add(layout.size()))
        .ok_or(HdfsAccessFailure::Funding)
}
