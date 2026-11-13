#![cfg(test)]
use std::{alloc::{GlobalAlloc,Layout,System},sync::{Arc,Mutex,atomic::{AtomicUsize,AtomicBool,Ordering}},task::{Context,Wake,Waker},future::Future};
use tokio_util::sync::{NativeCancellationToken,NativeCancellationControlOwner,NativeCancellationError};
static SERIAL:Mutex<()>=Mutex::new(());
static ARMED:AtomicBool=AtomicBool::new(false);
static ALLOCS:AtomicUsize=AtomicUsize::new(0);
static WANT_SIZE:AtomicUsize=AtomicUsize::new(0);
static WANT_ALIGN:AtomicUsize=AtomicUsize::new(0);
static TARGET:AtomicUsize=AtomicUsize::new(0);
static FREED:AtomicBool=AtomicBool::new(false);
struct Observed;
// SAFETY: unchanged System allocator; exact target identity captured before
// real dealloc, and the same identity reported only after System.free.
unsafe impl GlobalAlloc for Observed {
    unsafe fn alloc(&self,l:Layout)->*mut u8 {
        let p=unsafe{System.alloc(l)};
        if ARMED.load(Ordering::Acquire){ALLOCS.fetch_add(1,Ordering::AcqRel);
            if l.size()==WANT_SIZE.load(Ordering::Acquire)&&l.align()==WANT_ALIGN.load(Ordering::Acquire){let _=TARGET.compare_exchange(0,p as usize,Ordering::AcqRel,Ordering::Acquire);}}
        p
    }
    unsafe fn dealloc(&self,p:*mut u8,l:Layout){
        let watched=TARGET.load(Ordering::Acquire)==p as usize;
        unsafe{System.dealloc(p,l)};
        if watched {FREED.store(true,Ordering::Release);}
    }
}
#[global_allocator]static ALLOCATOR:Observed=Observed;
struct Owner{settled:Arc<AtomicBool>}
// SAFETY: isolated actual-source fixture only; not application payment/profile.
// Actual native Arc free AND this concrete owner Box free precede settlement.
unsafe impl NativeCancellationControlOwner for Owner{
    fn destroy(self:Box<Self>){
        #[allow(clippy::boxed_local)]#[inline(never)]fn unbox(v:Box<Owner>)->Owner{*v}
        let value=unbox(self);assert!(FREED.load(Ordering::Acquire),"actual native root Arc before original control credit");
        value.settled.store(true,Ordering::Release);
    }
}
fn native()->(NativeCancellationToken,tokio_util::sync::NativeCancellationControlKeeper,Arc<AtomicBool>){
    let settled=Arc::new(AtomicBool::new(false));let owner=Box::new(Owner{settled:settled.clone()});
    let l=NativeCancellationToken::native_control_requested_layout().unwrap();WANT_SIZE.store(l.size(),Ordering::Release);WANT_ALIGN.store(l.align(),Ordering::Release);TARGET.store(0,Ordering::Release);FREED.store(false,Ordering::Release);ALLOCS.store(0,Ordering::Release);ARMED.store(true,Ordering::Release);
    // SAFETY: component external original-control fixture, no native qualifier.
    let(token,keeper)=unsafe{NativeCancellationToken::from_prepaid_control(owner)};
    ARMED.store(false,Ordering::Release);assert_eq!(ALLOCS.load(Ordering::Acquire),1,"only full actual root Arc; no lazy native mutex");assert_ne!(TARGET.load(Ordering::Acquire),0);
    (token,keeper,settled)
}
#[derive(Debug)]struct CountWake(AtomicUsize);
impl Wake for CountWake{fn wake(self:Arc<Self>){self.0.fetch_add(1,Ordering::AcqRel);}fn wake_by_ref(self:&Arc<Self>){self.0.fetch_add(1,Ordering::AcqRel);}}
#[test]fn native_root_clone_cancel_owned_wait_and_dropguard_keep_original_until_actual_outer_free(){
    let _serial=SERIAL.lock().unwrap();let(token,keeper,settled)=native();let clone=token.clone();assert!(token.is_same_root(&clone));
    {let owned=clone.clone().cancelled_owned();let mut owned=std::pin::pin!(owned);let waker=Waker::noop();let mut cx=Context::from_waker(waker);assert!(owned.as_mut().poll(&mut cx).is_pending());
        token.cancel();assert!(clone.is_cancelled());assert!(owned.as_mut().poll(&mut cx).is_ready());}
    assert!(!settled.load(Ordering::Acquire));let keeper=keeper.try_destroy().expect_err("live actual root aliases");
    drop(clone);drop(token);keeper.try_destroy().unwrap();assert!(settled.load(Ordering::Acquire));
}
#[test]fn native_waiters_wake_all_and_no_lazy_alloc_after_constructor(){
    let _serial=SERIAL.lock().unwrap();let(token,keeper,settled)=native();let wake=Arc::new(CountWake(AtomicUsize::new(0)));let waker=Waker::from(wake.clone());let mut cx=Context::from_waker(&waker);
    {let a=token.cancelled();let b=token.cancelled();let mut a=std::pin::pin!(a);let mut b=std::pin::pin!(b);
        ALLOCS.store(0,Ordering::Release);ARMED.store(true,Ordering::Release);
        assert!(a.as_mut().poll(&mut cx).is_pending());assert!(b.as_mut().poll(&mut cx).is_pending());token.cancel();
        assert!(a.as_mut().poll(&mut cx).is_ready());assert!(b.as_mut().poll(&mut cx).is_ready());
        ARMED.store(false,Ordering::Release);assert_eq!(ALLOCS.load(Ordering::Acquire),0);assert_eq!(wake.0.load(Ordering::Acquire),2);}
    drop(token);keeper.try_destroy().unwrap();assert!(settled.load(Ordering::Acquire));
}
#[test]fn native_pre_cancel_and_drop_waiter_and_checked_children_preserve_worker_independence(){
    let _serial=SERIAL.lock().unwrap();let(token,keeper,settled)=native();let worker=tokio_util::sync::CancellationToken::new();let waker=Waker::noop();let mut cx=Context::from_waker(waker);
    {let f=token.cancelled();let mut f=std::pin::pin!(f);assert!(f.as_mut().poll(&mut cx).is_pending());}
    assert_eq!(token.try_child_token().unwrap_err(),NativeCancellationError::ChildrenUnsupported);
    drop(token.clone().drop_guard());assert!(token.is_cancelled());assert!(!worker.is_cancelled());
    {let f=token.cancelled();let mut f=std::pin::pin!(f);assert!(f.as_mut().poll(&mut cx).is_ready());}
    drop(token);keeper.try_destroy().unwrap();assert!(settled.load(Ordering::Acquire));
}
#[test]fn native_notify_one_permit_pre_notification_drop_waiter_and_ordinary_compatibility(){
    let _serial=SERIAL.lock().unwrap();let waker=Waker::noop();let mut cx=Context::from_waker(waker);
    for native in [false,true]{
        // SAFETY: isolated inline source control test; no application qualifier.
        let notify=if native{unsafe{tokio::sync::Notify::from_prepaid_native_control()}}else{tokio::sync::Notify::new()};
        notify.notify_one();{let f=notify.notified();let mut f=std::pin::pin!(f);assert!(f.as_mut().poll(&mut cx).is_ready());}
        {let f=notify.notified();let mut f=std::pin::pin!(f);assert!(f.as_mut().poll(&mut cx).is_pending());}
        {let f=notify.notified();let mut f=std::pin::pin!(f);assert!(f.as_mut().poll(&mut cx).is_pending());notify.notify_one();assert!(f.as_mut().poll(&mut cx).is_ready());}
        let f=notify.notified();notify.notify_waiters();let mut f=std::pin::pin!(f);assert!(f.as_mut().poll(&mut cx).is_ready());
    }
}
