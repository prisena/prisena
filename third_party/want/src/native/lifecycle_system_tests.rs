//! Test-only actual source pointers/layouts/generation observer. No product
//! layout, feature, API, payment implementation or default behavior changes.
use crate::{native::{self,Owner},SharedGiver,Taker};
use std::{alloc::{GlobalAlloc,Layout,System},any::Any,cell::Cell,sync::{Arc,Mutex,atomic::{AtomicU64,AtomicUsize,Ordering}},task::{Context,Poll,Wake,Waker}};
static SERIAL:Mutex<()>=Mutex::new(());
static NEXT:AtomicU64=AtomicU64::new(1);static ACTIVE:AtomicU64=AtomicU64::new(0);
static EVENT_COUNT:AtomicUsize=AtomicUsize::new(0);static OWNER_COUNT:AtomicUsize=AtomicUsize::new(0);
struct Slot{pointer:AtomicUsize,size:AtomicUsize,align:AtomicUsize,generation:AtomicU64}
impl Slot{const fn empty()->Self{Self{pointer:AtomicUsize::new(0),size:AtomicUsize::new(0),align:AtomicUsize::new(0),generation:AtomicU64::new(0)}}}
static EVENTS:[Slot;16]=[const{Slot::empty()};16];static KEYS:[Slot;8]=[const{Slot::empty()};8];static FREED:[AtomicU64;8]=[const{AtomicU64::new(0)};8];
thread_local!{static ARM:Cell<bool>=const{Cell::new(false)};}
#[derive(Clone,Copy)]struct Snapshot{pointer:usize,size:usize,align:usize,generation:u64}
fn snapshot(slot:&Slot)->Snapshot{Snapshot{pointer:slot.pointer.load(Ordering::SeqCst),size:slot.size.load(Ordering::SeqCst),align:slot.align.load(Ordering::SeqCst),generation:slot.generation.load(Ordering::SeqCst)}}
fn same(a:Snapshot,b:Snapshot)->bool{a.pointer==b.pointer&&a.size==b.size&&a.align==b.align&&a.generation==b.generation}
fn store(slot:&Slot,key:Snapshot){slot.pointer.store(key.pointer,Ordering::SeqCst);slot.size.store(key.size,Ordering::SeqCst);slot.align.store(key.align,Ordering::SeqCst);slot.generation.store(key.generation,Ordering::SeqCst);}
struct Observed;
unsafe impl GlobalAlloc for Observed{
    unsafe fn alloc(&self,layout:Layout)->*mut u8{
        let pointer=unsafe{System.alloc(layout)};let generation=ACTIVE.load(Ordering::SeqCst);
        if generation!=0&&ARM.try_with(Cell::get).unwrap_or(false){let index=EVENT_COUNT.fetch_add(1,Ordering::SeqCst);if index<EVENTS.len(){store(&EVENTS[index],Snapshot{pointer:pointer as usize,size:layout.size(),align:layout.align(),generation});}}
        pointer
    }
    unsafe fn dealloc(&self,pointer:*mut u8,layout:Layout){
        // Bind the FULL exact key BEFORE actual System free. Never reread a
        // mutable global pointer after free and assign that event to a reused
        // allocation or another scoped generation.
        let generation=ACTIVE.load(Ordering::SeqCst);let before: [Snapshot;8]=std::array::from_fn(|i|snapshot(&KEYS[i]));
        let matched:[bool;8]=std::array::from_fn(|i|generation!=0&&before[i].generation==generation&&before[i].pointer==pointer as usize&&before[i].size==layout.size()&&before[i].align==layout.align());
        unsafe{System.dealloc(pointer,layout)};
        for i in 0..8{if matched[i]&&ACTIVE.load(Ordering::SeqCst)==generation&&same(snapshot(&KEYS[i]),before[i]){FREED[i].store(generation,Ordering::SeqCst);}}
    }
}
#[global_allocator]static ALLOCATOR:Observed=Observed;
fn begin(){let generation=NEXT.fetch_add(1,Ordering::SeqCst);ACTIVE.store(generation,Ordering::SeqCst);EVENT_COUNT.store(0,Ordering::SeqCst);OWNER_COUNT.store(0,Ordering::SeqCst);for i in 0..8{store(&KEYS[i],Snapshot{pointer:0,size:0,align:0,generation:0});FREED[i].store(0,Ordering::SeqCst);}}
fn finish(){ARM.with(|arm|arm.set(false));ACTIVE.store(0,Ordering::SeqCst);}
fn bind(index:usize,pointer:usize,layout:Layout){
    let key=Snapshot{pointer,size:layout.size(),align:layout.align(),generation:ACTIVE.load(Ordering::SeqCst)};
    let events=EVENT_COUNT.load(Ordering::SeqCst).min(EVENTS.len());assert_eq!((0..events).filter(|i|same(snapshot(&EVENTS[*i]),key)).count(),1,"actual constructor pointer/Layout must bind exactly one real System allocation event in this generation");store(&KEYS[index],key);
}
fn freed(index:usize)->bool{FREED[index].load(Ordering::SeqCst)==ACTIVE.load(Ordering::SeqCst)&&ACTIVE.load(Ordering::SeqCst)!=0}
fn born()->(SharedGiver,Taker){
    ARM.with(|arm|arm.set(true));let(giver,taker)=crate::new();ARM.with(|arm|arm.set(false));let shared=giver.shared();
    // Exact actual Arc data pointer from this REAL constructor, inside its
    // source-private test module. The selected source's actual Arc header
    // offset/Layout is verified against the real recorded allocator request.
    let offset=Layout::new::<[usize;2]>().extend(Layout::new::<super::super::Inner>()).unwrap().1;
    let pointer=(Arc::as_ptr(&shared.inner) as usize).checked_sub(offset).unwrap();bind(0,pointer,native::requested_arc_layout().unwrap());(shared,taker)
}
struct Original{live:AtomicUsize,credits:AtomicUsize,limit:usize}
struct Paid{original:Arc<Original>,amount:usize,slot:usize,generation:u64,panic:bool}
unsafe impl Owner for Paid{
    fn same_original(&self,original:&dyn Any)->bool{original.downcast_ref::<Arc<Original>>().is_some_and(|actual|Arc::ptr_eq(actual,&self.original))}
    fn destroy(self:Box<Self>){
        #[inline(never)]#[allow(clippy::boxed_local)]fn unbox(value:Box<Paid>)->Paid{*value}
        let value=unbox(self);assert_eq!(ACTIVE.load(Ordering::SeqCst),value.generation);assert!(freed(value.slot));assert!(freed(0),"actual complete source Arc System free BEFORE published original credit");assert!(!value.panic,"intentional actual owner panic after physical Box free");value.original.live.fetch_sub(value.amount,Ordering::SeqCst);value.original.credits.fetch_add(1,Ordering::SeqCst);
    }
    fn discard_uninstalled(self:Box<Self>){
        #[inline(never)]#[allow(clippy::boxed_local)]fn unbox(value:Box<Paid>)->Paid{*value}
        let value=unbox(self);assert_eq!(ACTIVE.load(Ordering::SeqCst),value.generation);assert!(freed(value.slot));assert!(!freed(0),"only a genuine prospective UNUSED claim may retire with ordinary Arc live");value.original.live.fetch_sub(value.amount,Ordering::SeqCst);value.original.credits.fetch_add(1,Ordering::SeqCst);
    }
}
fn make_original(limit:usize)->Arc<Original>{Arc::new(Original{live:AtomicUsize::new(0),credits:AtomicUsize::new(0),limit})}
fn owner(original:&Arc<Original>,panic:bool)->Result<Box<dyn Owner>,()> {
    let amount=native::requested_arc_layout().unwrap().size()+Layout::new::<Paid>().size();
    original.live.fetch_update(Ordering::SeqCst,Ordering::SeqCst,|live|live.checked_add(amount).filter(|total|*total<=original.limit)).map_err(|_|())?;
    let slot=1+OWNER_COUNT.fetch_add(1,Ordering::SeqCst);assert!(slot<KEYS.len());let generation=ACTIVE.load(Ordering::SeqCst);
    ARM.with(|arm|arm.set(true));let owner=Box::new(Paid{original:original.clone(),amount,slot,generation,panic});ARM.with(|arm|arm.set(false));
    bind(slot,&*owner as *const Paid as usize,Layout::new::<Paid>());Ok(owner)
}
#[test]
fn actual_arc_late_alias_close_generation_ptr_layout_system_free_before_published_credit(){
    let _serial=SERIAL.lock().unwrap();begin();let(shared,taker)=born();let expected=shared.clone();let original=make_original(usize::MAX);
    let keeper=unsafe{shared.try_adopt_prepaid_owner(&expected,&original,owner(&original,false).unwrap())}.unwrap_or_else(|_|panic!("actual source adoption"));let keeper=keeper.try_retire().unwrap_err();assert!(!freed(0));drop(taker);assert!(shared.is_canceled());drop(shared);let keeper=keeper.try_retire().unwrap_err();assert!(original.live.load(Ordering::SeqCst)>0);drop(expected);keeper.try_retire().unwrap();assert!(freed(0));assert_eq!(original.live.load(Ordering::SeqCst),0);finish();
}
#[test]
fn actual_same_object_foreign_original_rejected_with_same_box_and_no_marker(){
    let _serial=SERIAL.lock().unwrap();begin();let(shared,taker)=born();let original=make_original(usize::MAX);let foreign=make_original(usize::MAX);
    let paid=owner(&original,false).unwrap();let pointer=&*paid as *const dyn Owner as *const () as usize;
    let(error,paid)=unsafe{shared.try_adopt_prepaid_owner(&shared,&foreign,paid)}.unwrap_err();assert_eq!(error,native::Error::Foreign);assert_eq!(&*paid as *const dyn Owner as *const () as usize,pointer);assert!(!shared.native_is_original(&shared,&original).unwrap());assert_eq!(foreign.live.load(Ordering::SeqCst),0);paid.discard_uninstalled();assert_eq!(original.live.load(Ordering::SeqCst),0);drop(shared);drop(taker);finish();
}
#[test]
fn actual_foreign_want_object_refuses_no_install_no_new_original(){
    let _serial=SERIAL.lock().unwrap();begin();let(shared,taker)=born();let(other,other_taker)=crate::new();let foreign=other.shared();let original=make_original(usize::MAX);let paid=owner(&original,false).unwrap();let(error,paid)=unsafe{shared.try_adopt_prepaid_owner(&foreign,&original,paid)}.unwrap_err();assert_eq!(error,native::Error::Foreign);paid.discard_uninstalled();assert_eq!(original.live.load(Ordering::SeqCst),0);assert!(!shared.native_is_original(&shared,&original).unwrap());drop(foreign);drop(other_taker);drop(shared);drop(taker);finish();
}
#[test]
fn actual_capacity_refusal_before_owner_ctor_zero_box_and_ordinary_source_preserved(){
    let _serial=SERIAL.lock().unwrap();begin();let(shared,taker)=born();let original=make_original(0);let events=EVENT_COUNT.load(Ordering::SeqCst);assert!(owner(&original,false).is_err());assert_eq!(EVENT_COUNT.load(Ordering::SeqCst),events);assert_eq!(OWNER_COUNT.load(Ordering::SeqCst),0);assert_eq!(original.live.load(Ordering::SeqCst),0);assert!(!shared.native_is_original(&shared,&original).unwrap());drop(shared);drop(taker);finish();
}
#[test]
fn actual_installed_duplicate_only_unused_new_owner_returns_old_published_loan_stays(){
    let _serial=SERIAL.lock().unwrap();begin();let(shared,taker)=born();let original=make_original(usize::MAX);let keeper=unsafe{shared.try_adopt_prepaid_owner(&shared,&original,owner(&original,false).unwrap())}.unwrap_or_else(|_|panic!("first actual source"));let held=original.live.load(Ordering::SeqCst);let(error,unused)=unsafe{shared.try_adopt_prepaid_owner(&shared,&original,owner(&original,false).unwrap())}.unwrap_err();assert_eq!(error,native::Error::Installed);unused.discard_uninstalled();assert_eq!(original.live.load(Ordering::SeqCst),held);assert!(!freed(1));assert!(freed(2));assert!(!freed(0));drop(shared);drop(taker);keeper.try_retire().unwrap();assert!(freed(1));assert_eq!(original.live.load(Ordering::SeqCst),0);finish();
}
#[test]
fn actual_published_later_failure_unknown_drop_retains_whole_arc_owner_and_debt(){
    let _serial=SERIAL.lock().unwrap();begin();let(shared,taker)=born();let original=make_original(usize::MAX);let keeper=unsafe{shared.try_adopt_prepaid_owner(&shared,&original,owner(&original,false).unwrap())}.unwrap_or_else(|_|panic!("actual source"));let held=original.live.load(Ordering::SeqCst);drop(keeper);assert!(shared.native_is_original(&shared,&original).unwrap());drop(shared);drop(taker);assert!(!freed(0));assert!(!freed(1));assert_eq!(original.live.load(Ordering::SeqCst),held);assert_eq!(original.credits.load(Ordering::SeqCst),0);finish();
}
#[test]
fn actual_owner_panic_after_source_and_owner_system_free_never_credits_original(){
    let _serial=SERIAL.lock().unwrap();begin();let(shared,taker)=born();let original=make_original(usize::MAX);let keeper=unsafe{shared.try_adopt_prepaid_owner(&shared,&original,owner(&original,true).unwrap())}.unwrap_or_else(|_|panic!("actual source"));drop(shared);drop(taker);assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(||keeper.try_retire())).is_err());assert!(freed(0));assert!(freed(1));assert!(original.live.load(Ordering::SeqCst)>0);assert_eq!(original.credits.load(Ordering::SeqCst),0);finish();
}
struct CountWake(AtomicUsize);impl Wake for CountWake{fn wake(self:Arc<Self>){self.0.fetch_add(1,Ordering::SeqCst);}fn wake_by_ref(self:&Arc<Self>){self.0.fetch_add(1,Ordering::SeqCst);}}
#[test]fn ordinary_shared_clones_cancel(){let _serial=SERIAL.lock().unwrap();let(giver,mut taker)=crate::new();let shared=giver.shared();let clone=shared.clone();taker.want();assert!(clone.is_wanting());taker.cancel();assert!(shared.is_canceled());assert!(clone.is_canceled());}
#[test]fn ordinary_moving_waker_notifies_both(){let _serial=SERIAL.lock().unwrap();let(mut giver,mut taker)=crate::new();let a=Arc::new(CountWake(AtomicUsize::new(0)));let b=Arc::new(CountWake(AtomicUsize::new(0)));let wa=Waker::from(a.clone());let wb=Waker::from(b.clone());assert!(giver.poll_want(&mut Context::from_waker(&wa)).is_pending());assert!(giver.poll_want(&mut Context::from_waker(&wb)).is_pending());assert_eq!(a.0.load(Ordering::SeqCst),1);taker.want();assert_eq!(b.0.load(Ordering::SeqCst),1);assert!(matches!(giver.poll_want(&mut Context::from_waker(&wb)),Poll::Ready(Ok(()))));}
#[test]fn ordinary_cross_thread_close_wakes_actual_task(){let _serial=SERIAL.lock().unwrap();let(mut giver,taker)=crate::new();let wake=Arc::new(CountWake(AtomicUsize::new(0)));let waker=Waker::from(wake.clone());assert!(giver.poll_want(&mut Context::from_waker(&waker)).is_pending());std::thread::spawn(move||drop(taker)).join().unwrap();assert_eq!(wake.0.load(Ordering::SeqCst),1);assert!(matches!(giver.poll_want(&mut Context::from_waker(&waker)),Poll::Ready(Err(_))));}
#[test]fn ordinary_give_resets_want_not_close(){let _serial=SERIAL.lock().unwrap();let(giver,mut taker)=crate::new();assert!(!giver.give());taker.want();assert!(giver.give());assert!(!giver.give());assert!(!giver.is_canceled());taker.want();assert!(giver.is_wanting());}
#[test]fn ordinary_repeat_want_all_shared_close(){let _serial=SERIAL.lock().unwrap();let(giver,mut taker)=crate::new();let shared=giver.shared();let one=shared.clone();let two=shared.clone();taker.want();taker.want();assert!(one.is_wanting());assert!(two.is_wanting());taker.cancel();assert!(shared.is_canceled());assert!(one.is_canceled());assert!(two.is_canceled());}
