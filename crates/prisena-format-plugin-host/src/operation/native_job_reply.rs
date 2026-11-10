//! The SAME pending request's original-paid oneshot and its affine outer handles.
//! These concrete Answer source getters confer no qualification on generic T.
use super::{
    WorkerConnectionError as E,
    job_channel::{Answer, JobChannel},
};
use bytes::native_funding::{
    AllocationRequest, IpcCharge, RequestedLayout, Role, ScopeRef, SourceAllocationRequest,
    SourceOperation,
};
use std::{
    alloc::Layout,
    future::Future,
    pin::Pin,
    sync::Weak,
    task::{Context, Poll},
};
use tokio::sync::oneshot;
#[derive(Clone)]
pub struct NativeJobEventAliasRoute {
    channel: Weak<JobChannel>,
    prepared: u64,
}
impl std::fmt::Debug for NativeJobEventAliasRoute {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeJobEventAliasRoute")
            .finish_non_exhaustive()
    }
}
pub(super) type AliasRoute = NativeJobEventAliasRoute;
impl NativeJobEventAliasRoute {
    pub fn is_same_route(&self, other: &Self) -> bool {
        self.prepared == other.prepared && Weak::ptr_eq(&self.channel, &other.channel)
    }
    pub(super) fn ordinary() -> Self {
        Self {
            channel: Weak::new(),
            prepared: 0,
        }
    }
    pub(super) fn new(channel: Weak<JobChannel>, prepared: u64) -> Self {
        Self { channel, prepared }
    }
    pub fn finish(self) {
        let Self { channel, prepared } = self;
        if prepared == 0 {
            return;
        }
        let actual = channel.upgrade();
        drop(channel);
        let work = actual
            .as_ref()
            .and_then(|channel| channel.native_view_physically_dropped(prepared));
        let detached = actual
            .as_ref()
            .and_then(|channel| channel.detach_joined_empty_slot());
        drop(detached);
        drop(actual); // all actual routing helpers/Arc/Weak ended before Work
        if let Some(work) = work {
            work.destroy();
        }
    }
}
pub(super) struct Sender {
    inner: Option<oneshot::Sender<Answer>>,
    route: AliasRoute,
}
pub(super) struct Receiver {
    inner: Option<oneshot::Receiver<Answer>>,
    route: AliasRoute,
    native_scope: Option<ScopeRef>,
}
struct Construction {
    sender: Sender,
    receiver: Receiver,
}
impl Sender {
    // Refusal marker from this private reply constructor's actual alias route;
    // a generic Prepared sequence is not this source-owned native route.
    pub(super) fn has_native_source_route(&self) -> bool {
        self.route.prepared != 0
    }

    pub(super) fn send(mut self, answer: Answer) -> Result<(), Answer> {
        self.inner.take().expect("live reply sender").send(answer)
    }
}
impl Drop for Sender {
    fn drop(&mut self) {
        let route = std::mem::replace(&mut self.route, AliasRoute::ordinary());
        drop(self.inner.take()); // real Cell Arc/value/wakers/Scope physically end
        route.finish();
    }
}
#[cfg(test)]
impl Receiver {
    pub(super) fn blocking_recv(mut self) -> Result<Answer, oneshot::error::RecvError> {
        self.inner
            .take()
            .expect("live reply receiver")
            .blocking_recv()
    }
}
impl Future for Receiver {
    type Output = Result<Answer, oneshot::error::RecvError>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(self.get_mut().inner.as_mut().expect("live reply receiver")).poll(cx)
    }
}
impl Drop for Receiver {
    fn drop(&mut self) {
        let route = std::mem::replace(&mut self.route, AliasRoute::ordinary());
        drop(self.inner.take()); // last raw oneshot alias is NOT retained outside
        drop(self.native_scope.take());
        route.finish();
    }
}
pub(super) fn ordinary_channel() -> (Sender, Receiver) {
    let (sender, receiver) = oneshot::channel();
    (
        Sender {
            inner: Some(sender),
            route: AliasRoute::ordinary(),
        },
        Receiver {
            inner: Some(receiver),
            route: AliasRoute::ordinary(),
            native_scope: None,
        },
    )
}
// Refusal-only fixture: the real private route marker is exercised without
// claiming native allocation, original payment or Source qualification.
#[cfg(test)]
pub(super) fn refusal_route_channel(prepared: u64) -> (Sender, Receiver) {
    let (mut sender, receiver) = ordinary_channel();
    sender.route = AliasRoute::new(Weak::new(), prepared);
    (sender, receiver)
}
pub fn native_job_reply_requested_layout() -> Result<RequestedLayout, E> {
    Ok(RequestedLayout {
        role: Role::Shared,
        layout: oneshot::native_channel_layout::<Answer>().map_err(|_| E::CapacityExceeded)?,
    })
}
pub fn native_job_reply_construction_requested_layouts() -> [RequestedLayout; 3] {
    let work = oneshot::native_channel_constructor_working_layouts::<Answer>();
    [
        RequestedLayout {
            role: Role::Backing,
            layout: work[0],
        },
        RequestedLayout {
            role: Role::Backing,
            layout: work[1],
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<Construction>(),
        },
    ]
}
pub fn matches_native_job_reply_source_request(source: SourceAllocationRequest<'_>) -> bool {
    if source.operation() != SourceOperation::TokioOneshot
        || source.request().ipc != IpcCharge::Control
    {
        return false;
    }
    let same = |expected: &[RequestedLayout]| {
        source.request().actual.len() == expected.len()
            && source
                .request()
                .actual
                .iter()
                .zip(expected)
                .all(|(a, b)| a.role == b.role && a.layout == b.layout)
    };
    native_job_reply_requested_layout().is_ok_and(|arc| same(&[arc]))
        || same(&native_job_reply_construction_requested_layouts())
        || same(&native_job_reply_wait_working_requested_layouts())
}
pub(super) fn native_channel(scope: &ScopeRef, route: AliasRoute) -> Result<(Sender, Receiver), E> {
    let actual = native_job_reply_construction_requested_layouts();
    // SAFETY: only the actual fixed Answer request factory reaches here with
    // its actual canonical Node original. This source tag is not a payer.
    let work = scope
        .reserve_source_request(unsafe {
            SourceAllocationRequest::from_source(
                SourceOperation::TokioOneshot,
                AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Control,
                },
            )
        })
        .map_err(|_| E::CapacityExceeded)?;
    // SAFETY: the genuine actual caller independently paid the complete work
    // above; source reserves its actual concrete Cell Arc BEFORE construction.
    let (sender, receiver) =
        unsafe { oneshot::channel_source_native::<Answer>(scope, IpcCharge::Control) }
            .map_err(|_| E::CapacityExceeded)?;
    let Construction { sender, receiver } = Construction {
        sender: Sender {
            inner: Some(sender),
            route: route.clone(),
        },
        receiver: Receiver {
            inner: Some(receiver),
            route,
            native_scope: Some(scope.clone()),
        },
    };
    drop(work);
    Ok((sender, receiver))
}

struct WaitWork {
    answer: Receiver,
    timeout: std::time::Duration,
}
async fn wait_inner(work: Option<WaitWork>) -> Result<Answer, E> {
    let work = work.ok_or(E::FailedPrecondition)?;
    tokio::time::timeout(work.timeout, work.answer)
        .await
        .map_err(|_| E::ControlTimeout)?
        .map_err(|_| E::WorkerLost)
}
/// Complete concrete same native Answer waiter working, independent of Cell.
/// No genericT/current/layout equality grants currency or source qualification.
pub fn native_job_reply_wait_working_requested_layouts() -> [RequestedLayout; 4] {
    [
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::for_value(&wait_inner(None)),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<WaitWork>(),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<Result<Answer, E>>(),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<AliasRoute>(),
        },
    ]
}
/// Exact selected native Answer wait Parker and optional actual Future Box.
pub fn native_job_reply_wait_parker_requested_layouts() -> Result<([RequestedLayout; 4], usize), E>
{
    fn extra<F: Future>(_: &F) -> Option<RequestedLayout> {
        tokio::native_current_funding::native_block_on_future_box_requested_layout::<F>()
    }
    let fixed = tokio::native_current_funding::native_parker_requested_layouts()
        .map_err(|_| E::CapacityExceeded)?;
    let optional = extra(&wait_inner(None));
    Ok((
        [fixed[0], fixed[1], fixed[2], optional.unwrap_or(fixed[2])],
        if optional.is_some() { 4 } else { 3 },
    ))
}
pub(super) fn matches_wait_parker(source: SourceAllocationRequest<'_>) -> bool {
    if source.operation() != SourceOperation::TokioNativeParker
        || source.request().ipc != IpcCharge::Control
    {
        return false;
    }
    let request = source.request();
    native_job_reply_wait_parker_requested_layouts().is_ok_and(|(expected, n)| {
        request.actual.len() == n
            && request
                .actual
                .iter()
                .zip(&expected[..n])
                .all(|(a, b)| a.role == b.role && a.layout == b.layout)
    })
}
#[inline(never)]
fn wait_native(
    answer: Receiver,
    connection: &super::ConnectionInner,
    runtime: &tokio::runtime::Runtime,
    timeout: std::time::Duration,
    scope: ScopeRef,
) -> Result<Answer, E> {
    let actual = native_job_reply_wait_working_requested_layouts();
    let work = scope
        .reserve_source_request(unsafe {
            SourceAllocationRequest::from_source(
                SourceOperation::TokioOneshot,
                AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Control,
                },
            )
        })
        .map_err(|_| E::CapacityExceeded)?;
    let proof = super::host_native_base::host_native_seed_proof(connection, runtime.handle())?;
    let result = unsafe {
        runtime.handle().block_on_native(
            wait_inner(Some(WaitWork { answer, timeout })),
            &scope,
            &proof,
        )
    }
    .map_err(|_| E::CapacityExceeded)?;
    drop(work);
    result
}
pub(super) fn wait(
    answer: Receiver,
    connection: &super::ConnectionInner,
    runtime: &tokio::runtime::Runtime,
    timeout: std::time::Duration,
) -> Result<Answer, E> {
    if let Some(scope) = answer.native_scope.as_ref().cloned() {
        let route = answer.route.clone();
        let result = wait_native(answer, connection, runtime, timeout, scope);
        // Receiver/Cell, nativeParker, working invoice, helper captures and
        // temporary Scope alias all ended BEFORE this finite source retry.
        // Last escaped Parker Waker has its existing source-owner callback.
        route.finish();
        result
    } else {
        runtime.block_on(wait_inner(Some(WaitWork { answer, timeout })))
    }
}
