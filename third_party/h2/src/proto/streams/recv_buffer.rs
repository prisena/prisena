//! One real source-owned RECEIVE pointer buffer. Slot arrays contain affine links and
//! next/free indices only; actual Frames/Events live in separate current Cells.
use bytes::native_funding::{AllocationRequest,Charge,ConnectionControlScopeRef,Error,IpcCharge,RequestedLayout,Role,ScopeRef,
};
use std::{alloc::{self,Layout},fmt,marker::PhantomData,mem::ManuallyDrop,ptr::NonNull,
};
const NONE:usize=usize::MAX;
struct Link{pointer:NonNull<()>,destroy:unsafe fn(NonNull<()>),
}
impl Drop for Link{fn drop(&mut self){
    // SAFETY: cell paired this exact live allocation with destroy_cell::<T>. This non-cloneable Link is the sole owner, so its destructor consumes that matching Box once.
    unsafe{(self.destroy)(self.pointer)};}}
struct Slot{owner:Option<Link>,next:Option<usize>,free:usize,
}
impl Slot{fn empty()->Self{Self{owner:None,next:None,free:NONE,
        }}}
struct Invoice{base:ManuallyDrop<ConnectionControlScopeRef>,fee:ManuallyDrop<Charge>,
}
impl Invoice{
    fn new(capacity:usize,base:&ConnectionControlScopeRef)->Result<Box<Self>,Error>{
        let actual=requested_layouts(capacity)?;let scope=
            // SAFETY: This private source method quotes only the actual fixed pointer-array and its invoice as connection control; the same original validates both layouts before construction.
            unsafe{base.as_source_scope()};
        let fee=scope.reserve_request(AllocationRequest{actual:&actual,ipc:IpcCharge::Control,
        })?;
        let owner=Box::new(Self{base:ManuallyDrop::new(base.clone()),fee:ManuallyDrop::new(fee),
        });
        #[cfg(test)] probe::bind((&*owner as *const Self).cast(),Layout::new::<Self>());
        Ok(owner)
    }
    #[inline(never)]#[allow(clippy::boxed_local)]fn unbox(value:Box<Self>)->Self{*value}
    fn after_array_free(value:Box<Self>){let value=Self::unbox(value);drop(ManuallyDrop::into_inner(value.fee));drop(ManuallyDrop::into_inner(value.base));}
}
pub(crate) fn requested_layouts(capacity:usize)->Result<[RequestedLayout;2],Error>{
    if capacity<4||!capacity.is_power_of_two()||capacity>u32::MAX as usize{return Err(Error::Capacity);}
    Ok([RequestedLayout{role:Role::Shared,layout:Layout::array::<Slot>(capacity).map_err(|_|Error::Capacity)?,
        },RequestedLayout{role:Role::Invoice,layout:Layout::new::<Invoice>(),
        },
    ])
}
/// SAME buffer and backing for ordinary/native traffic. T affects ONLY its
/// separately owned current Cell; no generic T selects structural eligibility.
pub struct Buffer<T>{
    pointer:NonNull<Slot>,capacity:usize,used:usize,free:usize,len:usize,
    base:Option<ConnectionControlScopeRef>,invoice:Option<ManuallyDrop<Box<Invoice>>>,marker:PhantomData<T>,
}
// SAFETY: this buffer uniquely owns its raw array/affine Cells; the marker T
// preserves actual Send requirements, including original non-Send APIs.
unsafe impl<T:Send> Send for Buffer<T>{}
impl<T> fmt::Debug for Buffer<T>{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{f.debug_struct("Buffer").field("capacity",&self.capacity).field("len",&self.len).finish()}}
impl<T> Buffer<T>{
    pub(super) fn source_fee_owner_4_8(&self)->Result<usize,Error>{
        self.source_allocations_4_8()?;
        let invoice=self.invoice.as_ref().ok_or(Error::UnknownOwnership)?;
        invoice.fee.allocation_observation().map(|part|part.0).ok_or(Error::UnknownOwnership)
    }

    pub(super) fn source_allocations_4_8(&self)->Result<[(usize,Layout);2],Error>{
        if self.capacity!=4&&self.capacity!=8{return Err(Error::ScopeMismatch);}
        if self.base.is_none(){return Err(Error::UnknownOwnership);}
        let invoice=self.invoice.as_ref().ok_or(Error::UnknownOwnership)?;
        let actual=requested_layouts(self.capacity)?;
        Ok([(self.pointer.as_ptr() as usize,actual[0].layout),((&***invoice as *const Invoice) as usize,actual[1].layout),
        ])
    }

    pub fn is_empty(&self)->bool{self.len==0}
    pub fn new()->Self{Self{pointer:NonNull::dangling(),capacity:0,used:0,free:NONE,len:0,base:None,invoice:None,marker:PhantomData,
        }}
    pub(super) fn capacity(&self)->usize{self.capacity}
    pub(super) fn connection_control_base(&self) -> Option<&ConnectionControlScopeRef> {
        self.base.as_ref()
    }
    pub(super) fn adopt_known_base(&mut self,base:&ConnectionControlScopeRef,
    )->Result<usize,Error>{
        if self.capacity!=0&&self.capacity!=4&&self.capacity!=8{return Err(Error::ScopeMismatch);}
        if let Some(old)=&self.base{return if old.is_same_scope(base){Ok(self.capacity)}else{Err(Error::ScopeMismatch)};}
        if self.invoice.is_some(){return Err(Error::ScopeMismatch);}
        let invoice=if self.capacity==0{None}else{Some(ManuallyDrop::new(Invoice::new(self.capacity,base)?))};
        self.invoice=invoice;self.base=Some(base.clone());
        #[cfg(test)] if self.capacity!=0{probe::bind(self.pointer.as_ptr().cast(),requested_layouts(self.capacity)?[0].layout,
            );}
        Ok(self.capacity)
    }
    fn slot(&self,index:usize)->&Slot{assert!(index<self.used);
        // SAFETY: index is checked below used; every used slot was initialized in the retained array. The shared borrow excludes growth and mutation.
        unsafe{&*self.pointer.as_ptr().add(index)}}
    fn slot_mut(&mut self,index:usize)->&mut Slot{assert!(index<self.used);
        // SAFETY: index is checked below used; all used slots are initialized, and the unique buffer borrow excludes other references or growth.
        unsafe{&mut*self.pointer.as_ptr().add(index)}}
    fn ensure_slot(&mut self)->Result<(),Error>{
        if self.free!=NONE||self.used<self.capacity{return Ok(());}
        let capacity=self.capacity.checked_mul(2).ok_or(Error::Capacity)?.max(4);let actual=requested_layouts(capacity)?;
        // Every old capacity remains alive and paid until the complete new
        // array/invoice is paid/allocated and every unique link has moved.
        let invoice=self.base.as_ref().map(|base|Invoice::new(capacity,base)).transpose()?;
        let pointer=match NonNull::new(
            // SAFETY: The checked nonzero Slot-array layout was paid above. alloc returns raw backing only; null is handled before any initialization or dereference.
            unsafe{alloc::alloc(actual[0].layout)}.cast::<Slot>(),
        ){Some(pointer)=>pointer,None=>{if let Some(invoice)=invoice{Invoice::after_array_free(invoice);}return Err(Error::Allocation);}};
        #[cfg(test)] if self.base.is_some(){probe::bind(pointer.as_ptr().cast(),actual[0].layout);}
        for index in 0..capacity{
            // SAFETY: The new backing was allocated for exactly capacity Slots; each in-bounds position receives an initialized empty Slot before publication.
            unsafe{pointer.as_ptr().add(index).write(Slot::empty());}}
        for index in 0..self.used{
            // SAFETY: Both arrays remain allocated, old used slots are initialized, and the unique buffer borrow permits moving each affine Slot once into the distinct new array.
            unsafe{pointer.as_ptr().add(index).write(self.pointer.as_ptr().add(index).read());}}
        let old=self.pointer;let old_capacity=self.capacity;let old_invoice=self.invoice.take();self.pointer=pointer;self.capacity=capacity;self.invoice=invoice.map(ManuallyDrop::new);
        if old_capacity!=0{
            // SAFETY: old is the actual old array, with its original checked layout. All owning Slots have moved to the new array, so raw deallocation must not drop them again.
            unsafe{alloc::dealloc(old.as_ptr().cast(),requested_layouts(old_capacity)?[0].layout,
                )};if let Some(invoice)=old_invoice{Invoice::after_array_free(ManuallyDrop::into_inner(invoice));}}
        Ok(())
    }
    fn insert(&mut self,owner:Link)->usize{
        assert!(self.free!=NONE||self.used<self.capacity);let index=if self.free==NONE{let index=self.used;self.used+=1;index}else{let index=self.free;self.free=self.slot(index).free;index};
        let slot=self.slot_mut(index);slot.owner=Some(owner);slot.next=None;slot.free=NONE;self.len+=1;index
    }
    fn remove(&mut self,index:usize)->(Link,Option<usize>){let free=self.free;let slot=self.slot_mut(index);let owner=slot.owner.take().expect("same actual buffered Cell");let next=slot.next.take();slot.free=free;self.free=index;self.len-=1;(owner,next)}
}
impl<T> Drop for Buffer<T>{fn drop(&mut self){
    for index in 0..self.used{
        // SAFETY: Every slot below used is initialized and uniquely owned by this buffer; each is dropped once before its array is deallocated.
        unsafe{self.pointer.as_ptr().add(index).drop_in_place();}}
    if self.capacity!=0{
        // SAFETY: A nonzero capacity names the sole live allocation made with this exact Slot-array layout; all its initialized children were dropped above.
        unsafe{alloc::dealloc(self.pointer.as_ptr().cast(),Layout::array::<Slot>(self.capacity).expect("actual original source array"),
                )};}
    if let Some(invoice)=self.invoice.take(){Invoice::after_array_free(ManuallyDrop::into_inner(invoice));}
}}
struct Cell<T>{value:Option<T>,fee:ManuallyDrop<Option<Charge>>,scope:ManuallyDrop<Option<ScopeRef>>,
}
pub(crate) fn current_cell_layouts<T>()->[RequestedLayout;1]{[RequestedLayout{role:Role::Backing,layout:Layout::new::<Cell<T>>(),
    }]}
fn cell<T>(value:T,scope:Option<&ScopeRef>,operation:bytes::native_funding::SourceOperation,
)->Result<Link,(Error,T)>{
    // SAFETY: private fixed Recv/Send entrypoints above select the pinned
    // source operation; generic T/Role/layout/wire fields never choose it.
    let fee=if let Some(scope)=scope{let actual=current_cell_layouts::<T>();match scope.reserve_source_request(unsafe{bytes::native_funding::SourceAllocationRequest::from_source(operation,AllocationRequest{actual:&actual,ipc:IpcCharge::Control,
                },
            )}){Ok(fee)=>Some(fee),Err(error)=>return Err((error,value)),
        }}else{None};
    let value=Box::new(Cell{value:Some(value),fee:ManuallyDrop::new(fee),scope:ManuallyDrop::new(scope.cloned()),
    });
    #[cfg(test)] if scope.is_some(){probe::bind((&*value as *const Cell<T>).cast(),Layout::new::<Cell<T>>());}
    Ok(Link{pointer:NonNull::from(Box::leak(value)).cast(),destroy:destroy_cell::<T>,
    })
}
#[inline(never)]#[allow(clippy::boxed_local)]fn unbox_cell<T>(value:Box<Cell<T>>)->Cell<T>{*value}
unsafe fn destroy_cell<T>(pointer:NonNull<()>){let mut cell=unbox_cell(
    // SAFETY: The erased pointer and destructor were paired by cell::<T>. This sole Link reconstructs that matching Box once; outer free precedes taking its initialized fee/scope once.
    unsafe{Box::from_raw(pointer.cast::<Cell<T>>().as_ptr())},
    );drop(cell.value.take());drop(
    // SAFETY: The erased pointer and destructor were paired by cell::<T>. This sole Link reconstructs that matching Box once; outer free precedes taking its initialized fee/scope once.
    unsafe{ManuallyDrop::take(&mut cell.fee)},
    );drop(
    // SAFETY: The erased pointer and destructor were paired by cell::<T>. This sole Link reconstructs that matching Box once; outer free precedes taking its initialized fee/scope once.
    unsafe{ManuallyDrop::take(&mut cell.scope)},
    );}
fn take_cell<T>(link:Link)->T{
    let link=ManuallyDrop::new(link);let mut cell=unbox_cell(
        // SAFETY: Consuming the sole Link suppresses its destructor and reconstructs its exact paired Cell<T> Box once, with no other owning aliases.
        unsafe{Box::from_raw(link.pointer.cast::<Cell<T>>().as_ptr())},
    );let value=cell.value.take().expect("actual buffered value");
    // This fee covers ONLY the actual current Cell Box, physically freed by
    // consuming unbox. Returned Bytes/HeaderMap child owners retain their own
    // independent original payments; next caller's outer body is separate.
    drop(
        // SAFETY: The Cell Box has already been physically freed. Its initialized fee and scope are taken once after extracting the independently owned T.
        unsafe{ManuallyDrop::take(&mut cell.fee)},
    );drop(
        // SAFETY: The Cell Box has already been physically freed. Its initialized fee and scope are taken once after extracting the independently owned T.
        unsafe{ManuallyDrop::take(&mut cell.scope)},
    );value
}
#[derive(Debug)]pub struct Deque{indices:Option<Indices>,
}
#[derive(Debug,Default,Copy,Clone)]struct Indices{head:usize,tail:usize,
}
impl Deque{
    pub fn new()->Self{Self{indices:None}}
    pub fn is_empty(&self)->bool{self.indices.is_none()}
    pub(super) fn front<'a,T>(&self,buffer:&'a Buffer<T>)->Option<&'a T>{
        let index=self.indices?.head;let owner=buffer.slot(index).owner.as_ref()?;
        // SAFETY: exact same T buffer created every paired Cell, immutable
        // borrow retains slot/Box and excludes removal/growth for this view.
        unsafe{owner.pointer.cast::<Cell<T>>().as_ref()}.value.as_ref()
    }
    /// Fixed Headers-only entrypoint. DATA/Info/Trailers and generic T cannot
    /// acquire this operation, even with a live wire allocation or equal layout.
    pub(super) fn push_back_metadata_headers(
        &mut self,
        buffer: &mut Buffer<super::recv::Event>,
        message: http::Response<()>,
        role: crate::native_raw_response_metadata::PreflightedMetadataFrame,
    ) -> Result<(), Error> {
        let scope = role.scope().clone();
        // Consume the actual Origin Arc BEFORE queueing the Event. This avoids
        // a source Inner -> queue -> Origin -> Inner reference cycle.
        drop(role);
        self.push_back_source(
            buffer,
            super::recv::Event::Headers(super::peer::PollMessage::Client(message)),
            Some(&scope),
            bytes::native_funding::SourceOperation::H2RawResponseMetadata(
                bytes::native_funding::H2RawResponseMetadataPart::RecvHeaders,
            ),
        )
    }
    pub(super) fn push_back_recv<T>(&mut self,buffer:&mut Buffer<T>,value:T,scope:Option<&ScopeRef>,
    )->Result<(),Error>{self.push_back_source(buffer,value,scope,bytes::native_funding::SourceOperation::H2RecvEvent,
        )}
    pub(super) fn push_back_send<T>(&mut self,buffer:&mut Buffer<T>,value:T,scope:Option<&ScopeRef>,
    )->Result<(),Error>{self.push_back_source(buffer,value,scope,bytes::native_funding::SourceOperation::H2SendFrame,
        )}
    fn push_back_source<T>(&mut self,buffer:&mut Buffer<T>,value:T,scope:Option<&ScopeRef>,operation:bytes::native_funding::SourceOperation,
    )->Result<(),Error>{
        if scope.is_some()&&buffer.base.is_none(){return Err(Error::UnknownOwnership);}
        buffer.ensure_slot()?;let owner=cell(value,scope,operation).map_err(|(error,_unused)|error)?;let index=buffer.insert(owner);self.link_back(buffer,index);Ok(())
    }
    pub(super) fn push_front_send<T>(&mut self,buffer:&mut Buffer<T>,value:T,scope:Option<&ScopeRef>,
    )->Result<(),Error>{
        if scope.is_some()&&buffer.base.is_none(){return Err(Error::UnknownOwnership);}
        buffer.ensure_slot()?;let owner=cell(value,scope,bytes::native_funding::SourceOperation::H2SendFrame,
        ).map_err(|(error,_unused)|error)?;let index=buffer.insert(owner);
        if let Some(indices)=self.indices.as_mut(){buffer.slot_mut(index).next=Some(indices.head);indices.head=index;}else{self.indices=Some(Indices{head:index,tail:index,
            });}Ok(())
    }
    fn link_back<T>(&mut self,buffer:&mut Buffer<T>,index:usize){match &mut self.indices{Some(indices)=>{buffer.slot_mut(indices.tail).next=Some(index);indices.tail=index}
            None=> {
                self.indices=Some(Indices{head:index,tail:index,
                })
            }
        }}
    pub fn pop_front<T>(&mut self,buffer:&mut Buffer<T>)->Option<T>{
        let mut indices=self.indices?;let(owner,next)=buffer.remove(indices.head);
        if indices.head==indices.tail{assert!(next.is_none());self.indices=None;}else{indices.head=next.expect("same buffered deque link");self.indices=Some(indices);}
        Some(take_cell(owner))
    }
}

#[cfg(test)]
pub(crate) mod probe{
    use std::{alloc::Layout,cell::RefCell};
    const MAX:usize=64;
    #[derive(Clone,Copy)]struct Watch{pointer:usize,size:usize,align:usize,group:usize,freed:bool,
    }
    const EMPTY:Watch=Watch{pointer:0,size:0,align:0,group:0,freed:false,
    };
    struct State{enabled:bool,generation:u64,group:usize,next:usize,watches:[Watch;MAX],
    }
    thread_local!{static STATE:RefCell<State>=const{RefCell::new(State{enabled:false,generation:0,group:0,next:0,watches:[EMPTY;MAX]})};}
    #[derive(Clone,Copy)]pub(crate) struct Snapshot{generation:u64,bits:u64,
    }
    pub(crate) fn begin(){STATE.with(|state|{let mut state=state.borrow_mut();state.enabled=true;state.generation=state.generation.wrapping_add(1);state.group=0;state.next=0;state.watches=[EMPTY;MAX];});}
    pub(crate) fn stop(){STATE.with(|state|state.borrow_mut().enabled=false);}
    pub(crate) fn register()->usize{STATE.with(|state|{let mut state=state.borrow_mut();assert!(state.enabled);state.group+=1;state.group})}
    pub(crate) fn bind(pointer:*const u8,layout:Layout){let _=STATE.try_with(|state|{let Ok(mut state)=state.try_borrow_mut()else{return;};if !state.enabled{return;}let index=state.next;assert!(index<MAX);state.watches[index]=Watch{pointer:pointer as usize,size:layout.size(),align:layout.align(),group:state.group,freed:false,
            };state.next+=1;});}
    // Capture the exact real ctor pointer/Layout plus this generation BEFORE
    // System dealloc; never guess by first equal size or reread a reused pointer.
    pub(crate) fn before(pointer:*mut u8,layout:Layout)->Snapshot{STATE.try_with(|state|{let Ok(state)=state.try_borrow()else{return Snapshot{generation:0,bits:0,
                    };};let mut bits=0;if state.enabled{for(index,watch)in state.watches[..state.next].iter().enumerate(){if !watch.freed&&watch.pointer==pointer as usize&&watch.size==layout.size()&&watch.align==layout.align(){bits|=1<<index;}}}Snapshot{generation:state.generation,bits,
                }}).unwrap_or(Snapshot{generation:0,bits:0,
            })}
    pub(crate) fn after(snapshot:Snapshot){if snapshot.bits==0{return;}let _=STATE.try_with(|state|{let Ok(mut state)=state.try_borrow_mut()else{return;};if !state.enabled||state.generation!=snapshot.generation{return;}for index in 0..state.next{if snapshot.bits&(1<<index)!=0{state.watches[index].freed=true;}}});}
    pub(crate) fn released(group:usize,expected:usize){STATE.with(|state|{let state=state.borrow();let mut count=0;for watch in &state.watches[..state.next]{if watch.group==group{count+=1;assert!(watch.freed,"exact source ctor pointer/Layout/gen must be System-freed before original credit");}}assert_eq!(count,expected,"every actual source outer allocation must be bound");});}
    pub(crate) fn released_optional(group:usize){STATE.with(|state|{let state=state.borrow();let mut count=0;for watch in &state.watches[..state.next]{if watch.group==group{count+=1;assert!(watch.freed,"every actually born codec Box must System-free before credit");}}assert!(count<=1,"one prepared codec Cell cannot mint multiple live owners");});}
    pub(crate) fn constructed()->usize{STATE.with(|state|state.borrow().next)}
}
#[cfg(test)]
mod tests{
    use super::*;
    use bytes::native_funding::{AllocationOwner,AllocationScope};
    use std::sync::{Arc,atomic::{AtomicBool,AtomicUsize,Ordering},
    };
    #[derive(Default)]struct Original{live:AtomicUsize,calls:AtomicUsize,refuse:AtomicBool,structural:bool,
    }
    struct Paid{original:Arc<Original>,amount:usize,group:usize,parts:usize,
    }
    // SAFETY: finite source-only fixture, not app currency or Source authority.
    // Actual bound System frees must precede consumed fee-owner Box and credit.
    unsafe impl AllocationOwner for Paid{fn destroy(self:Box<Self>){#[inline(never)]#[allow(clippy::boxed_local)]fn unbox(value:Box<Paid>)->Paid{*value}let paid=unbox(self);probe::released(paid.group,paid.parts);paid.original.live.fetch_sub(paid.amount,Ordering::SeqCst);}}
    // SAFETY: accepts only exact source-private arrays or exact Payload Cell,
    // explicitIPC0 and debits complete layout+fee-owner BEFORE constructors.
    unsafe impl AllocationScope for Original{
        // Finite source-only fixture: dispatch by the explicit pinned source
        // operation BEFORE its independently checked layouts/IPC. This grants
        // no application original, source/profile or generic payer authority.
        fn reserve_source_request(self:Arc<Self>,source:bytes::native_funding::SourceAllocationRequest<'_>,
        )->Result<bytes::native_funding::Charge,bytes::native_funding::Error>{
            if !matches!(source.operation(),bytes::native_funding::SourceOperation::H2RecvEvent){return Err(bytes::native_funding::Error::InvalidRequest);}
            self.reserve_request(source.request())
        }

        fn reserve(&self,_:&[RequestedLayout])->Result<Charge,Error>{Err(Error::ScopeMismatch)}
        fn reserve_request(self:Arc<Self>,request:AllocationRequest<'_>,
        )->Result<Charge,Error>{
            if self.refuse.load(Ordering::SeqCst){return Err(Error::Refused);}
            if request.total_ipc_bytes()?!=0{return Err(Error::InvalidRequest);}
            let same=|expected:&[RequestedLayout]| {
                request.actual.len()==expected.len()&&request.actual.iter().zip(expected).all(|(a,b)|a.layout==b.layout&&a.role==b.role)
            };
            if self.structural{if ![4,8].into_iter().any(|n|same(&requested_layouts(n).unwrap())){return Err(Error::Refused);}}else if !same(&current_cell_layouts::<Payload>()){return Err(Error::InvalidRequest);}
            let amount=request.actual.iter().map(|part|part.layout.size()).sum::<usize>()+Layout::new::<Paid>().size();self.live.fetch_add(amount,Ordering::SeqCst);self.calls.fetch_add(1,Ordering::SeqCst);let group=probe::register();let parts=request.actual.len();
            Ok(
                // SAFETY: The finite fixture has debited all requested layouts plus the actual Paid owner before creating this charge; its destructor verifies the bound System frees before credit.
                unsafe{Charge::from_prepaid_owner(Box::new(Paid{original:self,amount,group,parts,
                    }))},
            )
        }
    }
    struct Payload{value:usize,dropped:Arc<AtomicUsize>,panic:bool,
    }
    impl Drop for Payload{fn drop(&mut self){self.dropped.fetch_add(1,Ordering::SeqCst);assert!(!self.panic,"selected payload destructor panic");}}
    fn payload(value:usize,dropped:&Arc<AtomicUsize>)->Payload{Payload{value,dropped:dropped.clone(),panic:false,
        }}
    fn scope(original:&Arc<Original>)->ScopeRef{
        // SAFETY: The finite fixture implements the exact layout/IPC checks and physical-free oracle; this Arc preserves that same prepaid source without application authority.
        unsafe{ScopeRef::from_prepaid_scope(original.clone())}}
    fn base(original:&Arc<Original>)->ConnectionControlScopeRef{
        // SAFETY: The finite fixture uses this same prepaid scope only for independently checked fixed structural layouts; it creates no application connection authority.
        unsafe{ConnectionControlScopeRef::from_prepaid_scope(scope(original))}}
    #[test]fn actual_receive_array_mixed_two_originals_full_overlap_peek_and_system_free(){
        probe::begin();let structural=Arc::new(Original{structural:true,..Original::default()});let a=Arc::new(Original::default());let b=Arc::new(Original::default());let sa=scope(&a);let sb=scope(&b);let dropped=Arc::new(AtomicUsize::new(0));let mut buffer=Buffer::new();let mut first=Deque::new();let mut second=Deque::new();
        first.push_back_recv(&mut buffer,payload(0,&dropped),None).unwrap();first.push_back_recv(&mut buffer,payload(1,&dropped),None).unwrap();buffer.adopt_known_base(&base(&structural)).unwrap();
        first.push_back_recv(&mut buffer,payload(2,&dropped),Some(&sa)).unwrap();second.push_back_recv(&mut buffer,payload(3,&dropped),Some(&sb)).unwrap();assert_eq!(buffer.capacity,4);let live=a.live.load(Ordering::SeqCst);let count=probe::constructed();assert_eq!(first.front(&buffer).unwrap().value,0);assert_eq!(probe::constructed(),count);assert_eq!(a.live.load(Ordering::SeqCst),live);
        structural.refuse.store(true,Ordering::SeqCst);assert_eq!(second.push_back_recv(&mut buffer,payload(4,&dropped),Some(&sb)),Err(Error::Refused));assert_eq!(buffer.capacity,4);assert_eq!(b.calls.load(Ordering::SeqCst),1);assert_eq!(probe::constructed(),count);structural.refuse.store(false,Ordering::SeqCst);
        second.push_back_recv(&mut buffer,payload(5,&dropped),Some(&sb)).unwrap();assert_eq!(buffer.capacity,8);assert_eq!(structural.calls.load(Ordering::SeqCst),2);assert_eq!(first.pop_front(&mut buffer).unwrap().value,0);assert_eq!(first.pop_front(&mut buffer).unwrap().value,1);let moved=first.pop_front(&mut buffer).unwrap();assert_eq!(moved.value,2);assert_eq!(a.live.load(Ordering::SeqCst),0,"actual Cell outerfree before moving child to caller");drop(moved);assert!(b.live.load(Ordering::SeqCst)>0);assert_eq!(second.pop_front(&mut buffer).unwrap().value,3);assert_eq!(second.pop_front(&mut buffer).unwrap().value,5);assert_eq!(b.live.load(Ordering::SeqCst),0);assert!(first.is_empty()&&second.is_empty());drop(buffer);assert_eq!(structural.live.load(Ordering::SeqCst),0);assert_eq!(dropped.load(Ordering::SeqCst),6);probe::stop();
    }
    #[test]fn actual_receive_unknown16_and_foreign_base_refuse_without_new_claims(){
        probe::begin();let dropped=Arc::new(AtomicUsize::new(0));let structural=Arc::new(Original{structural:true,..Original::default()});let mut buffer=Buffer::new();let mut deque=Deque::new();for n in 0..9{deque.push_back_recv(&mut buffer,payload(n,&dropped),None).unwrap();}assert_eq!(buffer.capacity,16);assert_eq!(buffer.adopt_known_base(&base(&structural)),Err(Error::ScopeMismatch));assert_eq!(structural.calls.load(Ordering::SeqCst),0);drop(buffer);
        let mut buffer=Buffer::<Payload>::new();buffer.adopt_known_base(&base(&structural)).unwrap();let foreign=Arc::new(Original{structural:true,..Original::default()});assert_eq!(buffer.adopt_known_base(&base(&foreign)),Err(Error::ScopeMismatch));assert_eq!(foreign.calls.load(Ordering::SeqCst),0);drop(buffer);probe::stop();
    }
    #[test]fn actual_receive_current_refusal_before_cell_ctor_and_payload_panic_keeps_unknown_debt(){
        probe::begin();let structural=Arc::new(Original{structural:true,..Original::default()});let current=Arc::new(Original::default());let dropped=Arc::new(AtomicUsize::new(0));let mut buffer=Buffer::new();buffer.adopt_known_base(&base(&structural)).unwrap();let mut deque=Deque::new();current.refuse.store(true,Ordering::SeqCst);assert_eq!(deque.push_back_recv(&mut buffer,payload(0,&dropped),Some(&scope(&current))),Err(Error::Refused));assert!(deque.is_empty());assert_eq!(current.calls.load(Ordering::SeqCst),0);assert_eq!(probe::constructed(),2,"only actual structural array+Invoice born");current.refuse.store(false,Ordering::SeqCst);
        let mut value=payload(1,&dropped);value.panic=true;deque.push_back_recv(&mut buffer,value,Some(&scope(&current))).unwrap();assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(||drop(buffer))).is_err());assert!(current.live.load(Ordering::SeqCst)>0);assert!(structural.live.load(Ordering::SeqCst)>0,"no arrayfree proof after child panic, retain complete debt");probe::stop();
    }
}
