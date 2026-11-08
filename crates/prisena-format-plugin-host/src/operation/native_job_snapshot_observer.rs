//! One actual native Job's push observer, held in its existing OpenImport Node.
//! Copies only under a short existing watch borrow; publishes outside that
//! borrow and all channel/funding locks. No hub, queue, task, FD or DTO clone.
use super::WorkerConnectionError as E;
#[cfg(test)]
use super::job_channel::JobView;
use prisena_format_plugin_contract::grpc_wire::JobSnapshot;
use std::mem::ManuallyDrop;
#[cfg(test)]
use tokio::sync::watch;
/// An actual source-paid fixed projection owner, not a renderer DTO callback.
/// # Safety
/// The complete actual Box/captured graph and every fixed projection/scratch
/// were prepaid by the correct original before construction. copy_snapshot
/// only fills those buffers: no allocation, original/payer lock, IO, signal,
/// reentry or owned DTO construction. publish runs after the watch borrow and
/// all Host locks end. destroy must consume/unbox first, then free every field
/// before its original payment/physical completion callback. Unknown unwind or
/// callback failure poisons and retains the complete same original obligation.
pub unsafe trait NativeJobSnapshotObserver: Send + 'static {
    fn copy_snapshot(&mut self, snapshot: &JobSnapshot) -> Result<(), E>;
    fn publish(&mut self) -> Result<(), E>;
    fn poison_original(&self);
    fn destroy(self: Box<Self>);
}
pub struct NativeJobSnapshotObserverInstallRefused {
    pub error: E,
    pub observer: Box<dyn NativeJobSnapshotObserver>,
}
impl std::fmt::Debug for NativeJobSnapshotObserverInstallRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeJobSnapshotObserverInstallRefused")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeJobSnapshotObserverDetach {
    Detached,
    InFlight,
}
#[derive(Default)]
pub(super) struct Slot {
    owner: Option<Box<dyn NativeJobSnapshotObserver>>,
    view: Option<super::native_job_view::Receiver>,
    inflight: bool,
    closing: bool,
}
impl Slot {
    pub(super) fn busy(&self) -> bool {
        self.owner.is_some() || self.inflight
    }
    pub(super) fn install(
        &mut self,
        owner: Box<dyn NativeJobSnapshotObserver>,
        view: &super::native_job_view::Receiver,
    ) -> Result<(), NativeJobSnapshotObserverInstallRefused> {
        if self.busy() || self.closing {
            return Err(NativeJobSnapshotObserverInstallRefused {
                error: E::Conflict,
                observer: owner,
            });
        }
        self.owner = Some(owner);
        self.view = Some(view.clone());
        Ok(())
    }
    pub(super) fn take(&mut self, prepared: u64) -> Option<Delivery> {
        if self.inflight || self.closing {
            return None;
        }
        let owner = self.owner.take()?;
        let Some(view) = self.view.take() else {
            owner.poison_original();
            std::mem::forget(owner);
            self.closing = true;
            return None;
        };
        self.inflight = true;
        Some(Delivery {
            prepared,
            owner: ManuallyDrop::new(Some(owner)),
            view: Some(view),
        })
    }
    pub(super) fn restore(&mut self, mut delivery: Delivery) -> Result<Option<Delivery>, E> {
        if !self.inflight || self.owner.is_some() || self.view.is_some() {
            delivery.poison();
            std::mem::forget(delivery);
            return Err(E::ProtocolFailure);
        }
        self.inflight = false;
        if self.closing {
            return Ok(Some(delivery));
        }
        self.owner = delivery.take_owner();
        self.view = delivery.view.take();
        Ok(None)
    }
    pub(super) fn detach(
        &mut self,
        prepared: u64,
    ) -> (NativeJobSnapshotObserverDetach, Option<Delivery>) {
        self.closing = true;
        if self.inflight {
            return (NativeJobSnapshotObserverDetach::InFlight, None);
        }
        let delivery = self.owner.take().map(|owner| Delivery {
            prepared,
            owner: ManuallyDrop::new(Some(owner)),
            view: self.view.take(),
        });
        (NativeJobSnapshotObserverDetach::Detached, delivery)
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        // Normal finalization explicitly takes/destroys outside Host locks.
        // Any other drop is unknown, never a physical/custody receipt.
        if let Some(owner) = self.owner.take() {
            owner.poison_original();
            std::mem::forget(owner);
        }
    }
}
pub(super) struct Delivery {
    pub(super) prepared: u64,
    owner: ManuallyDrop<Option<Box<dyn NativeJobSnapshotObserver>>>,
    view: Option<super::native_job_view::Receiver>,
}
impl Delivery {
    fn take_owner(&mut self) -> Option<Box<dyn NativeJobSnapshotObserver>> {
        ManuallyDrop::into_inner(std::mem::replace(&mut self.owner, ManuallyDrop::new(None)))
    }
    pub(super) fn poison(&self) {
        if let Some(owner) = self.owner.as_ref() {
            owner.poison_original();
        }
    }
    pub(super) fn dispatch(&mut self) -> Result<(), E> {
        let owner = self.owner.as_mut().ok_or(E::ProtocolFailure)?;
        {
            let view = self.view.as_ref().ok_or(E::ProtocolFailure)?.borrow();
            if let Some(error) = view.loss() {
                return Err(error);
            }
            let snapshot = view.snapshot_ref().ok_or(E::FailedPrecondition)?;
            owner.copy_snapshot(snapshot)?;
        }
        owner.publish()
    }
    #[inline(never)]
    pub(super) fn into_detached_owner(mut self) -> Box<dyn NativeJobSnapshotObserver> {
        drop(self.view.take());
        self.take_owner().expect("same affine detached observer")
    }
}
impl Drop for Delivery {
    fn drop(&mut self) {
        if self.owner.is_some() {
            self.poison();
            if let Some(owner) = self.take_owner() {
                std::mem::forget(owner);
            }
        }
    }
}
/// Exact actual temporary carrier, independently paid by the installing UI
/// original before install/callback; quantities do not qualify an observer.
pub fn native_job_snapshot_observer_dispatch_working_layout() -> std::alloc::Layout {
    std::alloc::Layout::new::<Delivery>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    struct Observer {
        calls: Arc<AtomicUsize>,
        sender: watch::Sender<JobView>,
    }
    // Finite callback/drop component oracle only; no application Source/payer.
    unsafe impl NativeJobSnapshotObserver for Observer {
        fn copy_snapshot(&mut self, snapshot: &JobSnapshot) -> Result<(), E> {
            assert!(snapshot.job.is_some());
            self.calls.fetch_or(1, Ordering::SeqCst);
            Ok(())
        }
        fn publish(&mut self) -> Result<(), E> {
            // This same-watch write would deadlock if dispatch retained its Ref.
            self.sender.send_modify(|_| ());
            self.calls.fetch_or(2, Ordering::SeqCst);
            Ok(())
        }
        fn poison_original(&self) {
            self.calls.fetch_or(8, Ordering::SeqCst);
        }
        fn destroy(self: Box<Self>) {
            #[inline(never)]
            #[allow(clippy::boxed_local)]
            fn unbox(value: Box<Observer>) -> Observer {
                *value
            }
            let Observer { calls, sender } = unbox(self);
            assert!(
                crate::operation::retirement::tests::both_freed(),
                "actual observer Box free before captured handles/completion"
            );
            drop(sender);
            calls.fetch_or(4, Ordering::SeqCst);
        }
    }
    #[test]
    fn detach_inflight_keeps_same_owner_copies_then_publishes_after_ref_and_destroys_outside() {
        let view = JobView::ordinary_snapshot(JobSnapshot {
            job: Some(prisena_format_plugin_contract::grpc_wire::JobReference {
                job_id: Some("job-actual".into()),
            }),
            ..Default::default()
        });
        let (sender, receiver) = watch::channel(view);
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = Box::new(Observer {
            calls: calls.clone(),
            sender,
        });
        let pointer = &*owner as *const Observer as usize;
        let serial = crate::operation::retirement::tests::watch_two(pointer, pointer);
        let mut slot = Slot::default();
        slot.install(
            owner,
            &super::super::native_job_view::Receiver::ordinary(receiver),
        )
        .unwrap();
        let mut delivery = slot.take(7).unwrap();
        let (disposition, detached) = slot.detach(7);
        assert_eq!(disposition, NativeJobSnapshotObserverDetach::InFlight);
        assert!(detached.is_none());
        assert!(
            slot.take(7).is_none(),
            "one sole callback owns the affine same owner"
        );
        delivery.dispatch().unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        let delivery = slot
            .restore(delivery)
            .unwrap()
            .expect("close waits for real callback return");
        assert!(!slot.busy());
        let owner = delivery.into_detached_owner();
        owner.destroy();
        assert_eq!(calls.load(Ordering::SeqCst), 7);
        crate::operation::retirement::tests::clear_two();
        drop(serial);
    }
}
