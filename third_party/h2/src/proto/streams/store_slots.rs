//! Source-owned structural pointer store. Stream state/IDs/payload stay in the
//! separately original-current Cell; these slots hold only affine links and
//! source free/order indices. Ordinary/native share this SAME store/backing.
use super::{store::StreamOwner, StreamId};
use bytes::native_funding::{AllocationRequest, Charge, ConnectionControlScopeRef, Error, IpcCharge, RequestedLayout, Role};
use std::{alloc::{self, Layout}, fmt, mem::ManuallyDrop, ptr::NonNull};
const NONE: usize = usize::MAX;
struct Slot { owner: Option<StreamOwner>, free: usize, position: usize, ordered: usize }
impl Slot { fn empty() -> Self { Self { owner: None, free: NONE, position: NONE, ordered: NONE } } }
struct Invoice { scope: ManuallyDrop<ConnectionControlScopeRef>, fee: ManuallyDrop<Charge> }
impl Invoice {
    fn new(capacity: usize, base: &ConnectionControlScopeRef) -> Result<Box<Self>, Error> {
        let actual = requested(capacity)?;
        // SAFETY: exact source-private Slot contains only affine pointers and
        // structural free/order indices, never IDs or inline Stream/payload.
        let source = unsafe { base.as_source_scope() };
        let fee = source.reserve_request(AllocationRequest { actual: &actual, ipc: IpcCharge::Control })?;
        Ok(Box::new(Self { scope: ManuallyDrop::new(base.clone()), fee: ManuallyDrop::new(fee) }))
    }
    #[allow(clippy::boxed_local)]
    #[inline(never)]
    fn unbox(owner: Box<Self>) -> Self { *owner }
    fn after_actual_free(owner: Box<Self>) {
        let owner = Self::unbox(owner);
        drop(ManuallyDrop::into_inner(owner.fee));
        drop(ManuallyDrop::into_inner(owner.scope));
    }
}
pub(crate) fn requested(capacity: usize) -> Result<[RequestedLayout; 2], Error> {
    if capacity < 4 || !capacity.is_power_of_two() || capacity > u32::MAX as usize { return Err(Error::Capacity); }
    Ok([RequestedLayout { role: Role::Shared, layout: Layout::array::<Slot>(capacity).map_err(|_| Error::Capacity)? },
        RequestedLayout { role: Role::Invoice, layout: Layout::new::<Invoice>() }])
}
pub(crate) fn matches(actual: &[RequestedLayout]) -> bool {
    if actual.len() != 2 || actual[0].layout.size() == 0 || actual[0].layout.size() % std::mem::size_of::<Slot>() != 0 { return false; }
    let capacity = actual[0].layout.size() / std::mem::size_of::<Slot>();
    requested(capacity).map_or(false, |expected| actual.iter().zip(expected).all(|(a,b)| a.role == b.role && a.layout == b.layout))
}
pub(super) struct StreamSlots {
    pointer: NonNull<Slot>, capacity: usize, used: usize, free: usize, len: usize, active: usize,
    base: Option<ConnectionControlScopeRef>, invoice: Option<ManuallyDrop<Box<Invoice>>>,
}
// SAFETY: unique backing is accessed only through source Inner's Mutex. Every
// owned Stream Cell is Send; raw pointer/custody never escapes this store.
unsafe impl Send for StreamSlots {}
impl fmt::Debug for StreamSlots {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.debug_struct("StreamSlots").field("capacity", &self.capacity).field("len", &self.len).field("active", &self.active).finish() }
}
impl StreamSlots {
    pub(super) fn source_fee_owner_4_8(&self)->Result<usize,Error>{
        self.source_allocations_4_8()?;
        let invoice=self.invoice.as_ref().ok_or(Error::UnknownOwnership)?;
        invoice.fee.allocation_observation().map(|part|part.0).ok_or(Error::UnknownOwnership)
    }

    pub(super) fn source_allocations_4_8(&self)->Result<[(usize,Layout);2],Error>{
        if self.capacity!=4&&self.capacity!=8{return Err(Error::ScopeMismatch);}
        if self.base.is_none(){return Err(Error::UnknownOwnership);}
        let invoice=self.invoice.as_ref().ok_or(Error::UnknownOwnership)?;
        let actual=requested(self.capacity)?;
        Ok([(self.pointer.as_ptr() as usize,actual[0].layout),((&***invoice as *const Invoice) as usize,actual[1].layout)])
    }

    pub(super) fn new() -> Self { Self { pointer: NonNull::dangling(), capacity: 0, used: 0, free: NONE, len: 0, active: 0, base: None, invoice: None } }
    pub(super) fn adopt(&mut self, base: &ConnectionControlScopeRef) -> Result<(), Error> {
        if let Some(old) = self.base.as_ref() { return if old.is_same_scope(base) { Ok(()) } else { Err(Error::ScopeMismatch) }; }
        // Original ordinary pointer backing is adopted before first native use.
        // Existing current/foreign invoices cannot be refinanced into base.
        if self.invoice.is_some() { return Err(Error::ScopeMismatch); }
        let invoice = if self.capacity == 0 { None } else { Some(ManuallyDrop::new(Invoice::new(self.capacity, base)?)) };
        self.invoice = invoice; self.base = Some(base.clone()); Ok(())
    }
    fn slot(&self, index: usize) -> &Slot {
        assert!(index < self.capacity);
        // SAFETY: every capacity slot is initialized; &self retains backing.
        unsafe { &*self.pointer.as_ptr().add(index) }
    }
    fn slot_mut(&mut self, index: usize) -> &mut Slot {
        assert!(index < self.capacity);
        // SAFETY: unique source mutable borrow retains actual initialized slot.
        unsafe { &mut *self.pointer.as_ptr().add(index) }
    }
    fn grow(&mut self) -> Result<(), Error> {
        let capacity = self.capacity.saturating_mul(2).max(4);
        let actual = requested(capacity)?;
        let layout = actual[0].layout;
        // Keep old backing + its original invoice live throughout new reserve,
        // allocation and moves. BOTH full capacities overlap and are charged.
        let invoice = self.base.as_ref().map(|base| Invoice::new(capacity, base)).transpose()?;
        // SAFETY: exact nonzero source-owned Slot array Layout above.
        let pointer = NonNull::new(unsafe { alloc::alloc(layout) }.cast::<Slot>());
        let pointer = match pointer {
            Some(pointer) => pointer,
            None => { if let Some(invoice) = invoice { Invoice::after_actual_free(invoice); } return Err(Error::Allocation); }
        };
        for index in 0..capacity {
            // SAFETY: unique fresh array has exactly capacity Slot positions.
            unsafe { pointer.as_ptr().add(index).write(Slot::empty()); }
        }
        for index in 0..self.used {
            // SAFETY: unique source arrays; move each actual owner ONCE. Fresh
            // destination was empty and owns nothing; old slot becomes uninit.
            unsafe { pointer.as_ptr().add(index).write(self.pointer.as_ptr().add(index).read()); }
        }
        let old_pointer = self.pointer; let old_capacity = self.capacity; let old_invoice = self.invoice.take();
        self.pointer = pointer; self.capacity = capacity;
        self.invoice = invoice.map(ManuallyDrop::new);
        if old_capacity != 0 {
            // SAFETY: all initialized old values were moved; no owner/alias or
            // access remains, and this is its original actual allocation Layout.
            unsafe { alloc::dealloc(old_pointer.as_ptr().cast(), requested(old_capacity)?[0].layout); }
            if let Some(invoice) = old_invoice { Invoice::after_actual_free(ManuallyDrop::into_inner(invoice)); }
        }
        Ok(())
    }
    pub(super) fn insert(&mut self, owner: StreamOwner) -> Result<usize, Error> {
        if self.free == NONE && self.used == self.capacity { self.grow()?; }
        let index = if self.free == NONE { let index = self.used; self.used += 1; index }
            else { let index = self.free; self.free = self.slot(index).free; index };
        let order = self.active;
        { let slot = self.slot_mut(index); slot.owner = Some(owner); slot.position = order; slot.free = NONE; }
        self.slot_mut(order).ordered = index; self.active += 1; self.len += 1; Ok(index)
    }
    pub(super) fn get(&self, index: usize) -> Option<&StreamOwner> { if index >= self.used { None } else { self.slot(index).owner.as_ref() } }
    pub(super) fn get_mut(&mut self, index: usize) -> Option<&mut StreamOwner> { if index >= self.used { None } else { self.slot_mut(index).owner.as_mut() } }
    pub(super) fn find(&self, id: StreamId) -> Option<usize> {
        (0..self.active).map(|order| self.slot(order).ordered).find(|index| self.slot(*index).owner.as_ref().map_or(false, |owner| owner.id == id))
    }
    pub(super) fn active_at(&self, order: usize) -> Option<(StreamId, usize)> {
        if order >= self.active { return None; }
        let index = self.slot(order).ordered;
        Some((self.slot(index).owner.as_ref()?.id, index))
    }
    pub(super) fn unlink(&mut self, index: usize) {
        let position = self.slot(index).position;
        if position == NONE { return; }
        let last = self.slot(self.active - 1).ordered;
        self.slot_mut(position).ordered = last; self.slot_mut(last).position = position;
        self.active -= 1; self.slot_mut(index).position = NONE;
    }
    pub(super) fn remove(&mut self, index: usize) -> StreamOwner {
        self.unlink(index); let owner = self.slot_mut(index).owner.take().expect("owned stream slot");
        let free = self.free; self.slot_mut(index).free = free; self.free = index; self.len -= 1; owner
    }
    #[cfg(feature = "unstable")]
    pub(super) fn len(&self) -> usize { self.len }
    pub(super) fn capacity(&self) -> usize { self.capacity }
    pub(super) fn active_len(&self) -> usize { self.active }
    #[cfg(feature = "unstable")]
    pub(super) fn is_empty(&self) -> bool { self.len == 0 }
}
impl Drop for StreamSlots {
    fn drop(&mut self) {
        for index in 0..self.used {
            // SAFETY: uniquely owned initialized array. If an actual payload
            // destructor panics, the whole original invoice remains MD-retained.
            unsafe { self.pointer.as_ptr().add(index).drop_in_place(); }
        }
        if self.capacity != 0 {
            let layout = Layout::array::<Slot>(self.capacity).expect("original source array Layout");
            // SAFETY: every actual Slot destroyed above, original exact pointer
            // Layout retained, no escaped accessor or owner remains.
            unsafe { alloc::dealloc(self.pointer.as_ptr().cast(), layout); }
        }
        if let Some(invoice) = self.invoice.take() { Invoice::after_actual_free(ManuallyDrop::into_inner(invoice)); }
    }
}


#[cfg(test)]
pub(crate) mod probe {
    use std::{alloc::Layout, sync::{Mutex, atomic::{AtomicBool, AtomicUsize, Ordering}}};
    pub(super) static SERIAL: Mutex<()> = Mutex::new(());
    pub(super) static SIZE: [AtomicUsize;2] = [AtomicUsize::new(0),AtomicUsize::new(0)];
    pub(super) static ALIGN: [AtomicUsize;2] = [AtomicUsize::new(0),AtomicUsize::new(0)];
    pub(super) static POINTER: [AtomicUsize;2] = [AtomicUsize::new(0),AtomicUsize::new(0)];
    pub(super) static FREED: [AtomicBool;2] = [AtomicBool::new(false),AtomicBool::new(false)];
    pub(super) static PAID_GROW: AtomicBool = AtomicBool::new(false);
    pub(super) static EARLY_GROW: AtomicBool = AtomicBool::new(false);
    pub(crate) fn allocated(pointer: *mut u8, layout: Layout) {
        for i in 0..2 {
            if !pointer.is_null() && SIZE[i].load(Ordering::SeqCst) == layout.size() && ALIGN[i].load(Ordering::SeqCst) == layout.align() {
                if i == 1 && !PAID_GROW.load(Ordering::SeqCst) { EARLY_GROW.store(true,Ordering::SeqCst); }
                let _ = POINTER[i].compare_exchange(0,pointer as usize,Ordering::SeqCst,Ordering::SeqCst);
            }
        }
    }
    pub(crate) fn deallocated(pointer: *mut u8) {
        for i in 0..2 { if POINTER[i].load(Ordering::SeqCst) == pointer as usize { FREED[i].store(true,Ordering::SeqCst); } }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use bytes::native_funding::{AllocationOwner, AllocationScope, ScopeRef};
    use std::sync::{Arc,atomic::{AtomicBool,AtomicUsize,Ordering}};
    #[derive(Default)]
    struct Original { live:AtomicUsize, refuse:AtomicBool }
    struct Paid { original:Arc<Original>, amount:usize, generation:usize }
    // SAFETY: finite actual source-array fixture; this source's true System
    // deallocation event must precede this consumed original counter credit.
    unsafe impl AllocationOwner for Paid {
        fn destroy(self:Box<Self>) {
            #[allow(clippy::boxed_local)]
            #[inline(never)]
            fn unbox(value:Box<Paid>)->Paid { *value }
            let paid=unbox(self);
            assert!(probe::FREED[paid.generation].load(Ordering::SeqCst),"actual complete old/new Slot array must free before credit");
            paid.original.live.fetch_sub(paid.amount,Ordering::SeqCst);
        }
    }
    // SAFETY: isolated component scope only, not an application issuer or
    // source/base qualification. Rebuilds this exact private Slot/Invoice family.
    unsafe impl AllocationScope for Original {
        fn reserve(&self,_:&[RequestedLayout])->Result<Charge,Error>{Err(Error::ScopeMismatch)}
        fn reserve_request(self:Arc<Self>,request:AllocationRequest<'_>)->Result<Charge,Error>{
            if self.refuse.load(Ordering::SeqCst){return Err(Error::Refused);}
            if !matches(request.actual)||request.total_ipc_bytes()?!=0{return Err(Error::InvalidRequest);}
            let generation=usize::from(request.actual[0].layout==requested(8)?[0].layout);
            if generation==1 {
                assert!(self.live.load(Ordering::SeqCst)>0,"full old capacity still prepaid during grow");
                assert!(!probe::FREED[0].load(Ordering::SeqCst),"old array overlaps new reserve");
                probe::PAID_GROW.store(true,Ordering::SeqCst);
            }
            let amount=request.actual.iter().map(|part|part.layout.size()).sum();
            self.live.fetch_add(amount,Ordering::SeqCst);
            // SAFETY: actual component original debit above precedes invoice
            // and data allocation; full owner Box is consumed before credit.
            Ok(unsafe {Charge::from_prepaid_owner(Box::new(Paid{original:self,amount,generation}))})
        }
    }
    fn observe(){
        for (index,capacity) in [4,8].iter().enumerate(){
            let layout=requested(*capacity).unwrap()[0].layout;
            probe::SIZE[index].store(layout.size(),Ordering::SeqCst);probe::ALIGN[index].store(layout.align(),Ordering::SeqCst);
            probe::POINTER[index].store(0,Ordering::SeqCst);probe::FREED[index].store(false,Ordering::SeqCst);
        }
        probe::PAID_GROW.store(false,Ordering::SeqCst);probe::EARLY_GROW.store(false,Ordering::SeqCst);
    }
    fn stop(){for size in &probe::SIZE{size.store(0,Ordering::SeqCst);}}
    fn owner(id:u32)->StreamOwner{StreamOwner::ordinary(super::super::Stream::new(id.into(),65535,65535))}
    #[test]
    fn actual_store_pointer_backing_full_overlap_and_old_new_system_free_before_original_credit(){
        let _serial=probe::SERIAL.lock().unwrap();observe();
        let mut slots=StreamSlots::new();
        for id in [1,3,5,7]{slots.insert(owner(id)).unwrap();}
        let original=Arc::new(Original::default());
        // SAFETY: finite actual source fixture; no native profile/issuer.
        let scope=unsafe{ScopeRef::from_prepaid_scope(original.clone())};
        // SAFETY: typed fixture accepts only actual structural Slot/Invoice.
        let base=unsafe{ConnectionControlScopeRef::from_prepaid_scope(scope)};
        slots.adopt(&base).unwrap();
        let old=requested(4).unwrap().iter().map(|x|x.layout.size()).sum::<usize>();
        assert_eq!(original.live.load(Ordering::SeqCst),old);
        slots.insert(owner(9)).unwrap();
        assert!(!probe::EARLY_GROW.load(Ordering::SeqCst));assert!(probe::FREED[0].load(Ordering::SeqCst));
        assert!(!probe::FREED[1].load(Ordering::SeqCst));
        assert_eq!(original.live.load(Ordering::SeqCst),requested(8).unwrap().iter().map(|x|x.layout.size()).sum::<usize>());
        assert_eq!(slots.find(9.into()),Some(4));
        drop(slots);assert!(probe::FREED[1].load(Ordering::SeqCst));assert_eq!(original.live.load(Ordering::SeqCst),0);stop();
    }
    #[test]
    fn actual_store_growth_refusal_keeps_old_owned_streams_keys_and_capacity_then_reuses_same_slot(){
        let _serial=probe::SERIAL.lock().unwrap();observe();let mut slots=StreamSlots::new();
        for id in [1,3,5,7]{slots.insert(owner(id)).unwrap();}
        let original=Arc::new(Original::default());
        // SAFETY: finite component original only; no native source qualification.
        let scope=unsafe{ScopeRef::from_prepaid_scope(original.clone())};
        // SAFETY: fixture only exact private structural pointer-array family.
        let base=unsafe{ConnectionControlScopeRef::from_prepaid_scope(scope)};slots.adopt(&base).unwrap();
        original.refuse.store(true,Ordering::SeqCst);
        assert!(matches!(slots.insert(owner(9)),Err(Error::Refused)));
        assert_eq!(slots.capacity,4);assert_eq!(slots.active_len(),4);assert_eq!(probe::POINTER[1].load(Ordering::SeqCst),0);
        for (index,id) in [1,3,5,7].iter().enumerate(){assert_eq!(slots.find((*id).into()),Some(index));}
        let removed=slots.remove(1);drop(removed);assert_eq!(slots.find(3.into()),None);
        slots.insert(owner(9)).unwrap();assert_eq!(slots.find(9.into()),Some(1));assert_eq!(slots.capacity,4);
        drop(slots);assert_eq!(original.live.load(Ordering::SeqCst),0);stop();
    }
    #[test]
    fn known_store_transaction_refuses_unknown16_before_adopting_any_original() {
        let _serial=probe::SERIAL.lock().unwrap();
        let mut store=super::super::store::Store::new();
        for id in (1..=17).step_by(2) { store.insert_owned(id.into(),owner(id)).unwrap(); }
        assert_eq!(store.source_capacity(),16);
        let original=Arc::new(Original::default());
        // SAFETY: finite no-credit fixture, no native source/profile/issuer.
        let scope=unsafe{ScopeRef::from_prepaid_scope(original.clone())};
        // SAFETY: isolated typed component bank only, never actual connection money.
        let base=unsafe{ConnectionControlScopeRef::from_prepaid_scope(scope)};
        assert_eq!(store.try_adopt_known_4_8(&base),Err(Error::ScopeMismatch));
        assert_eq!(original.live.load(Ordering::SeqCst),0,"unknowncapacity cannot acquire original fees or silently become knownzero");
        assert_eq!(store.source_capacity(),16);
    }

}
