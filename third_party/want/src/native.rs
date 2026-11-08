//! Source-owned cold adoption of the existing `want::Inner` Arc. This module
//! creates no account, credit, Source, connection or reader qualification.
use super::{Inner,SharedGiver};
use std::{alloc::Layout,any::Any,fmt,mem::ManuallyDrop,ptr::NonNull,sync::Arc};

/// Closed source-adoption errors; none owns an allocated message or cause.
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Error{
    /// Existing source task lock is in use; no ordinary fallback is allowed.
    Busy,
    /// The actual retained `want` object or original sponsor differs.
    Foreign,
    /// This source already has an outside physical keeper.
    Installed,
    /// Requested source layout arithmetic is not representable.
    Layout,
}
impl fmt::Display for Error{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{f.write_str("want source adoption refused")}}
impl std::error::Error for Error{}

/// Actual independently prepaid owner, including its own concrete Box. A
/// generic want object, `Any`, source label or requested Layout is never money.
///
/// # Safety
/// The named actual Hyper/Host caller proved same inherited IO/source/epoch and
/// committed the real SAME original loan for the complete Arc allocation and
/// owner Box BEFORE installing native use. `same_original` only compares that
/// retained real original; it may not mint credit or trust a peer amount. It is
/// called under the original source TryLock, serialized with every other native
/// source identity access. `destroy` physically consumes its real Box before
/// returning its real original loan, after the actual entire Want Arc is gone.
/// Panic/unknown custody must preserve the complete original owner/debt.
pub unsafe trait Owner:Send+'static{
    /// Compare only the actual retained original supplied by the named caller.
    fn same_original(&self,original:&dyn Any)->bool;
    /// Consume the actual Box after complete source physical destruction.
    fn destroy(self:Box<Self>);
    /// Consume a returned NEVER-installed Owner Box. The cold-adoption API's
    /// Err guarantees this owner was never published; only its prospective
    /// unused claims may retire after its actual Box is physically freed.
    /// This is NOT permitted after successful native adoption/publication.
    fn discard_uninstalled(self:Box<Self>);
}
/// Non-owning source marker to the outside keeper's actual stable Owner Box.
/// The existing TryLock serializes every read/install; no new lock is created.
pub(crate) struct Marker(NonNull<dyn Owner>);
// SAFETY: private installation requires a Send Owner. All dereferences occur
// under the SAME existing TryLock; retirement has exclusive final Arc custody.
unsafe impl Send for Marker{}
// SAFETY: access is serialized as above, not arbitrary shared Owner access.
unsafe impl Sync for Marker{}
impl Marker{
    fn matches(&self,original:&dyn Any)->bool{
        // SAFETY: outside keeper retains the complete stable Box until actual
        // Arc free. Unknown keeper Drop leaks both Arc and owner, preserving it.
        unsafe{self.0.as_ref()}.same_original(original)
    }
}
/// Source-independent quantity of the exact complete private Arc request.
/// This assumes the pinned selected std Arc header (two atomic usize fields)
/// just like the named application Arc helpers; selection/backend provenance
/// must be separately verified. There is no OS mutex or guessed 71-byte cost.
pub fn requested_arc_layout()->Result<Layout,Error>{
    Layout::new::<[usize;2]>().extend(Layout::new::<Inner>()).map(|(layout,_)|layout.pad_to_align()).map_err(|_|Error::Layout)
}
/// Exact inline outside-keeper representation. Its containing actual Host
/// Registry allocation has a separate whole-owner invoice and physical fence.
pub fn requested_keeper_layout()->Layout{Layout::new::<Retirement>()}

/// Outside keeper of the SAME actual existing Arc and prepaid Owner Box. It
/// exports no Arc/Weak/raw pointer and holds no payload, account or new queue.
/// Its consuming path proves actual Arc allocation free before original credit.
pub struct Retirement{
    inner:Option<Arc<Inner>>,
    owner:ManuallyDrop<Option<Box<dyn Owner>>>,
}
impl Retirement{
    /// Consume only after every real Giver/SharedGiver/Taker/borrowed Want is
    /// gone. A surviving source alias returns this SAME keeper/whole loan.
    /// Taker's original close/wake runs on its own Drop before this final fence.
    pub fn try_retire(mut self)->Result<(),Self>{
        let inner=match self.inner.take(){Some(inner)=>inner,None=>return Err(self)};
        let inner=match Arc::try_unwrap(inner){Ok(inner)=>inner,Err(inner)=>{self.inner=Some(inner);return Err(self);}};
        // Arc::try_unwrap physically frees its complete Arc request before
        // returning Inner. No Weak handle exists anywhere in this source API.
        // Waker/TryLock state then dies before the actual owner Box/loan.
        drop(inner);
        // SAFETY: unique consuming path after actual complete Arc and fields.
        if let Some(owner)=std::mem::replace(&mut *self.owner,None){owner.destroy();}
        Ok(())
    }
}
impl Drop for Retirement{
    fn drop(&mut self){
        // Unknown Drop cannot credit live source storage or leave its raw
        // marker dangling. Retain BOTH complete outside owner and actual Arc.
        if let Some(inner)=self.inner.take(){std::mem::forget(inner);}
        // SAFETY: owning field taken once; retaining it performs no callbacks.
        if let Some(owner)=unsafe{ManuallyDrop::take(&mut self.owner)}{std::mem::forget(owner);}
    }
}
impl fmt::Debug for Retirement{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{f.debug_struct("WantRetirement").finish_non_exhaustive()}}
impl SharedGiver{
    /// Check only this SAME actual retained source object and its previously
    /// installed original. This pure observation grants no loan or admission.
    pub fn native_is_original(&self,expected:&Self,original:&dyn Any)->Result<bool,Error>{
        if !Arc::ptr_eq(&self.inner,&expected.inner){return Err(Error::Foreign);}
        let state=self.inner.task.try_lock_explicit(std::sync::atomic::Ordering::SeqCst,std::sync::atomic::Ordering::SeqCst).ok_or(Error::Busy)?;
        match &state.native{Some(marker) if marker.matches(original)=>Ok(true),Some(_)=>Err(Error::Foreign),None=>Ok(false)}
    }
    /// Adopt this actual ordinary-born source only once, retaining its real
    /// complete prepaid Owner OUTSIDE the Arc. No new allocation is performed.
    ///
    /// # Safety
    /// The actual named caller proved ordinary birth/before first native use,
    /// source/inherited-IO identity and same original payment independently.
    /// The supplied concrete Owner Box and complete requested Arc layout were
    /// genuinely prepaid before construction/native adoption. `expected` is a
    /// separately captured alias of THIS exact actual source, not a fabricated
    /// label. The caller retains the returned whole keeper outside all source
    /// owning Roots until its consuming physical path succeeds. No generic
    /// want object, `Any`, amount, numeric epoch or layout supplies a payer.
    pub unsafe fn try_adopt_prepaid_owner(&self,expected:&Self,original:&dyn Any,mut owner:Box<dyn Owner>)->Result<Retirement,(Error,Box<dyn Owner>)>{
        if !Arc::ptr_eq(&self.inner,&expected.inner)||!owner.same_original(original){return Err((Error::Foreign,owner));}
        let mut state=match self.inner.task.try_lock_explicit(std::sync::atomic::Ordering::SeqCst,std::sync::atomic::Ordering::SeqCst){Some(state)=>state,None=>return Err((Error::Busy,owner))};
        if state.native.is_some(){return Err((Error::Installed,owner));}
        let marker=Marker(NonNull::from(owner.as_mut()));
        let retirement=Retirement{inner:Some(self.inner.clone()),owner:ManuallyDrop::new(Some(owner))};
        state.native=Some(marker);Ok(retirement)
    }
}

#[cfg(test)]
mod source_busy_tests{
    use super::*;
    use std::sync::atomic::{AtomicBool,Ordering};
    struct Original;
    struct Uninstalled(Arc<AtomicBool>);
    unsafe impl Owner for Uninstalled{
        fn same_original(&self,original:&dyn Any)->bool{original.is::<Original>()}
        fn destroy(self:Box<Self>){panic!("unpublished source owner cannot use published destroy")}
        fn discard_uninstalled(self:Box<Self>){
            #[inline(never)]#[allow(clippy::boxed_local)]fn unbox(value:Box<Uninstalled>)->Uninstalled{*value}
            unbox(self).0.store(true,Ordering::SeqCst);
        }
    }
    #[test]
    fn actual_same_existing_trylock_busy_returns_same_unpublished_owner_no_ordinary_fallback(){
        let(giver,taker)=crate::new();let shared=giver.shared();let discarded=Arc::new(AtomicBool::new(false));
        let owner:Box<dyn Owner>=Box::new(Uninstalled(discarded.clone()));let pointer=&*owner as *const dyn Owner as *const () as usize;
        let lock=shared.inner.task.try_lock_explicit(Ordering::SeqCst,Ordering::SeqCst).unwrap();
        assert_eq!(shared.native_is_original(&shared,&Original),Err(Error::Busy));
        let(error,owner)=unsafe{shared.try_adopt_prepaid_owner(&shared,&Original,owner)}.unwrap_err();
        assert_eq!(error,Error::Busy);assert_eq!(&*owner as *const dyn Owner as *const () as usize,pointer);assert!(!discarded.load(Ordering::SeqCst));drop(lock);
        assert!(!shared.native_is_original(&shared,&Original).unwrap());owner.discard_uninstalled();assert!(discarded.load(Ordering::SeqCst));drop(shared);drop(taker);
    }
}

#[cfg(test)]
mod lifecycle_system_tests;
