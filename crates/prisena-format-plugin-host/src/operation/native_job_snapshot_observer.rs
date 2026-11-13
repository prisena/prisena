//! One actual native Job's push observer, held in its existing OpenImport Node.
//! Copies only under a short existing watch borrow; publishes outside that
//! borrow and all channel/funding locks. No hub, queue, task, FD or DTO clone.
use super::WorkerConnectionError as E;
#[cfg(test)]
use super::job_channel::JobView;
use prisena_format_plugin_contract::grpc_wire::{JobSnapshot, JobState};
use std::mem::ManuallyDrop;
#[cfg(test)]
use tokio::sync::watch;
/// An actual source-paid fixed projection owner, not a renderer DTO callback.
/// # Safety
/// The complete actual Box/captured graph and every fixed projection/scratch
/// were prepaid by the correct original before construction. copy_snapshot
/// only fills those buffers: no allocation, original/payer lock, IO, signal,
/// reentry or owned DTO construction. publish runs after the watch borrow and
/// all Host locks end. publish_channel_loss runs at the same unlocked boundary
/// for the installed Job and may only offer the existing paid failure.
/// destroy must consume/unbox first, then free every field before its original
/// payment/physical completion callback. Unknown unwind or callback failure
/// poisons and retains the complete same original obligation.
pub unsafe trait NativeJobSnapshotObserver: Send + 'static {
    fn copy_snapshot(&mut self, snapshot: &JobSnapshot) -> Result<(), E>;
    fn publish(&mut self) -> Result<(), E>;
    fn publish_channel_loss(&mut self, error: E) -> Result<(), E> {
        Err(error)
    }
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
    pub(super) fn dispatch(&mut self) -> Result<bool, E> {
        let owner = self.owner.as_mut().ok_or(E::ProtocolFailure)?;
        let terminal = {
            let view = self.view.as_ref().ok_or(E::ProtocolFailure)?.borrow();
            if view.loss().is_some() {
                // Shutdown owns the loss delivery, including when this owner
                // was already in flight as the actual Job view became lost.
                return Ok(false);
            }
            let Some(snapshot) = view.snapshot_ref() else {
                // The accepted ACK can precede the first Worker snapshot.
                return Ok(false);
            };
            owner.copy_snapshot(snapshot)?;
            terminal_snapshot(snapshot)
        };
        owner.publish()?;
        Ok(terminal)
    }

    fn publish_detached_loss(&mut self) -> Result<(), E> {
        let owner = self.owner.as_mut().ok_or(E::ProtocolFailure)?;
        let loss = {
            let view = self.view.as_ref().ok_or(E::ProtocolFailure)?.borrow();
            let Some(error) = view.loss() else {
                return Ok(()); // explicit detach without a channel loss
            };
            if let Some(snapshot) = view
                .snapshot_ref()
                .filter(|snapshot| terminal_snapshot(snapshot))
            {
                // A real terminal wins even if the sole callback had not yet
                // copied it when the channel ended. Available success counts.
                owner.copy_snapshot(snapshot)?;
                None
            } else {
                Some(error)
            }
        };
        match loss {
            Some(error) => owner.publish_channel_loss(error),
            None => owner.publish(),
        }
    }

    pub(super) fn finish_detached(mut self, terminal_published: bool) -> Result<(), E> {
        if !terminal_published && let Err(error) = self.publish_detached_loss() {
            self.poison();
            std::mem::forget(self);
            return Err(error);
        }
        drop(self.view.take());
        self.take_owner()
            .expect("same affine detached observer")
            .destroy();
        Ok(())
    }
}
fn terminal_snapshot(snapshot: &JobSnapshot) -> bool {
    matches!(
        JobState::try_from(snapshot.state),
        Ok(JobState::Succeeded | JobState::Failed | JobState::Canceled)
    )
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
            assert_eq!(self.calls.fetch_or(1, Ordering::SeqCst) & 1, 0);
            Ok(())
        }
        fn publish(&mut self) -> Result<(), E> {
            // This same-watch write would deadlock if dispatch retained its Ref.
            self.sender.send_modify(|_| ());
            self.calls.fetch_or(2, Ordering::SeqCst);
            Ok(())
        }
        fn publish_channel_loss(&mut self, error: E) -> Result<(), E> {
            assert_eq!(error, E::WorkerLost);
            self.sender.send_modify(|_| ());
            assert_eq!(self.calls.fetch_or(16, Ordering::SeqCst) & 16, 0);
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
        assert!(!delivery.dispatch().unwrap());
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        let delivery = slot
            .restore(delivery)
            .unwrap()
            .expect("close waits for real callback return");
        assert!(!slot.busy());
        delivery.finish_detached(false).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 7);
        crate::operation::retirement::tests::clear_two();
        drop(serial);
    }

    #[test]
    fn accepted_observer_can_restore_before_the_first_snapshot() {
        let (sender, receiver) = watch::channel(JobView::default());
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
        assert!(!delivery.dispatch().unwrap());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(slot.restore(delivery).unwrap().is_none());
        let (_, detached) = slot.detach(7);
        detached.unwrap().finish_detached(false).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 4);
        crate::operation::retirement::tests::clear_two();
        drop(serial);
    }

    #[test]
    fn known_loss_finishes_the_idle_or_inflight_same_owner_and_prefers_real_terminal() {
        for (inflight, terminal, dispatched_before_loss) in [
            (false, false, false),
            (true, false, false),
            (true, false, true),
            (false, true, false),
            (true, true, false),
            (true, true, true),
        ] {
            let view = JobView::ordinary_snapshot(JobSnapshot {
                job: Some(prisena_format_plugin_contract::grpc_wire::JobReference {
                    job_id: Some("job-actual".into()),
                }),
                state: if terminal {
                    JobState::Succeeded as i32
                } else {
                    JobState::Running as i32
                },
                result_disposition:
                    prisena_format_plugin_contract::grpc_wire::ResultDisposition::Available as i32,
                ..Default::default()
            });
            let (sender, receiver) = watch::channel(view);
            let calls = Arc::new(AtomicUsize::new(0));
            let owner = Box::new(Observer {
                calls: calls.clone(),
                sender: sender.clone(),
            });
            let pointer = &*owner as *const Observer as usize;
            let serial = crate::operation::retirement::tests::watch_two(pointer, pointer);
            let mut slot = Slot::default();
            slot.install(
                owner,
                &super::super::native_job_view::Receiver::ordinary(receiver),
            )
            .unwrap();
            let mut active = inflight.then(|| slot.take(7).unwrap());
            let mut terminal_published = false;
            if dispatched_before_loss {
                terminal_published = active.as_mut().unwrap().dispatch().unwrap();
                assert_eq!(terminal_published, terminal);
            }
            sender.send_modify(|view| {
                view.set_loss(E::WorkerLost);
                view.set_loss(E::ProtocolFailure);
            });
            let (_, detached) = slot.detach(7);
            let delivery = match active {
                Some(mut active) => {
                    assert!(detached.is_none());
                    if !dispatched_before_loss {
                        assert!(!active.dispatch().unwrap());
                    }
                    slot.restore(active).unwrap().unwrap()
                }
                None => detached.unwrap(),
            };
            delivery.finish_detached(terminal_published).unwrap();
            let progress_published = !terminal && dispatched_before_loss;
            let expected = 4
                | if terminal || progress_published { 3 } else { 0 }
                | if terminal { 0 } else { 16 };
            assert_eq!(calls.load(Ordering::SeqCst), expected);
            assert!(!slot.busy());
            crate::operation::retirement::tests::clear_two();
            drop(serial);
        }
    }
}
