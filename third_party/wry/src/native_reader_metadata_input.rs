//! Affine source-sealed input custody. A real registry submission and its
//! cancellation transfer, not Any/ids/amounts, authorize stopping owned decode.
use crate::native_response::{NativeOwnedResponseBody,NativeResponseError as E,NativeResponseLoan,NativeResponseOwner,NativeResponsePayer};
use crate::native_reader_test_channel_source::{ReaderTestChannelScope,NativeMetadataSourceLease};
use objc2::MainThreadMarker;
use crate::native_reader_test::ReaderTestBinding;
use crate::native_reader_test_control::PreparedControl;
use std::{alloc::Layout,cell::UnsafeCell,ffi::c_void,mem::ManuallyDrop,panic::AssertUnwindSafe,ptr::NonNull,sync::atomic::{AtomicU8,Ordering}};
const PREPARED:u8=0;const COMMITTED:u8=1;const CONSUMED:u8=2;const UNUSED:u8=3;
/// This concrete selected source compares its actual original/ordinary route
/// with its existing Channel scope and the opaque Core submission fact. These
/// methods cannot mint a payer, Job, Ready, Source qualifier or a new Task.
pub trait ReaderMetadataInputIdentity:Send+Sync+'static{
    type Accepted:Send+Sync+'static;
    fn matches_source(&self,scope:&dyn ReaderTestChannelScope)->bool;
    fn matches_accepted(&self,accepted:&Self::Accepted)->bool;
    /// Exact original closes/wakes once; actual registry still joins/reaps.
    fn cancel_unused(&self);
}
#[repr(C)]
struct Cell<C:ReaderMetadataInputIdentity>{
    state:AtomicU8,callbacks:(u32,u32,u32),identity:C,
    accepted:UnsafeCell<Option<C::Accepted>>,source:UnsafeCell<Option<NativeMetadataSourceLease>>,
}
// SAFETY: only the unique Prepared owner mutates before publication on UI.
// Committed value is affine and consumed on UI; no cloned body/pointer escapes.
unsafe impl<C:ReaderMetadataInputIdentity> Send for Cell<C>{}
unsafe impl<C:ReaderMetadataInputIdentity> Sync for Cell<C>{}
struct Owner<C:ReaderMetadataInputIdentity,L:NativeResponseLoan>{cell:Option<Box<Cell<C>>>,fee:ManuallyDrop<L>,work_fee:ManuallyDrop<L>}
impl<C:ReaderMetadataInputIdentity,L:NativeResponseLoan> NativeResponseOwner for Owner<C,L>{fn borrow_bytes(&self)->&[u8]{&[]}}
#[inline(never)]#[allow(clippy::boxed_local)]fn unbox<C:ReaderMetadataInputIdentity>(cell:Box<Cell<C>>)->Cell<C>{*cell}
impl<C:ReaderMetadataInputIdentity,L:NativeResponseLoan> Drop for Owner<C,L>{fn drop(&mut self){
    if std::thread::panicking(){self.fee.poison_original();self.work_fee.poison_original();std::mem::forget(self.cell.take());return;}
    let fee=ManuallyDrop::new(unsafe{ManuallyDrop::take(&mut self.fee)});
    let work_fee=ManuallyDrop::new(unsafe{ManuallyDrop::take(&mut self.work_fee)});
    let result=std::panic::catch_unwind(AssertUnwindSafe(||{
        if let Some(cell)=self.cell.take(){
            // Actual complete Cell Box is deallocated FIRST, then all genuine
            // token/source/original fields, finally its separate original loan.
            let Cell{state,callbacks:_,identity,accepted,source}=unbox(cell);
            let source=source.into_inner();let accepted=accepted.into_inner();
            if !matches!(state.load(Ordering::Acquire),CONSUMED|UNUSED){
                if let Some(source)=&source{let _=source.refuse_before_ack();}
                identity.cancel_unused();
            }
            drop(accepted);drop(source);drop(identity);
        }
    }));
    if let Err(panic)=result{fee.poison_original();work_fee.poison_original();std::panic::resume_unwind(panic);}
    drop(ManuallyDrop::into_inner(fee));drop(ManuallyDrop::into_inner(work_fee));
}}
struct Work<C:ReaderMetadataInputIdentity,L:NativeResponseLoan>{owner:Option<Owner<C,L>>,body:Option<NativeOwnedResponseBody>,pointer:Option<NonNull<Cell<C>>>,error:Option<PreparedControl>,identity:Option<C>,returned:Option<PreparedMetadataInput<C>>}
impl<C:ReaderMetadataInputIdentity,L:NativeResponseLoan> Drop for Work<C,L>{fn drop(&mut self){
    if std::thread::panicking(){std::mem::forget(self.owner.take());std::mem::forget(self.body.take());std::mem::forget(self.error.take());}
    else{drop(self.owner.take());drop(self.error.take());drop(self.body.take());}
}}
struct WorkFee<L:NativeResponseLoan>(Option<ManuallyDrop<L>>);
impl<L:NativeResponseLoan> Drop for WorkFee<L>{fn drop(&mut self){if let Some(loan)=self.0.take(){if std::thread::panicking(){loan.poison_original();}else{drop(ManuallyDrop::into_inner(loan));}}}}
/// Only actual prepared source owns this generic typed constructor. No Clone,
/// raw owner, payer-from-original or generic owned message is exposed.
pub struct PreparedMetadataInput<C:ReaderMetadataInputIdentity>{body:Option<NativeOwnedResponseBody>,cell:NonNull<Cell<C>>,error:Option<PreparedControl>,handoff:Option<ReaderMetadataInputHandoff>,recipient:Option<ReaderTestBinding>}
/// Opaque actual fixed constructor requests. Data only; no account or grant.
pub struct MetadataInputMinimumRecipe{requests:[(Layout,usize);14]}
impl MetadataInputMinimumRecipe{pub fn requests(&self)->[(Layout,usize);14]{self.requests}}
impl<C:ReaderMetadataInputIdentity> PreparedMetadataInput<C>{
    pub fn minimum_recipe<P:NativeResponsePayer>()->Result<MetadataInputMinimumRecipe,E>{
        let [arc,body]=NativeOwnedResponseBody::construction_layouts::<Owner<C,P::Loan>,P>()?;
        let error=PreparedControl::parent_preparation_requests::<P>()?;
        let mut requests=[(Layout::new::<Work<C,P::Loan>>(),0);14];
        requests[1]=(Layout::new::<Cell<C>>(),0);requests[2]=(arc,0);requests[3]=(body,0);
        requests[4..].copy_from_slice(&error);Ok(MetadataInputMinimumRecipe{requests})
    }
    /// # Safety
    /// Exact selected caller has genuine early Task finance and independently
    /// prepays its identity temporary before construction; callbacks come from
    /// that same borrowed key/origin/Window-ACL checked input. ALL fourteen
    /// source minimum_recipe requests MUST be affinely reserved before Task
    /// issuance and consumed in exact order by P; their first four admissions
    /// are invariant/infallible, independent of later close. A mismatched source
    /// artifact is an internal invariant failure, never a user quota refusal.
    /// This alone cannot
    /// produce a handoff: actual source binding + opaque Core fact are required.
    pub unsafe fn prepare<P:NativeResponsePayer>(callbacks:(u32,u32,u32),identity:C,payer:P)->Result<Self,(E,NativeOwnedResponseBody)>{
        let mut work_fee=WorkFee(Some(ManuallyDrop::new(payer.reserve(Layout::new::<Work<C,P::Loan>>(),0).expect("selected exact input Work was reserved before Task issuance"))));
        #[cfg(feature="native-reader-test-oracle")]
        work_fee.0.as_ref().expect("paid input control span").observe_constructor(crate::native_response::NativeConstructorObservation::NonHeapSpan{layout:Layout::new::<Work<C,P::Loan>>()});
        let mut work=Work{owner:None,body:None,pointer:None,error:None,identity:Some(identity),returned:None};
        let cell_fee=payer.reserve(Layout::new::<Cell<C>>(),0).expect("selected exact input Cell was reserved before Task issuance");
        #[cfg(feature="native-reader-test-oracle")]
        cell_fee.observe_constructor(crate::native_response::NativeConstructorObservation::Begin{layout:Layout::new::<Cell<C>>()});
        let cell=Box::new(Cell{state:AtomicU8::new(PREPARED),callbacks,identity:work.identity.take().expect("one paid input identity"),accepted:UnsafeCell::new(None),source:UnsafeCell::new(None)});
        #[cfg(feature="native-reader-test-oracle")]
        cell_fee.observe_constructor(crate::native_response::NativeConstructorObservation::Bind{pointer:std::ptr::from_ref(&*cell) as usize,layout:Layout::new::<Cell<C>>()});
        let pointer=NonNull::from(&*cell);
        work.pointer=Some(pointer);work.owner=Some(Owner{cell:Some(cell),fee:ManuallyDrop::new(cell_fee),work_fee:work_fee.0.take().expect("same original input control span")});
        work.body=Some(NativeOwnedResponseBody::new(work.owner.take().expect("one actual receipt owner"),payer).unwrap_or_else(|_|panic!("selected exact input Arc/Body recipe drifted after pre-Task reservation")));
        work.error=match PreparedControl::new_reply(callbacks.1,callbacks.2,work.body.as_ref().expect("actual original-paid input body")){
            Ok(error)=>Some(error),Err(error)=>return Err((error,work.body.take().expect("actual original-paid input body"))),
        };
        if let Err(error)=work.body.as_mut().expect("actual original-paid input body").seal_future_admission(){return Err((error,work.body.take().expect("actual original-paid input body")));}
        work.returned=Some(Self{body:work.body.take(),cell:work.pointer.take().expect("actual initialized receipt Cell"),error:work.error.take(),handoff:None,recipient:None});
        let result=work.returned.take().expect("one actual returned receipt");drop(work);drop(work_fee);Ok(result)
    }
    fn actual(&self)->&Cell<C>{unsafe{self.cell.as_ref()}}
    pub(crate) fn bind_source(&mut self,source:NativeMetadataSourceLease)->Result<(),E>{
        if MainThreadMarker::new().is_none(){return Err(E::Closed);}
        let cell=self.actual();
        if cell.state.load(Ordering::Acquire)!=PREPARED || source.callbacks()!=Some(cell.callbacks) || !source.binding_live() || !cell.identity.matches_source(source.scope()) {return Err(E::Invariant);}
        let place=unsafe{&mut *cell.source.get()};if place.is_some(){return Err(E::Closed);}*place=Some(source);Ok(())
    }
    /// Moves the exact private Core fact into the ALREADY PAID actual Cell.
    /// A foreign/duplicate token leaves custody in the caller Option untouched.
    pub fn commit(&mut self,accepted:&mut Option<C::Accepted>)->Result<ReaderMetadataInputHandoff,E>{
        if MainThreadMarker::new().is_none(){return Err(E::Closed);}
        let cell=self.actual();let source=unsafe{(&*cell.source.get()).as_ref()}.ok_or(E::Closed)?;
        if self.body.is_none() || cell.state.load(Ordering::Acquire)!=PREPARED || source.callbacks()!=Some(cell.callbacks)
            || !cell.identity.matches_source(source.scope()) || !accepted.as_ref().is_some_and(|accepted|cell.identity.matches_accepted(accepted)) {return Err(E::Invariant);}
        if !source.binding_live(){
            cell.state.store(UNUSED,Ordering::Release);let _=source.refuse_before_ack();cell.identity.cancel_unused();
        }else{
            unsafe{*cell.accepted.get()=accepted.take();}cell.state.store(COMMITTED,Ordering::Release);
        }
        drop(self.error.take());
        {self.handoff=Some(ReaderMetadataInputHandoff{body:self.body.take(),pointer:self.cell.cast(),consume:consume::<C>});self.handoff.take().ok_or(E::Invariant)}
    }
    /// Actual known no-ACK refusal, using only its SAME bound prepaid Promise.
    /// A Source that already submitted a Job cannot enter this branch.
    pub fn refuse_before_submit(&mut self)->Result<ReaderMetadataInputHandoff,E>{
        if MainThreadMarker::new().is_none(){return Err(E::Closed);}
        let cell=self.actual();let source=unsafe{(&*cell.source.get()).as_ref()}.ok_or(E::Closed)?;
        if self.body.is_none() || cell.state.load(Ordering::Acquire)!=PREPARED || source.callbacks()!=Some(cell.callbacks) || !cell.identity.matches_source(source.scope()){return Err(E::Invariant);}
        source.refuse_before_ack()?;cell.state.store(UNUSED,Ordering::Release);cell.identity.cancel_unused();
        drop(self.error.take());
        {self.handoff=Some(ReaderMetadataInputHandoff{body:self.body.take(),pointer:self.cell.cast(),consume:consume::<C>});self.handoff.take().ok_or(E::Invariant)}
    }
    /// Before a Channel source exists, the same authorized UI stack can emit
    /// its already-paid static error through this independent actual CF body.
    /// All controlled backing existed before the Task was issued/constructor.
    pub fn refusal_binding_slot(&mut self)->&mut Option<ReaderTestBinding>{&mut self.recipient}
    pub fn refuse_on_ui(&mut self)->Result<ReaderMetadataInputHandoff,E>{
        if MainThreadMarker::new().is_none(){return Err(E::Closed);}
        let mut binding=self.recipient.take().ok_or(E::Closed)?;
        let cell=self.actual();
        if self.body.is_none() || cell.state.load(Ordering::Acquire)!=PREPARED || binding.channel_callback_id()!=cell.callbacks.0 || unsafe{(&*cell.source.get()).is_some()}{return Err(E::Invariant);}
        cell.state.store(UNUSED,Ordering::Release);cell.identity.cancel_unused();
        if binding.live(){
            let text=self.error.as_mut().ok_or(E::Invariant)?.create_reply_on_ui(None)?;
            binding.evaluate_control(&text)?;drop(text);
        }
        binding.release_on_ui()?;drop(binding);drop(self.error.take());
        {self.handoff=Some(ReaderMetadataInputHandoff{body:self.body.take(),pointer:self.cell.cast(),consume:consume::<C>});self.handoff.take().ok_or(E::Invariant)}
    }

    /// Known late recipient loss. This creates no reply/Job/End and closes the
    /// actual original, while its real registry still owns join/reap debt.
    pub fn cancel_without_recipient(&mut self)->Result<ReaderMetadataInputHandoff,E>{
        if MainThreadMarker::new().is_none(){return Err(E::Closed);}
        let cell=self.actual();if self.body.is_none()||cell.state.load(Ordering::Acquire)!=PREPARED{return Err(E::Closed);}
        cell.state.store(UNUSED,Ordering::Release);if let Some(source)=unsafe{(&*cell.source.get()).as_ref()}{let _=source.refuse_before_ack();}cell.identity.cancel_unused();
        drop(self.error.take());{self.handoff=Some(ReaderMetadataInputHandoff{body:self.body.take(),pointer:self.cell.cast(),consume:consume::<C>});self.handoff.take().ok_or(E::Invariant)}
    }
    pub fn has_bound_source(&self)->bool{unsafe{(&*self.actual().source.get()).is_some()}}

    /// Unknown ownership/foreign bridge is not ordinary decode or known End.
    pub fn retain_unknown(mut self)->ReaderMetadataInputOutcome{
        self.body.as_ref().expect("unique paid input body").poison_original();
        ReaderMetadataInputOutcome::RetainUnknown(self.body.take().expect("unique paid input body"))
    }
}
unsafe fn consume<C:ReaderMetadataInputIdentity>(pointer:NonNull<c_void>)->Result<(),E>{
    if MainThreadMarker::new().is_none(){return Err(E::Closed);}
    let cell=unsafe{pointer.cast::<Cell<C>>().as_ref()};
    let state=cell.state.load(Ordering::Acquire);if state==UNUSED{return Ok(());}
    let source=unsafe{(&*cell.source.get()).as_ref()}.ok_or(E::Invariant)?;
    if state!=COMMITTED || source.callbacks()!=Some(cell.callbacks) || !cell.identity.matches_source(source.scope())
        || !unsafe{(&*cell.accepted.get()).as_ref()}.is_some_and(|accepted|cell.identity.matches_accepted(accepted)){return Err(E::Invariant);}
    if !source.binding_live(){cell.state.store(UNUSED,Ordering::Release);let _=source.refuse_before_ack();cell.identity.cancel_unused();return Ok(());}
    cell.state.compare_exchange(COMMITTED,CONSUMED,Ordering::AcqRel,Ordering::Acquire).map_err(|_|E::Invariant)?;Ok(())
}
/// Unique actual native input receipt. Its raw typed cursor is private and
/// tied to this sole original-paid body; neither raw ownership nor a clone is
/// exported. Only consuming this real receipt may stop the ordinary decoder.
pub struct ReaderMetadataInputHandoff{body:Option<NativeOwnedResponseBody>,pointer:NonNull<c_void>,consume:unsafe fn(NonNull<c_void>)->Result<(),E>}
// SAFETY: final consumption happens on UI; an unconsumed non-UI Drop owns only
// thread-safe cancellation/reference release, and no WK operation is performed.
unsafe impl Send for ReaderMetadataInputHandoff{}
impl ReaderMetadataInputHandoff{
    pub(crate) fn consume_on_ui(mut self){
        let result=std::panic::catch_unwind(AssertUnwindSafe(||unsafe{(self.consume)(self.pointer)}));
        match result{Ok(Ok(()))=>drop(self.body.take()),_=>{if let Some(body)=self.body.take(){body.poison_original();body.retain_unqualified();}}}
    }
}
/// Type erasure transport only. Accepted variant requires an actual sealed
/// affine receipt; an arbitrary Any/quantity/echo cannot construct one.
/// Source-sealed affine before-owned release receipt. It retains ONLY the
/// existing paid source lease; no new body, callback, Task or account is made.
/// First exact Release has completed its actual one-shot reply attempt. Closed,
/// duplicate or foreign echo is a finite no-eval refusal, never a success/End.
pub struct ReaderReleaseInputHandoff{source:Option<NativeMetadataSourceLease>}
impl ReaderReleaseInputHandoff{
    pub(crate) fn from_source(source:NativeMetadataSourceLease)->Self{Self{source:Some(source)}}
    fn consume(mut self){drop(self.source.take());}
    fn retain_unknown(mut self){if let Some(source)=self.source.take(){source.poison_original();std::mem::forget(source);}}
}
pub enum ReaderMetadataInputOutcome{Committed(ReaderMetadataInputHandoff),Release(ReaderReleaseInputHandoff),RetainUnknown(NativeOwnedResponseBody)}
impl ReaderMetadataInputOutcome{
    pub fn retain_unknown(self){match self{Self::Committed(mut receipt)=>{if let Some(body)=receipt.body.take(){body.poison_original();body.retain_unqualified();}},Self::Release(receipt)=>receipt.retain_unknown(),Self::RetainUnknown(body)=>{body.poison_original();body.retain_unqualified();}}}
    pub(crate) fn consume(self){match self{Self::Committed(receipt)=>receipt.consume_on_ui(),Self::Release(receipt)=>receipt.consume(),Self::RetainUnknown(body)=>{body.poison_original();body.retain_unqualified();}}}}
