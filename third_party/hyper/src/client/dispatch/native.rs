//! One actual pointer-only dispatch FIFO. This is source ownership, never a
//! payer, current/Source constructor or native/profile admission witness.
use super::{Callback,Envelope};
use bytes::native_funding::{AllocationRequest,Charge,ConnectionControlScopeRef,Error,IpcCharge,RequestedLayout,Role,ScopeRef};
use std::{alloc::Layout,mem::ManuallyDrop,ptr::NonNull,task::{Context,Poll}};
use tokio::sync::mpsc::{self,NativeMessagePtr};

pub(super) enum Tx<T,U>{
    Ordinary(mpsc::UnboundedSender<Envelope<T,U>>),
    Native{sender:mpsc::UnboundedSender<NativeMessagePtr>,codec:Codec<T,U>},
}
pub(super) enum Rx<T,U>{
    Ordinary(mpsc::UnboundedReceiver<Envelope<T,U>>),
    Native{receiver:mpsc::UnboundedReceiver<NativeMessagePtr>,codec:Codec<T,U>},
}
// These concrete function items are installed ONLY by the actual Send source
// constructor. The generic ordinary API retains support for non-Send values.
pub(super) struct Codec<T,U>{
    ordinary:fn(Envelope<T,U>)->NativeMessagePtr,
    current:fn(Envelope<T,U>,&ScopeRef)->Result<NativeMessagePtr,(Error,Envelope<T,U>)>,
    unused:fn(NativeMessagePtr)->Envelope<T,U>,
    receive:fn(NativeMessagePtr)->(T,Callback<T,U>),
}
impl<T,U> Copy for Codec<T,U>{}
impl<T,U> Clone for Codec<T,U>{fn clone(&self)->Self{*self}}
impl<T,U> Clone for Tx<T,U>{fn clone(&self)->Self{match self{Self::Ordinary(sender)=>Self::Ordinary(sender.clone()),Self::Native{sender,codec}=>Self::Native{sender:sender.clone(),codec:*codec}}}}

pub(super) fn channel<T:Send+'static,U:Send+'static>()->(Tx<T,U>,Rx<T,U>){
    let (sender,receiver)=mpsc::unbounded_channel();let codec=Codec{ordinary:ordinary::<T,U>,current:current::<T,U>,unused:unused::<T,U>,receive:receive::<T,U>};
    (Tx::Native{sender,codec},Rx::Native{receiver,codec})
}
#[derive(Clone)]
pub(crate) struct Origin{sender:mpsc::UnboundedSender<NativeMessagePtr>,want:want::SharedGiver}
impl Origin{
    pub(crate) fn is_closed(&self)->bool{self.sender.is_closed()||self.want.is_canceled()}
    pub(crate) fn is_same_source(&self,other:&Self)->bool{self.sender.same_channel(&other.sender)}
    pub(crate) fn try_adopt(&self,base:&ConnectionControlScopeRef,keeper:&mut Option<want::native::Retirement>)->Result<(),Error>{
        self.sender.try_adopt_connection_base(base)?;
        let actual=self.want.native_is_original(&self.want,base as &dyn std::any::Any).map_err(map_want_error)?;
        if actual{return if keeper.is_some(){Ok(())}else{Err(Error::UnknownOwnership)};}
        if keeper.is_some(){return Err(Error::UnknownOwnership);}
        let actual=want_requested_layouts()?;
        // SAFETY: only this actual named source/origin cold-install path
        // classifies these exact pure connection controls. No generic payload.
        let scope=unsafe{base.as_source_scope()};
        let fee=scope.reserve_request(AllocationRequest{actual:&actual,ipc:IpcCharge::Control})?;
        let owner=Box::new(WantOwner{base:Some(base.clone()),fee:ManuallyDrop::new(Some(fee))});
        // SAFETY: actual same Want and h2 objects came from ONE inherited-IO
        // source factory; caller checked expected h2 before this function. Arc
        // and actual Owner Box were paid BEFORE Box/adopt; returned keeper is
        // immediately retained OUTSIDE actual transport Roots in fixed slots.
        match unsafe{self.want.try_adopt_prepaid_owner(&self.want,base as &dyn std::any::Any,owner)}{
            Ok(value)=>{*keeper=Some(value);Ok(())},
            Err((error,owner))=>{owner.discard_uninstalled();Err(map_want_error(error))},
        }
    }
}
impl<T,U> Tx<T,U>{
    pub(super) fn origin(&self,want:&want::SharedGiver)->Option<Origin>{match self{Self::Native{sender,..}=>Some(Origin{sender:sender.clone(),want:want.clone()}),_=>None}}
    pub(super) fn send(&self,envelope:Envelope<T,U>)->Result<(),Envelope<T,U>>{
        match self{
            Self::Ordinary(sender)=>sender.send(envelope).map_err(|error|error.0),
            Self::Native{sender,codec}=>sender.send_source_pointer((codec.ordinary)(envelope)).map_err(|(_,pointer)|(codec.unused)(pointer)),
        }
    }
    pub(super) fn send_current(&self,envelope:Envelope<T,U>,scope:&ScopeRef)->Result<(),(Error,Envelope<T,U>)>{
        match self{
            Self::Ordinary(_)=>Err((Error::UnknownOwnership,envelope)),
            Self::Native{sender,codec}=>{
                let pointer=(codec.current)(envelope,scope)?;
                sender.send_native_pointer(pointer).map_err(|(error,pointer)|(error,(codec.unused)(pointer)))
            }
        }
    }
}
impl<T,U> Rx<T,U>{
    pub(super) fn close(&mut self){match self{Self::Ordinary(receiver)=>receiver.close(),Self::Native{receiver,..}=>receiver.close()}}
    pub(super) fn poll_recv(&mut self,cx:&mut Context<'_>)->Poll<Option<(T,Callback<T,U>)>>{
        match self{
            Self::Ordinary(receiver)=>receiver.poll_recv(cx).map(|item|item.map(|mut envelope|envelope.0.take().expect("ordinary source envelope"))),
            Self::Native{receiver,codec}=>receiver.poll_recv(cx).map(|item|item.map(codec.receive)),
        }
    }

}
struct Cell<T,U>{
    envelope:Option<Envelope<T,U>>,
    fee:ManuallyDrop<Option<Charge>>,
    scope:ManuallyDrop<Option<ScopeRef>>,
}
pub(crate) fn requested<T,U>()->[RequestedLayout;1]{[RequestedLayout{role:Role::Backing,layout:Layout::new::<Cell<T,U>>()}]}
pub(crate) struct Guard{pointer:NonNull<()>,destroy:unsafe fn(NonNull<()>)}
// SAFETY: only the private Send source constructor creates these affine guards.
unsafe impl Send for Guard{}
impl Drop for Guard{fn drop(&mut self){unsafe{(self.destroy)(self.pointer)};}}
fn ordinary<T:Send+'static,U:Send+'static>(envelope:Envelope<T,U>)->NativeMessagePtr{
    pointer(Box::new(Cell{envelope:Some(envelope),fee:ManuallyDrop::new(None),scope:ManuallyDrop::new(None)}))
}
fn current<T:Send+'static,U:Send+'static>(envelope:Envelope<T,U>,scope:&ScopeRef)->Result<NativeMessagePtr,(Error,Envelope<T,U>)>{
    let actual=requested::<T,U>();
    // This private HTTP2 reserve/reserved command contains only owned handles
    // to separately-funded headers/body bytes. Legacy scoped bootstrap is not
    // selected by the native caller; it uses direct same-h2 PING instead.
    let fee=match scope.reserve_request(AllocationRequest{actual:&actual,ipc:IpcCharge::Control}){Ok(fee)=>fee,Err(error)=>return Err((error,envelope))};
    Ok(pointer(Box::new(Cell{envelope:Some(envelope),fee:ManuallyDrop::new(Some(fee)),scope:ManuallyDrop::new(Some(scope.clone()))})))
}
fn pointer<T:Send+'static,U:Send+'static>(cell:Box<Cell<T,U>>)->NativeMessagePtr{
    let pointer=NonNull::from(Box::leak(cell)).cast();
    // SAFETY: exact unique Send Cell and consuming destructor remain paired.
    unsafe{NativeMessagePtr::from_source_raw(pointer,destroy::<T,U>)}
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T,U>(cell:Box<Cell<T,U>>)->Cell<T,U>{*cell}
unsafe fn destroy<T,U>(pointer:NonNull<()>){
    // SAFETY: this exact paired source codec exclusively owns the actual Box.
    let mut cell=unbox(unsafe{Box::from_raw(pointer.cast::<Cell<T,U>>().as_ptr())});
    drop(cell.envelope.take());
    drop(unsafe{ManuallyDrop::take(&mut cell.fee)});drop(unsafe{ManuallyDrop::take(&mut cell.scope)});
}
fn unused<T,U>(pointer:NativeMessagePtr)->Envelope<T,U>{
    let pointer=unsafe{pointer.into_source_raw()};let mut cell=unbox(unsafe{Box::from_raw(pointer.cast::<Cell<T,U>>().as_ptr())});
    let envelope=cell.envelope.take().expect("same unused source envelope");
    drop(unsafe{ManuallyDrop::take(&mut cell.fee)});drop(unsafe{ManuallyDrop::take(&mut cell.scope)});envelope
}
fn receive<T,U>(pointer:NativeMessagePtr)->(T,Callback<T,U>){
    let pointer=unsafe{pointer.into_source_raw()};let cell=unsafe{&mut *pointer.cast::<Cell<T,U>>().as_ptr()};
    let mut envelope=cell.envelope.take().expect("actual source envelope");let (value,mut callback)=envelope.0.take().expect("actual source parts");
    // The actual Cell Box and all its original charge/scope stay owned by this
    // affine Callback guard through dispatch/response/cancel, not refunded at
    // queue pop. The payload's external backings retain independent owners.
    callback.native=Some(Guard{pointer,destroy:destroy::<T,U>});(value,callback)
}


fn map_want_error(error:want::native::Error)->Error{match error{want::native::Error::Busy=>Error::Refused,want::native::Error::Layout=>Error::Capacity,want::native::Error::Foreign=>Error::ScopeMismatch,want::native::Error::Installed=>Error::UnknownOwnership}}
struct WantOwner{base:Option<ConnectionControlScopeRef>,fee:ManuallyDrop<Option<Charge>>}
pub(crate) fn want_requested_layouts()->Result<[RequestedLayout;2],Error>{
    Ok([RequestedLayout{role:Role::Shared,layout:want::native::requested_arc_layout().map_err(map_want_error)?},
        RequestedLayout{role:Role::Backing,layout:Layout::new::<WantOwner>()}])
}
// SAFETY: only the exact independently compiled source-family/actual-origin
// gate above issues this actual Box. Same-original lookup only compares the
// existing canonical Scope Arc; it allocates and locks NOTHING under TryLock.
unsafe impl want::native::Owner for WantOwner{
    fn same_original(&self,original:&dyn std::any::Any)->bool{original.downcast_ref::<ConnectionControlScopeRef>().is_some_and(|actual|self.base.as_ref().is_some_and(|base|base.is_same_scope(actual)))}
    fn destroy(self:Box<Self>){
        #[inline(never)]#[allow(clippy::boxed_local)]fn unbox(value:Box<WantOwner>)->WantOwner{*value}
        let mut owner=unbox(self);let fee=unsafe{ManuallyDrop::take(&mut owner.fee)};drop(owner.base.take());drop(owner);drop(fee);
    }
    fn discard_uninstalled(self:Box<Self>){
        // Only actual want API Err returns this NEVER-published prospective
        // owner. Free its actual Box before returning those genuinely unused
        // claims; an installed prefix is NEVER routed through this callback.
        #[inline(never)]#[allow(clippy::boxed_local)]fn unbox(value:Box<WantOwner>)->WantOwner{*value}
        let mut owner=unbox(self);let fee=unsafe{ManuallyDrop::take(&mut owner.fee)};drop(owner.base.take());drop(owner);drop(fee);
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use bytes::native_funding::{AllocationOwner,AllocationScope};
    use std::{alloc::{GlobalAlloc,System},sync::{Arc,Mutex,atomic::{AtomicBool,AtomicUsize,Ordering}}};
    static SERIAL:Mutex<()>=Mutex::new(());
    static SIZE:AtomicUsize=AtomicUsize::new(0);static ALIGN:AtomicUsize=AtomicUsize::new(0);static POINTER:AtomicUsize=AtomicUsize::new(0);
    static ALLOCS:AtomicUsize=AtomicUsize::new(0);static PAID:AtomicBool=AtomicBool::new(false);static BEFORE:AtomicUsize=AtomicUsize::new(0);static FREED:AtomicBool=AtomicBool::new(false);
    struct Observed;
    // SAFETY: unchanged System calls; only one exact source allocation is
    // observed, and physical free is recorded AFTER the real deallocator.
    unsafe impl GlobalAlloc for Observed{
        unsafe fn alloc(&self,layout:Layout)->*mut u8{let pointer=unsafe{System.alloc(layout)};
            if !pointer.is_null()&&SIZE.load(Ordering::Acquire)==layout.size()&&ALIGN.load(Ordering::Acquire)==layout.align(){
                if !PAID.load(Ordering::Acquire){BEFORE.fetch_add(1,Ordering::AcqRel);}ALLOCS.fetch_add(1,Ordering::AcqRel);let _=POINTER.compare_exchange(0,pointer as usize,Ordering::AcqRel,Ordering::Acquire);
            }pointer}
        unsafe fn dealloc(&self,pointer:*mut u8,layout:Layout){unsafe{System.dealloc(pointer,layout)};if POINTER.load(Ordering::Acquire)==pointer as usize{FREED.store(true,Ordering::Release);}}
    }
    #[global_allocator]static ALLOCATOR:Observed=Observed;
    struct Original{live:AtomicUsize,refuse:AtomicBool}
    struct Paid(Arc<Original>,usize);
    // SAFETY: finite exact component scope; actual complete Envelope Cell Box
    // must physically free before its concrete fee owner returns any credit.
    unsafe impl AllocationOwner for Paid{fn destroy(self:Box<Self>){
        #[inline(never)]#[allow(clippy::boxed_local)]fn unbox(value:Box<Paid>)->Paid{*value}
        let owner=unbox(self);assert!(FREED.load(Ordering::Acquire));owner.0.live.fetch_sub(owner.1,Ordering::AcqRel);
    }}
    // SAFETY: isolated private source Cell/explicit control fixture only, not
    // native application currency/source/origin/profile or complete transport.
    unsafe impl AllocationScope for Original{
        fn reserve(&self,_:&[RequestedLayout])->Result<Charge,Error>{Err(Error::ScopeMismatch)}
        fn reserve_request(self:Arc<Self>,request:AllocationRequest<'_>)->Result<Charge,Error>{
            if self.refuse.load(Ordering::Acquire){return Err(Error::Refused);}
            let expected=requested::<usize,usize>();
            if request.ipc!=IpcCharge::Control||request.actual.len()!=1||request.actual[0].role!=expected[0].role||request.actual[0].layout!=expected[0].layout{return Err(Error::InvalidRequest);}
            let size=expected[0].layout.size();self.live.fetch_add(size,Ordering::AcqRel);PAID.store(true,Ordering::Release);
            Ok(unsafe{Charge::from_prepaid_owner(Box::new(Paid(self,size)))})
        }
    }
    fn begin(){let layout=requested::<usize,usize>()[0].layout;SIZE.store(layout.size(),Ordering::Release);ALIGN.store(layout.align(),Ordering::Release);POINTER.store(0,Ordering::Release);ALLOCS.store(0,Ordering::Release);PAID.store(false,Ordering::Release);BEFORE.store(0,Ordering::Release);FREED.store(false,Ordering::Release);}
    #[test]
    fn actual_current_envelope_cell_paid_before_box_same_callback_keeps_outer_until_system_free_then_credit(){
        let _serial=SERIAL.lock().unwrap();let original=Arc::new(Original{live:AtomicUsize::new(0),refuse:AtomicBool::new(false)});
        let scope=unsafe{ScopeRef::from_prepaid_scope(original.clone())};let (reply,mut result)=tokio::sync::oneshot::channel();begin();
        let pointer=current::<usize,usize>(Envelope(Some((17,Callback::no_retry(reply)))),&scope).unwrap_or_else(|_|panic!("actual current Cell original payment"));assert_eq!(BEFORE.load(Ordering::Acquire),0);assert_eq!(ALLOCS.load(Ordering::Acquire),1);
        let (value,callback)=receive::<usize,usize>(pointer);assert_eq!(value,17);assert!(original.live.load(Ordering::Acquire)>0);assert!(!FREED.load(Ordering::Acquire),"popping/moving data does NOT destroy or refinance actual outer Cell");
        callback.send(Ok(29));assert!(FREED.load(Ordering::Acquire));assert_eq!(original.live.load(Ordering::Acquire),0);assert_eq!(result.try_recv().unwrap().unwrap(),29);SIZE.store(0,Ordering::Release);
    }
    #[test]
    fn actual_current_envelope_refusal_returns_same_unused_value_and_constructs_no_cell_or_fallback(){
        let _serial=SERIAL.lock().unwrap();let original=Arc::new(Original{live:AtomicUsize::new(0),refuse:AtomicBool::new(true)});
        let scope=unsafe{ScopeRef::from_prepaid_scope(original.clone())};let (reply,result)=tokio::sync::oneshot::channel();begin();
        let (error,mut envelope)=current(Envelope(Some((71usize,Callback::<usize,usize>::no_retry(reply)))),&scope).unwrap_err();assert_eq!(error,Error::Refused);
        assert_eq!(ALLOCS.load(Ordering::Acquire),0);assert_eq!(original.live.load(Ordering::Acquire),0);let (value,callback)=envelope.0.take().unwrap();assert_eq!(value,71);callback.discard_unused();drop(result);SIZE.store(0,Ordering::Release);
    }
}
