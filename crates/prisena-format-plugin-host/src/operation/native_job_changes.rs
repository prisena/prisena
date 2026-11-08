//! SAME ordinary-born u64 job-change watch. No replacement channel, queue,
//! runtime, Scope or task. Its independent persistent original survives every
//! real wrapped Sender/Receiver clone until actual Shared+owner shells free.
use super::{
    NativeHostBaseLoan, NativeHostBasePayer, WorkerConnection, WorkerConnectionError as E,
};
use std::{
    alloc::Layout,
    any::Any,
    fmt,
    mem::ManuallyDrop,
    sync::{Arc, OnceLock},
};
use tokio::sync::watch;
enum FeeEnd {
    ActualSourcePhysicallyFree,
    UnusedNeverInstalled,
}
trait Fee: Send + Sync {
    fn loan(&self) -> &dyn Any;
    fn poison(&self);
    fn release(self: Box<Self>, end: FeeEnd);
}
struct OriginalFee<L: NativeHostBaseLoan> {
    loan: ManuallyDrop<Option<L>>,
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox_fee<L: NativeHostBaseLoan>(fee: Box<OriginalFee<L>>) -> OriginalFee<L> {
    *fee
}
impl<L: NativeHostBaseLoan + Sync> Fee for OriginalFee<L> {
    fn loan(&self) -> &dyn Any {
        self.loan.as_ref().expect("paid watch original")
    }
    fn poison(&self) {
        if let Some(loan) = self.loan.as_ref() {
            loan.poison_original();
        }
    }
    fn release(self: Box<Self>, end: FeeEnd) {
        if std::thread::panicking() {
            self.poison();
            std::mem::forget(self);
            return;
        }
        let mut fee = unbox_fee(self);
        let loan = unsafe { ManuallyDrop::take(&mut fee.loan) };
        fee.loan = ManuallyDrop::new(None);
        drop(fee);
        if matches!(end, FeeEnd::ActualSourcePhysicallyFree) {
            super::source_thread::financial_observe(20, 0, 0, 0, 0);
        }
        drop(loan);
    }
}
impl<L: NativeHostBaseLoan> Drop for OriginalFee<L> {
    fn drop(&mut self) {
        if let Some(loan) = self.loan.as_ref() {
            loan.poison_original();
        }
    }
}
struct Lifetime {
    fee: OnceLock<Box<dyn Fee>>,
}
impl Drop for Lifetime {
    fn drop(&mut self) {
        if let Some(fee) = self.fee.get() {
            fee.poison();
        }
    }
}
struct Owner(Option<Arc<Lifetime>>);
impl Clone for Owner {
    fn clone(&self) -> Self {
        Self(Some(self.0.as_ref().expect("watch owner").clone()))
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        let Some(owner) = self.0.take() else {
            return;
        };
        if std::thread::panicking() {
            if let Some(fee) = owner.fee.get() {
                fee.poison();
            }
            std::mem::forget(owner);
            return;
        }
        let Some(mut value) = Arc::into_inner(owner) else {
            return;
        };
        // Only wrappers own Lifetime. Every corresponding real watch handle
        // has already completed Drop, so Shared fields/backends AND Arc shell
        // are free. This actual Lifetime Arc shell is free before value exists.
        let fee = value.fee.take();
        drop(value);
        if let Some(fee) = fee {
            fee.release(FeeEnd::ActualSourcePhysicallyFree);
        }
    }
}
pub(super) struct Sender {
    inner: Option<watch::Sender<u64>>,
    owner: Owner,
}
/// SAME job-change Receiver semantics, keeping only the independent data loan.
/// No bare watch Receiver can escape this source's lastphysicalfree fence.
pub struct NativeJobChangesReceiver {
    inner: Option<watch::Receiver<u64>>,
    owner: Owner,
}
impl fmt::Debug for NativeJobChangesReceiver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeJobChangesReceiver")
            .finish_non_exhaustive()
    }
}
impl Clone for NativeJobChangesReceiver {
    fn clone(&self) -> Self {
        Self {
            inner: Some(self.inner.as_ref().expect("watch receiver").clone()),
            owner: self.owner.clone(),
        }
    }
}
impl NativeJobChangesReceiver {
    pub fn borrow(&self) -> watch::Ref<'_, u64> {
        self.inner.as_ref().expect("watch receiver").borrow()
    }
    pub fn borrow_and_update(&mut self) -> watch::Ref<'_, u64> {
        self.inner
            .as_mut()
            .expect("watch receiver")
            .borrow_and_update()
    }
    pub fn has_changed(&self) -> Result<bool, watch::error::RecvError> {
        self.inner.as_ref().expect("watch receiver").has_changed()
    }
    pub async fn changed(&mut self) -> Result<(), watch::error::RecvError> {
        self.inner.as_mut().expect("watch receiver").changed().await
    }
}
impl Sender {
    pub(super) fn new(value: u64) -> Self {
        Self {
            inner: Some(watch::Sender::new(value)),
            owner: Owner(Some(Arc::new(Lifetime {
                fee: OnceLock::new(),
            }))),
        }
    }
    pub(super) fn send_modify(&self, update: impl FnOnce(&mut u64)) {
        self.inner
            .as_ref()
            .expect("watch sender")
            .send_modify(update)
    }
    pub(super) fn subscribe(&self) -> NativeJobChangesReceiver {
        NativeJobChangesReceiver {
            inner: Some(self.inner.as_ref().expect("watch sender").subscribe()),
            owner: self.owner.clone(),
        }
    }
    pub(super) fn require_paid(&self) -> Result<(), E> {
        if self.owner.0.as_ref().and_then(|s| s.fee.get()).is_some() {
            Ok(())
        } else {
            Err(E::FailedPrecondition)
        }
    }
    fn adopt<P: NativeHostBasePayer>(&self, payer: &P) -> Result<(), E>
    where
        P::Loan: Sync,
    {
        let state = self.owner.0.as_ref().ok_or(E::FailedPrecondition)?;
        if let Some(fee) = state.fee.get() {
            return if payer.matches(fee.loan()) {
                Ok(())
            } else {
                Err(E::PermissionDenied)
            };
        }
        payer.check_current()?;
        let layout = WorkerConnection::job_changes_watch_source_layout::<P::Loan>()?;
        let loan = payer.reserve(layout)?;
        let (shared, shared_layout) = self
            .inner
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .native_source_allocation_identity()
            .map_err(|_| E::FailedPrecondition)?;
        let controls = watch::native_ordinary_source_requested_layouts::<u64>()
            .map_err(|_| E::FailedPrecondition)?;
        let backends = controls[1..]
            .iter()
            .try_fold(0usize, |sum, item| sum.checked_add(item.layout.size()))
            .ok_or(E::CapacityExceeded)?;
        super::source_thread::financial_observe(
            22,
            layout.size(),
            shared,
            shared_layout.size(),
            backends,
        );
        super::source_thread::financial_observe(27, self as *const Sender as usize, shared, 0, 0);
        let fee: Box<dyn Fee> = Box::new(OriginalFee {
            loan: ManuallyDrop::new(Some(loan)),
        });
        if let Err(unused) = state.fee.set(fee) {
            let same = state
                .fee
                .get()
                .is_some_and(|installed| payer.matches(installed.loan()));
            unused.release(FeeEnd::UnusedNeverInstalled);
            if !same {
                return Err(E::PermissionDenied);
            }
        }
        Ok(())
    }
}
impl Drop for Sender {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(inner) = self.inner.take() {
                std::mem::forget(inner);
            }
            return;
        }
        drop(self.inner.take()); // actualwatchSender and its Shared Arc drop ended
        drop(std::mem::replace(&mut self.owner, Owner(None)));
    }
}
impl Drop for NativeJobChangesReceiver {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(inner) = self.inner.take() {
                std::mem::forget(inner);
            }
            return;
        }
        drop(self.inner.take()); // Ref cannot outlive &self; no Weak/raw handle API
        drop(std::mem::replace(&mut self.owner, Owner(None)));
    }
}
fn arc_layout<T>() -> Result<Layout, E> {
    Layout::new::<[usize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(l, _)| l.pad_to_align())
        .map_err(|_| E::CapacityExceeded)
}
impl WorkerConnection {
    /// Independent existing ordinary-born Shared/9Notify/backend and data-only
    /// owner/fee working. This is a fixed u64 source, no generic T qualification.
    pub fn job_changes_watch_source_layout<L: NativeHostBaseLoan>() -> Result<Layout, E> {
        let controls = tokio::sync::watch::native_ordinary_source_requested_layouts::<u64>()
            .map_err(|_| E::FailedPrecondition)?;
        let mut bytes = arc_layout::<Lifetime>()?
            .size()
            .checked_add(Layout::new::<OriginalFee<L>>().size())
            .and_then(|n| n.checked_add(Layout::new::<Lifetime>().size()))
            .and_then(|n| {
                n.checked_add(
                    Layout::new::<(Sender, NativeJobChangesReceiver, OriginalFee<L>)>().size(),
                )
            })
            .and_then(|n| {
                n.checked_add(Layout::new::<[bytes::native_funding::RequestedLayout; 10]>().size())
            })
            .and_then(|n| n.checked_add(Layout::new::<FeeEnd>().size()))
            .and_then(|n| {
                n.checked_add(if cfg!(feature = "hdfs-reader-test-barriers") {
                    Layout::new::<(u32, usize, usize, usize, usize)>().size()
                } else {
                    0
                })
            })
            .ok_or(E::CapacityExceeded)?;
        for part in controls {
            bytes = bytes
                .checked_add(part.layout.size())
                .ok_or(E::CapacityExceeded)?;
        }
        Layout::from_size_align(bytes, std::mem::align_of::<usize>())
            .map_err(|_| E::CapacityExceeded)
    }
    /// Adopt the actual SAME epoch ordinary watch from a real independent
    /// persistent payer before its firstnativeuse. The source grants no Ready.
    pub fn adopt_job_changes_watch<P: super::NativeConnectionControlFunding>(
        &self,
        payer: &P,
    ) -> Result<(), E>
    where
        P::Loan: Sync,
    {
        if self.native_connection_control_identity() != Ok(payer.connection_identity()) {
            return Err(E::PermissionDenied);
        }
        self.inner.job_changes.adopt(payer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Loan(Arc<AtomicUsize>);
    impl NativeHostBaseLoan for Loan {
        fn poison_original(&self) {}
    }
    impl Drop for Loan {
        fn drop(&mut self) {
            assert!(
                super::super::retirement::tests::both_freed(),
                "actualwatchShared andLifetimeArcs physicallyfree beforepersistentoriginalwatchloan"
            );
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    struct Payer(Arc<AtomicUsize>);
    impl NativeHostBasePayer for Payer {
        type Loan = Loan;
        fn check_current(&self) -> Result<(), E> {
            Ok(())
        }
        fn matches(&self, loan: &dyn Any) -> bool {
            loan.downcast_ref::<Loan>()
                .is_some_and(|loan| Arc::ptr_eq(&loan.0, &self.0))
        }
        fn reserve(&self, layout: Layout) -> Result<Loan, E> {
            assert_eq!(
                layout,
                WorkerConnection::job_changes_watch_source_layout::<Loan>()?
            );
            Ok(Loan(self.0.clone()))
        }
    }
    #[test]
    fn actual_ordinary_global_watch_late_receiver_preserves_value_and_last_system_free_before_independent_original_credit()
     {
        let returned = Arc::new(AtomicUsize::new(0));
        let payer = Payer(returned.clone());
        let sender = Sender::new(3);
        let mut receiver = sender.subscribe();
        let mut late = receiver.clone();
        sender.adopt(&payer).unwrap();
        sender.adopt(&payer).unwrap();
        sender.send_modify(|value| *value = 7);
        assert_eq!(*receiver.borrow_and_update(), 7);
        assert_eq!(*late.borrow(), 7);
        let (shared, _) = sender
            .inner
            .as_ref()
            .unwrap()
            .native_source_allocation_identity()
            .unwrap();
        let state = sender.owner.0.as_ref().unwrap();
        let (_, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Lifetime>())
            .unwrap();
        let lifetime = (Arc::as_ptr(state) as usize).checked_sub(offset).unwrap();
        let _serial = super::super::retirement::tests::watch_two(shared, lifetime);
        drop(receiver);
        drop(sender);
        assert_eq!(
            returned.load(Ordering::SeqCst),
            0,
            "lateordinaryreceiverstillownsShared+samewatchoriginal"
        );
        assert_eq!(*late.borrow_and_update(), 7);
        drop(late);
        assert_eq!(returned.load(Ordering::SeqCst), 1);
        assert!(super::super::retirement::tests::both_freed());
        super::super::retirement::tests::clear_two();
    }
}
