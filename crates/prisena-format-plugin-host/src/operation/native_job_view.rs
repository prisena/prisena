//! Existing Job watch handles with an outside source alias. Each handle drops
//! its REAL watch/Shared Arc before relinquishing that canonical alias; no
//! plain native Sender/Receiver can escape or be cloned outside this wrapper.
use super::{WorkerConnectionError as E, job_channel::JobView};
use bytes::native_funding::{RequestedLayout, Role, ScopeRef};
use std::alloc::Layout;
use tokio::sync::watch;
pub(super) struct Receiver {
    inner: Option<watch::Receiver<JobView>>,
    scope: Option<ScopeRef>,
    channel: std::sync::Weak<super::job_channel::JobChannel>,
    prepared: u64,
}
impl Clone for Receiver {
    fn clone(&self) -> Self {
        Self {
            inner: Some(self.inner.as_ref().expect("live watch").clone()),
            scope: self.scope.clone(),
            channel: self.channel.clone(),
            prepared: self.prepared,
        }
    }
}
impl Receiver {
    pub(super) fn ordinary(inner: watch::Receiver<JobView>) -> Self {
        Self {
            inner: Some(inner),
            scope: None,
            channel: std::sync::Weak::new(),
            prepared: 0,
        }
    }
    pub(super) fn borrow(&self) -> watch::Ref<'_, JobView> {
        self.inner.as_ref().expect("live watch").borrow()
    }
    pub(super) fn borrow_and_update(&mut self) -> watch::Ref<'_, JobView> {
        self.inner.as_mut().expect("live watch").borrow_and_update()
    }
    pub(super) async fn changed(&mut self) -> Result<(), watch::error::RecvError> {
        self.inner.as_mut().expect("live watch").changed().await
    }
    pub(super) async fn wait_for(
        &mut self,
        condition: impl FnMut(&JobView) -> bool,
    ) -> Result<watch::Ref<'_, JobView>, watch::error::RecvError> {
        self.inner
            .as_mut()
            .expect("live watch")
            .wait_for(condition)
            .await
    }
}
impl Drop for Receiver {
    fn drop(&mut self) {
        let route = std::mem::take(&mut self.channel);
        let channel = route.upgrade();
        drop(route);
        drop(self.inner.take());
        drop(self.scope.take());
        let work = channel
            .as_ref()
            .and_then(|channel| channel.native_view_physically_dropped(self.prepared));
        let detached = channel
            .as_ref()
            .and_then(|channel| channel.detach_joined_empty_slot());
        drop(detached);
        drop(channel); // routing Arc/Weak and finite finalizer helper are gone
        if let Some(work) = work {
            work.destroy();
        }
    }
}
pub(super) struct Sender {
    inner: Option<watch::Sender<JobView>>,
    scope: Option<ScopeRef>,
    channel: std::sync::Weak<super::job_channel::JobChannel>,
    prepared: u64,
}
impl Sender {
    pub(super) fn send_replace(&self, view: JobView) -> JobView {
        self.inner.as_ref().expect("live watch").send_replace(view)
    }
    pub(super) fn send_loss(&self, error: E) {
        self.inner
            .as_ref()
            .expect("live watch")
            .send_modify(|view| view.set_loss(error));
    }
}
impl Drop for Sender {
    fn drop(&mut self) {
        let route = std::mem::take(&mut self.channel);
        let channel = route.upgrade();
        drop(route);
        drop(self.inner.take());
        drop(self.scope.take());
        let work = channel
            .as_ref()
            .and_then(|channel| channel.native_view_physically_dropped(self.prepared));
        let detached = channel
            .as_ref()
            .and_then(|channel| channel.detach_joined_empty_slot());
        drop(detached);
        drop(channel); // routing Arc/Weak and finite finalizer helper are gone
        if let Some(work) = work {
            work.destroy();
        }
    }
}
struct Construction {
    sender: Sender,
    receiver: Receiver,
}
/// Actual fixed JobView source census for one accepted Job publication. The
/// job is the immutable borrowed native ACK id, independently canonical-bound.
/// Layout quantities are not a native source/original/publication constructor.
pub fn native_job_view_publication_requested_layouts(job: &str) -> Result<[RequestedLayout; 6], E> {
    if !prisena_format_plugin_contract::grpc::valid_wire_id(job, 128) {
        return Err(E::ProtocolFailure);
    }
    let work = watch::native_channel_constructor_working_layouts::<JobView>();
    let string = Layout::array::<u8>(job.len()).map_err(|_| E::CapacityExceeded)?;
    Ok([
        RequestedLayout {
            role: Role::Backing,
            layout: watch::native_channel_requested_layout::<JobView>()
                .map_err(|_| E::CapacityExceeded)?,
        },
        // Actual submitted id and HostChannelJob.job's independent owned id.
        RequestedLayout {
            role: Role::Backing,
            layout: string,
        },
        RequestedLayout {
            role: Role::Backing,
            layout: string,
        },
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
    ])
}
/// Pure upper constructor census for the actual closed Job identifier source
/// (valid_wire_id maximum128), not a fabricated Job or publication authority.
pub fn native_job_view_publication_bound_requested_layouts() -> Result<[RequestedLayout; 6], E> {
    let work = watch::native_channel_constructor_working_layouts::<JobView>();
    let string = Layout::array::<u8>(128).map_err(|_| E::CapacityExceeded)?;
    Ok([
        RequestedLayout {
            role: Role::Backing,
            layout: watch::native_channel_requested_layout::<JobView>()
                .map_err(|_| E::CapacityExceeded)?,
        },
        RequestedLayout {
            role: Role::Backing,
            layout: string,
        },
        RequestedLayout {
            role: Role::Backing,
            layout: string,
        },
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
    ])
}
/// Exact owned locals of the finite same-prepared existing finalizer. These
/// are independently reserved before144 and retire only AFTER helper/route
/// Arc/Weak/carriers end, through the outside affine original Work token.
pub fn native_job_view_finalizer_requested_layouts() -> [Layout; 4] {
    [
        Layout::new::<Option<super::retirement::Delivery>>(),
        Layout::new::<Option<std::sync::Arc<super::job_channel::JobChannel>>>(),
        Layout::new::<Option<std::sync::Arc<super::job_channel::JobChannel>>>(),
        Layout::new::<super::native_job_reply::AliasRoute>(),
    ]
}
/// # Safety
/// Actual canonical Node publication quote was independently paid from its SAME
/// original BEFORE entering, and the data-only original loan stays in that
/// source State until all outside handle aliases/Job fields physically retire.
pub(super) unsafe fn native_channel(
    scope: &ScopeRef,
    channel: std::sync::Weak<super::job_channel::JobChannel>,
    prepared: u64,
) -> (Sender, Receiver) {
    let (sender, receiver) = unsafe { watch::channel_native_prepaid(JobView::default()) };
    let Construction { sender, receiver } = Construction {
        sender: Sender {
            inner: Some(sender),
            scope: Some(scope.clone()),
            channel: channel.clone(),
            prepared,
        },
        receiver: Receiver {
            inner: Some(receiver),
            scope: Some(scope.clone()),
            channel,
            prepared,
        },
    };
    (sender, receiver)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::native_funding::{AllocationScope, Charge, Error};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    static POINTER: AtomicUsize = AtomicUsize::new(0);
    fn observe(event: watch::NativeWatchAllocationEvent) {
        POINTER.store(event.pointer as usize, Ordering::SeqCst);
    }
    struct SourceAlias(Arc<AtomicUsize>);
    // Finite physical-order oracle only; no application original/profile.
    unsafe impl AllocationScope for SourceAlias {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
            Err(Error::ScopeMismatch)
        }
    }
    impl Drop for SourceAlias {
        fn drop(&mut self) {
            assert!(
                super::super::retirement::tests::both_freed(),
                "actual Shared Arc free before final outside source alias is relinquished"
            );
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    #[test]
    fn actual_native_shared_last_receiver_clone_frees_before_last_outside_source_alias() {
        let drops = Arc::new(AtomicUsize::new(0));
        let scope = unsafe { ScopeRef::from_prepaid_scope(Arc::new(SourceAlias(drops.clone()))) };
        unsafe { watch::set_native_watch_allocation_observer(Some(observe)) };
        let (sender, receiver) = unsafe { native_channel(&scope, std::sync::Weak::new(), 7) };
        unsafe { watch::set_native_watch_allocation_observer(None) };
        let pointer = POINTER.load(Ordering::SeqCst);
        assert_ne!(pointer, 0);
        let serial = super::super::retirement::tests::watch_two(pointer, pointer);
        let mut late = receiver.clone();
        drop(scope);
        drop(sender);
        drop(receiver);
        assert_eq!(
            drops.load(Ordering::SeqCst),
            0,
            "late real receiver clone retains exact source alias"
        );
        assert!(late.borrow().snapshot_ref().is_none());
        assert!(late.borrow_and_update().snapshot_ref().is_none());
        drop(late);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        super::super::retirement::tests::clear_two();
        drop(serial);
    }
}
