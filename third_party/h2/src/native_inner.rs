//! Source-private outside custody of the actual nongeneric Streams Inner Arc.
//! No root/Scope/original is minted, and child payloads keep independent fees.
use crate::native_connection_origin::SourceOrigin;
use bytes::native_funding::{Charge,ConnectionControlScopeRef,Error};
use std::{alloc::Layout,fmt,mem::ManuallyDrop,ptr::NonNull,sync::Arc};
pub(crate) struct Owner{base:ManuallyDrop<ConnectionControlScopeRef>,fee:ManuallyDrop<Charge>}
#[derive(Clone,Copy,PartialEq,Eq,Debug)]pub(crate) struct Marker(NonNull<Owner>);
// SAFETY: the marker points to the stable outside Owner Box. Only one affine
// retirement owns it; Inner accesses its immutable canonical base under its
// existing Mutex. Unknown Drop retains the entire Arc+Box+original loan.
unsafe impl Send for Marker{}
// SAFETY: The stable outside Owner is retained by the one affine retirement. Shared marker access reads only its immutable thread-safe base; Inner mutation remains under its mutex.
unsafe impl Sync for Marker{}
impl Marker{
    pub(crate) fn same_original(self,base:&ConnectionControlScopeRef)->bool{
        // SAFETY: Only private live Inner/retirement callers hold this marker; their actual Owner Box remains retained while its immutable base is inspected.
        unsafe{self.0.as_ref()}.base.is_same_scope(base)}
    pub(crate) fn new(base:&ConnectionControlScopeRef,fee:Charge)->Self{let owner=Box::new(Owner{base:ManuallyDrop::new(base.clone()),fee:ManuallyDrop::new(fee)});
        #[cfg(test)]probe::bind(2,(&*owner as *const Owner).cast(),Layout::new::<Owner>());
        Self(NonNull::from(Box::leak(owner)))}
    pub(crate) fn destroy(self){let mut owner=unbox(
        // SAFETY: The private affine retirement or never-installed path owns this exact leaked Owner Box once. Unbox frees it before each initialized fee/base field is taken once.
        unsafe{Box::from_raw(self.0.as_ptr())});drop(
        // SAFETY: The private affine retirement or never-installed path owns this exact leaked Owner Box once. Unbox frees it before each initialized fee/base field is taken once.
        unsafe{ManuallyDrop::take(&mut owner.fee)});drop(
        // SAFETY: The private affine retirement or never-installed path owns this exact leaked Owner Box once. Unbox frees it before each initialized fee/base field is taken once.
        unsafe{ManuallyDrop::take(&mut owner.base)});}
    // Failed installation guarantees the Arc/Mutex was NEVER adopted by this
    // particular prospective claim. Only actual new Owner Box needs physical
    // release; Arc/Mutex prefix claims are unused, never installed prefix fees.
    pub(crate) fn discard_uninstalled(self){self.destroy();}
}
#[inline(never)]#[allow(clippy::boxed_local)]fn unbox(owner:Box<Owner>)->Owner{*owner}
pub(crate) fn owner_layout()->Layout{Layout::new::<Owner>()}
pub(crate) fn mutex_backend_layout()->Result<Layout,Error>{
    #[cfg(all(target_os="macos",any(target_arch="aarch64",target_arch="x86_64")))]
    {Layout::from_size_align(64,8).map_err(|_|Error::Capacity)}
    #[cfg(not(all(target_os="macos",any(target_arch="aarch64",target_arch="x86_64"))))]
    {Err(Error::UnknownOwnership)}
}
pub(crate) enum Attempt{Done,Pending(Arc<dyn SourceOrigin>),Unknown}
/// Outside affine keeper of the SAME actual Inner Arc and native Mutex.
/// Alias readiness is never physical free. There is no Clone/Weak/raw escape;
/// the original owner must drop all captured source/channel/task aliases before
/// retrying. Unknown/panic keeps the complete owner and original debt.
pub struct NativeInnerRetirement{source:Option<ManuallyDrop<Arc<dyn SourceOrigin>>>,owner:Option<Marker>,unknown:bool}
impl NativeInnerRetirement{
    pub(crate) fn new(source:Arc<dyn SourceOrigin>,owner:Marker)->Self{Self{source:Some(ManuallyDrop::new(source)),owner:Some(owner),unknown:false}}
    /// True only after actual final Arc, native Mutex/Inner children and Owner
    /// Box have physically freed in that order. False retains SAME live aliases.
    /// The enclosing genuine original must preserve/poison debt on error/panic.
    pub fn try_retire(&mut self)->Result<bool,Error>{
        if self.unknown{return Err(Error::UnknownOwnership);}let Some(owner)=self.owner else{return Ok(true);};
        let Some(source)=self.source.take()else{self.unknown=true;return Err(Error::UnknownOwnership);};
        match ManuallyDrop::into_inner(source).retire_inner_control(owner){
            Attempt::Done=>{self.owner=None;Ok(true)},Attempt::Pending(source)=>{self.source=Some(ManuallyDrop::new(source));Ok(false)},Attempt::Unknown=>{self.unknown=true;Err(Error::UnknownOwnership)},
        }
    }
}
impl fmt::Debug for NativeInnerRetirement{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{f.debug_struct("NativeInnerRetirement").field("unknown",&self.unknown).finish_non_exhaustive()}}
impl Drop for NativeInnerRetirement{fn drop(&mut self){let _whole_retained_arc=self.source.take();let _stable_retained_owner=self.owner.take();}}

#[cfg(test)]pub(crate) mod probe{
    use std::{alloc::Layout,cell::RefCell,sync::{Arc,Mutex}};
    #[derive(Clone,Copy)]struct Watch{pointer:usize,size:usize,align:usize,order:u64}
    const EMPTY:Watch=Watch{pointer:0,size:0,align:0,order:0};
    struct State{enabled:bool,generation:u64,capture_mutex:bool,clock:u64,watches:[Watch;4]}
    thread_local!{static STATE:RefCell<State>=const{RefCell::new(State{enabled:false,generation:0,capture_mutex:false,clock:0,watches:[EMPTY;4]})};}
    #[derive(Clone,Copy)]pub(crate) struct Snapshot{generation:u64,mask:u8}
    pub(crate) fn begin(){STATE.with(|state|{let mut state=state.borrow_mut();state.enabled=true;state.generation=state.generation.wrapping_add(1);state.capture_mutex=false;state.clock=0;state.watches=[EMPTY;4];});}
    pub(crate) fn stop(){STATE.with(|state|state.borrow_mut().enabled=false);}
    pub(crate) fn bind(index:usize,pointer:*const u8,layout:Layout){let _=STATE.try_with(|state|{let Ok(mut state)=state.try_borrow_mut()else{return;};if !state.enabled{return;}assert_eq!(state.watches[index].pointer,0,"one actual ctor per scoped oracle key");state.watches[index]=Watch{pointer:pointer as usize,size:layout.size(),align:layout.align(),order:0};});}
    pub(crate) fn ordinary_ctor<T>(source:&Arc<Mutex<T>>){
        let enabled=STATE.with(|state|state.borrow().enabled);if !enabled{return;}
        let(header,offset)=Layout::new::<[usize;2]>().extend(Layout::new::<Mutex<T>>()).unwrap();let pointer=Arc::as_ptr(source).cast::<u8>();bind(0,
            // SAFETY: The pointer is the actual Arc data address and offset is its measured header-to-data layout. Subtraction stays in that same Arc allocation and only records its base.
            unsafe{pointer.sub(offset)},header.pad_to_align());
        // Test-only exact source birth context for the SAME actual std Mutex
        // backend. No global first equal-size allocation or unrelated thread
        // can bind this key; selected std lock's one Box is captured here.
        STATE.with(|state|state.borrow_mut().capture_mutex=true);drop(source.lock().unwrap());STATE.with(|state|{let mut state=state.borrow_mut();state.capture_mutex=false;assert_ne!(state.watches[1].pointer,0,"actual selected std Mutex backend ctor must be seen");});
    }
    pub(crate) fn allocated(pointer:*mut u8,layout:Layout){if pointer.is_null(){return;}let _=STATE.try_with(|state|{let Ok(mut state)=state.try_borrow_mut()else{return;};if !state.enabled||!state.capture_mutex{return;}let actual=super::mutex_backend_layout().unwrap();assert_eq!(layout,actual,"exact source std Mutex ctor unexpectedly allocated another layout");assert_eq!(state.watches[1].pointer,0,"one backend for the actual selected Mutex");state.watches[1]=Watch{pointer:pointer as usize,size:layout.size(),align:layout.align(),order:0};});}
    pub(crate) fn before(pointer:*mut u8,layout:Layout)->Snapshot{STATE.try_with(|state|{let Ok(state)=state.try_borrow()else{return Snapshot{generation:0,mask:0};};let mut mask=0;if state.enabled{for(index,watch)in state.watches.iter().enumerate(){if watch.order==0&&watch.pointer==pointer as usize&&watch.size==layout.size()&&watch.align==layout.align(){mask|=1<<index;}}}Snapshot{generation:state.generation,mask}}).unwrap_or(Snapshot{generation:0,mask:0})}
    pub(crate) fn after(snapshot:Snapshot){if snapshot.mask==0{return;}let _=STATE.try_with(|state|{let Ok(mut state)=state.try_borrow_mut()else{return;};if !state.enabled||state.generation!=snapshot.generation{return;}for index in 0..4{if snapshot.mask&(1<<index)!=0{state.clock+=1;state.watches[index].order=state.clock;}}});}
    pub(crate) fn orders()->[u64;4]{STATE.with(|state|state.borrow().watches.map(|watch|watch.order))}
    pub(crate) fn bound(index:usize)->bool{STATE.with(|state|state.borrow().watches[index].pointer!=0)}
    pub(crate) fn actual_all_released(){STATE.with(|state|{let state=state.borrow();for watch in &state.watches{if watch.pointer!=0{assert_ne!(watch.order,0,"actual ctor ptr/Layout/generation not System-freed before original credit");}}});}
}
