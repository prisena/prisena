//! Actual current-owned encoder storage. Ordinary frames stay inline; the
//! named native path pays its exact Cell BEFORE every constructor. No base,
//! layout/type/amount or generic frame by itself proves an original account.
use bytes::native_funding::{AllocationRequest,Charge,Error,IpcCharge,RequestedLayout,Role,ScopeRef};
use std::{alloc::Layout,fmt,marker::PhantomData,mem::ManuallyDrop,ops::{Deref,DerefMut},ptr::NonNull};
struct Cell<T>{value:ManuallyDrop<T>,fee:ManuallyDrop<Charge>,scope:ManuallyDrop<ScopeRef>}
pub(super) fn requested<T>()->RequestedLayout{RequestedLayout{role:Role::Backing,layout:Layout::new::<Cell<T>>()}}
pub(super) struct Prepared<T>{fee:Option<Charge>,scope:Option<ScopeRef>,marker:PhantomData<T>}
impl<T> Prepared<T>{
    pub(super) fn new(scope:Option<&ScopeRef>,operation:bytes::native_funding::SourceOperation)->Result<Self,Error>{
        // SAFETY: the private actual Encoder DATA/CONT callsites pass their
        // explicit constant. T determines exact storage only, never source
        // eligibility or currency; the real original independently validates.
        let fee=scope.map(|scope|scope.reserve_source_request(unsafe{bytes::native_funding::SourceAllocationRequest::from_source(operation,AllocationRequest{actual:&[requested::<T>()],ipc:IpcCharge::Control})})).transpose()?;
        Ok(Self{fee,scope:scope.cloned(),marker:PhantomData})
    }
    pub(super) fn construct(self,value:T)->Current<T>{
        match(self.fee,self.scope){
            (Some(fee),Some(scope))=>{let owner=Box::new(Cell{value:ManuallyDrop::new(value),fee:ManuallyDrop::new(fee),scope:ManuallyDrop::new(scope)});{
                #[cfg(test)] crate::proto::current_cell_probe::bind((&*owner as *const Cell<T>).cast(),Layout::new::<Cell<T>>());
                Current::Paid(Paid{pointer:NonNull::from(Box::leak(owner))})}},
            (None,None)=>Current::Ordinary(value),_=>unreachable!("source-private prepared payment pair"),
        }
    }
}
pub(super) enum Current<T>{Ordinary(T),Paid(Paid<T>)}
pub(super) struct Paid<T>{pointer:NonNull<Cell<T>>}
// SAFETY: Paid uniquely owns the Box and exposes T only by its own borrow; moving it requires T: Send. Charge and ScopeRef retain their thread-safe original owners.
unsafe impl<T:Send> Send for Paid<T>{}
// SAFETY: Shared Paid access yields only shared T references, so T: Sync suffices; the owned pointer is stable and destruction requires unique ownership.
unsafe impl<T:Sync> Sync for Paid<T>{}
#[inline(never)]#[allow(clippy::boxed_local)]fn unbox<T>(owner:Box<Cell<T>>)->Cell<T>{*owner}
impl<T> Paid<T>{fn take(self)->Cell<T>{let this=ManuallyDrop::new(self);
    // SAFETY: construct leaked this exact Cell Box once. Consuming Paid suppresses its Drop, so this is the only reconstruction of that live allocation.
    unsafe{unbox(Box::from_raw(this.pointer.as_ptr()))}}}
impl<T> Drop for Paid<T>{fn drop(&mut self){
    let mut owner=
        // SAFETY: This sole Paid owner was created from its exact leaked Cell Box; no raw pointer or second owning wrapper escapes.
        unsafe{unbox(Box::from_raw(self.pointer.as_ptr()))};
    // Actual outer Box was freed by consuming unbox before child destructors,
    // then fee and Scope. A child panic retains both original obligations.
    drop(
        // SAFETY: The unique Cell was moved out and its outer Box freed. Each initialized ManuallyDrop field is taken once, in value, fee, scope order; unwinding retains later obligations.
        unsafe{ManuallyDrop::take(&mut owner.value)});drop(
        // SAFETY: The unique Cell was moved out and its outer Box freed. Each initialized ManuallyDrop field is taken once, in value, fee, scope order; unwinding retains later obligations.
        unsafe{ManuallyDrop::take(&mut owner.fee)});drop(
        // SAFETY: The unique Cell was moved out and its outer Box freed. Each initialized ManuallyDrop field is taken once, in value, fee, scope order; unwinding retains later obligations.
        unsafe{ManuallyDrop::take(&mut owner.scope)});
}}
impl<T> Current<T>{
    #[cfg(test)]pub(super) fn allocation_pointer(&self)->Option<usize>{match self{Self::Ordinary(_)=>None,Self::Paid(owner)=>Some(owner.pointer.as_ptr()as usize)}}
    pub(super) fn into_inner(self)->T{match self{Self::Ordinary(value)=>value,Self::Paid(owner)=>{let mut owner=owner.take();let value=
        // SAFETY: The consumed Paid yielded this unique initialized Cell after freeing its Box. Each ManuallyDrop field is taken once, preserving independent value and fee lifetimes.
        unsafe{ManuallyDrop::take(&mut owner.value)};drop(
        // SAFETY: The consumed Paid yielded this unique initialized Cell after freeing its Box. Each ManuallyDrop field is taken once, preserving independent value and fee lifetimes.
        unsafe{ManuallyDrop::take(&mut owner.fee)});drop(
        // SAFETY: The consumed Paid yielded this unique initialized Cell after freeing its Box. Each ManuallyDrop field is taken once, preserving independent value and fee lifetimes.
        unsafe{ManuallyDrop::take(&mut owner.scope)});value}}}}
impl<T> Deref for Current<T>{type Target=T;fn deref(&self)->&T{match self{Self::Ordinary(value)=>value,Self::Paid(owner)=>
    // SAFETY: The shared borrow keeps the sole Paid owner and its initialized Cell alive for the returned T reference; no mutation occurs here.
    unsafe{&owner.pointer.as_ref().value}}}}
impl<T> DerefMut for Current<T>{fn deref_mut(&mut self)->&mut T{match self{Self::Ordinary(value)=>value,Self::Paid(owner)=>
    // SAFETY: The unique mutable borrow excludes every other Cell/T access, and the sole Paid owner retains its initialized allocation.
    unsafe{&mut owner.pointer.as_mut().value}}}}
impl<T:fmt::Debug> fmt::Debug for Current<T>{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{self.deref().fmt(f)}}
