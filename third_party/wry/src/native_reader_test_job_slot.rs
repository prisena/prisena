//! Reusable original-paid Job metadata storage. Each native phase gets a NEW
//! opaque CFAllocator metadata object, while controlled Cookie/Buffer storage
//! keeps the same original loans. Native context generation is immutable until
//! all three real retirement receipts and callback exclusion match that phase.
use crate::native_reader_test::ReaderTestBinding;
use crate::native_reader_test_channel::ReaderTestIndexLease;
use crate::native_reader_test_job::{ReaderJobEvent,ReaderJobScript,READER_JOB_UNITS};
use crate::native_reader_test_job_generation::{GenerationError,GenerationToken,SlotGeneration};
use crate::native_response::{NativeOwnedResponseBody,NativeResponseError as E,NativeResponseOwner,NativeResponsePayer,NativeResponseReservation};
use objc2::MainThreadMarker;
use std::{alloc::Layout,cell::UnsafeCell,ffi::c_void,marker::PhantomData,mem::ManuallyDrop,panic::AssertUnwindSafe,ptr::{self,NonNull},rc::Rc,sync::atomic::{AtomicPtr,AtomicUsize,Ordering}};
type Cf=*const c_void;
#[repr(C)]
struct Context {version:isize,info:*mut c_void,retain:Option<unsafe extern "C" fn(*const c_void)->*const c_void>,release:Option<unsafe extern "C" fn(*const c_void)>,description:Option<unsafe extern "C" fn(*const c_void)->Cf>,allocate:Option<unsafe extern "C" fn(isize,usize,*mut c_void)->*mut c_void>,reallocate:Option<unsafe extern "C" fn(*mut c_void,isize,usize,*mut c_void)->*mut c_void>,deallocate:Option<unsafe extern "C" fn(*mut c_void,*mut c_void)>,preferred:Option<unsafe extern "C" fn(isize,usize,*mut c_void)->isize>}
#[link(name="CoreFoundation",kind="framework")]
unsafe extern "C-unwind"{static kCFAllocatorSystemDefault:Cf;fn CFAllocatorCreate(allocator:Cf,context:*mut Context)->Cf;fn CFStringCreateWithCharactersNoCopy(allocator:Cf,characters:*const u16,count:isize,deallocator:Cf)->Cf;fn CFStringGetCharactersPtr(value:Cf)->*const u16;fn CFGetAllocator(value:Cf)->Cf;fn CFRetain(value:Cf)->Cf;fn CFRelease(value:Cf);fn CFRunLoopSourceSignal(value:Cf);fn CFRunLoopGetMain()->Cf;fn CFRunLoopWakeUp(value:Cf);}
struct Buffer {script:UnsafeCell<ReaderJobScript>,scope:UnsafeCell<Option<NativeOwnedResponseBody>>,job:UnsafeCell<[u8;96]>,job_len:AtomicUsize}
// SAFETY: source writes only under generation-exclusive state. The scope/job
// are bound once before publication; no mutable buffer or raw owner escapes.
unsafe impl Send for Buffer {}
unsafe impl Sync for Buffer {}
struct Owner {buffer:Option<Box<Buffer>>,fee:ManuallyDrop<NativeResponseReservation>}
impl NativeResponseOwner for Owner {
 fn borrow_bytes(&self)->&[u8]{let script=unsafe{&*self.buffer.as_ref().expect("paid slot").script.get()};let units=script.capacity_units();unsafe{std::slice::from_raw_parts(units.as_ptr().cast(),READER_JOB_UNITS*2)}}
}
impl Drop for Owner {fn drop(&mut self){if std::thread::panicking(){self.fee.poison_original();std::mem::forget(self.buffer.take());return;}drop(self.buffer.take());drop(unsafe{ManuallyDrop::take(&mut self.fee)});}}
struct Payer(NativeOwnedResponseBody);
impl NativeResponsePayer for Payer {type Loan=NativeResponseReservation;fn reserve(&self,layout:Layout,ipc:usize)->Result<Self::Loan,E>{self.0.reserve_future(layout,ipc)}fn poison_original(&self){self.0.poison_original();}}
struct Cookie {
 refs:AtomicUsize,epoch:SlotGeneration,signal:AtomicPtr<c_void>,
 // Written only under the exclusive new-generation transition. A native
 // allocator holds a strong Cookie ref for its entire context lifetime, so
 // every callback copies THIS immutable token before any reference can retire.
 context_token:UnsafeCell<Option<GenerationToken>>,
 buffer:NonNull<Buffer>,body:ManuallyDrop<NativeOwnedResponseBody>,fee:ManuallyDrop<NativeResponseReservation>,
}
unsafe fn value<'a>(p:NonNull<Cookie>)->&'a Cookie{unsafe{p.as_ref()}}
fn error(error:GenerationError)->E{match error{GenerationError::Busy|GenerationError::Closed=>E::Closed,GenerationError::Invariant=>E::Invariant}}
fn checked<T>(p:NonNull<Cookie>,result:Result<T,GenerationError>)->Result<T,E>{match result{Ok(value)=>Ok(value),Err(GenerationError::Busy)=>Err(E::Closed),Err(failure)=>{poison(p);Err(error(failure))}}}
fn poison(p:NonNull<Cookie>){let info=unsafe{value(p)};info.epoch.poison();let _=std::panic::catch_unwind(AssertUnwindSafe(||info.body.poison_original()));}
fn retain(p:NonNull<Cookie>)->bool{let info=unsafe{value(p)};!info.epoch.is_faulted()&&info.refs.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|n.checked_add(1)).is_ok()}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(value:Box<T>)->T{*value}
fn release(p:NonNull<Cookie>){
 let info=unsafe{value(p)};if info.epoch.is_faulted(){return;}
 let Ok(before)=info.refs.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|n.checked_sub(1))else{poison(p);return;};if before!=1{return;}
 if !info.epoch.can_destroy(){poison(p);return;}
 // Real Cookie Box is freed before Body/Buffer/fee loans; no callback or native
 // context can still own this point, and no Weak/raw ownership getter exists.
 let mut info=unbox(unsafe{Box::from_raw(p.as_ptr())});let body=ManuallyDrop::new(unsafe{ManuallyDrop::take(&mut info.body)});let fee=ManuallyDrop::new(unsafe{ManuallyDrop::take(&mut info.fee)});drop(info);
 if let Err(panic)=std::panic::catch_unwind(AssertUnwindSafe(||drop(ManuallyDrop::into_inner(body)))){fee.poison_original();std::panic::resume_unwind(panic);}
 drop(ManuallyDrop::into_inner(fee));
}
fn signal_retired(p:NonNull<Cookie>)->Result<(),E>{
 let source=unsafe{value(p)}.signal.swap(ptr::null_mut(),Ordering::AcqRel);
 if source.is_null(){return Ok(());}
 // Atomic swap transfers one REAL retained native source reference. It keeps
 // the source valid even if close races this retirement on another thread.
 objc2::exception::catch(AssertUnwindSafe(||unsafe{CFRunLoopSourceSignal(source);CFRunLoopWakeUp(CFRunLoopGetMain());CFRelease(source);})).map_err(|_|E::Invariant)
}
fn wake(p:NonNull<Cookie>)->Result<(),E>{
 let info=unsafe{value(p)};let buffer=unsafe{info.buffer.as_ref()};let job=unsafe{&*buffer.job.get()};let job=std::str::from_utf8(&job[..buffer.job_len.load(Ordering::Acquire)]).map_err(|_|E::Invariant)?;
 let scope=unsafe{(&*buffer.scope.get()).as_ref()}.and_then(NativeOwnedResponseBody::reader_test_channel_scope).ok_or(E::Invariant)?;
 // Same existing watch only. The source may already have retired this Job;
 // its real lookup may then refuse the wake, never allocate another actor.
 scope.wake_existing_watch(job);Ok(())
}
fn callback(p:NonNull<Cookie>,observe_exit:bool,operation:impl FnOnce(GenerationToken)->Result<(),E>){
 if !retain(p){return;}
 let outcome=std::panic::catch_unwind(AssertUnwindSafe(||{
  let info=unsafe{value(p)};let token=unsafe{*info.context_token.get()}.ok_or(E::Invariant)?;
  info.epoch.enter_callback(token).map_err(error)?;
  operation(token)?;
  #[cfg(feature="native-reader-test-oracle")]
  if observe_exit {
    let buffer=unsafe{info.buffer.as_ref()};
    if let Some(scope)=unsafe{(&*buffer.scope.get()).as_ref()}.and_then(NativeOwnedResponseBody::reader_test_channel_scope){scope.observe_native_phase(crate::native_reader_test_channel_source::NativePhaseObservation::CallbackAccessEnding);}
  }
  #[cfg(not(feature="native-reader-test-oracle"))]
  let _=observe_exit;
  let retired=info.epoch.leave_callback(token).map_err(error)?;
  if retired{signal_retired(p)?;wake(p)?;}
  Ok::<(),E>(())
 }));
 if matches!(outcome,Ok(Ok(()))){
  // This may be the actual final Box/body free. Its destructor poisons the
  // detached real loan on panic; never dereference this pointer afterwards.
  let _=std::panic::catch_unwind(AssertUnwindSafe(||release(p)));
 }else{poison(p);}
}
unsafe extern "C" fn retain_context(raw:*const c_void)->*const c_void{
 let Some(p)=NonNull::new(raw.cast_mut().cast::<Cookie>())else{return ptr::null();};
 callback(p,false,|token|{unsafe{value(p)}.epoch.retain_context(token).map_err(error)?;if !retain(p){return Err(E::Invariant);}Ok(())});raw
}
unsafe extern "C" fn release_context(raw:*const c_void){let Some(p)=NonNull::new(raw.cast_mut().cast::<Cookie>())else{return;};callback(p,true,|token|{unsafe{value(p)}.epoch.release_context(token).map_err(error)?;release(p);Ok(())});}
unsafe extern "C" fn retire_characters(pointer:*mut c_void,raw:*mut c_void){let Some(p)=NonNull::new(raw.cast::<Cookie>())else{return;};callback(p,true,|token|{let info=unsafe{value(p)};let script=unsafe{&*info.buffer.as_ref().script.get()};if pointer as usize!=script.capacity_units().as_ptr() as usize{return Err(E::Invariant);}info.epoch.retire_characters(token).map_err(error)})}
struct StringRef {raw:Cf,cookie:NonNull<Cookie>,token:GenerationToken,_thread:PhantomData<Rc<()>>}
impl Drop for StringRef {
 fn drop(&mut self){if std::thread::panicking(){poison(self.cookie);return;}
  if objc2::exception::catch(AssertUnwindSafe(||unsafe{CFRelease(self.raw)})).is_err(){poison(self.cookie);return;}
  match std::panic::catch_unwind(AssertUnwindSafe(||{let retired=unsafe{value(self.cookie)}.epoch.release_rust_string(self.token).map_err(error)?;if retired{signal_retired(self.cookie)?;wake(self.cookie)?;}Ok::<(),E>(())})){
   Ok(Ok(()))=>{let _=std::panic::catch_unwind(AssertUnwindSafe(||release(self.cookie)));},
   _=>poison(self.cookie),
  }
 }
}
pub(crate) struct PreparedJobSlot {cookie:NonNull<Cookie>,callback:u32}
// SAFETY: BG writes only after the exclusive generation transition. Every WK/
// CFString constructor/evaluation is checked to run on UI; CF refs/atomics and
// known final destruction use the public thread-safe CF ownership functions.
unsafe impl Send for PreparedJobSlot {}
unsafe impl Sync for PreparedJobSlot {}
impl PreparedJobSlot {
 fn cookie_layout()->Layout{Layout::new::<Cookie>()}
 fn buffer_layout()->Layout{Layout::new::<Buffer>()}
 /// The exact ordered requests made on the same parent P, including both
 /// real erasure layers. Pure Layout/IPC data, never a Source or allowance.
 pub(crate) fn parent_preparation_requests<P:NativeResponsePayer>()->Result<[(Layout,usize);12],E>{
  let root_shell=NativeOwnedResponseBody::reservation_shell_layout::<P::Loan>();
  let [arc,body]=NativeOwnedResponseBody::construction_layouts::<Owner,Payer>()?;
  let child_shell=NativeOwnedResponseBody::reservation_shell_layout::<NativeResponseReservation>();
  Ok([(Self::cookie_layout(),0),(root_shell,0),(Self::buffer_layout(),READER_JOB_UNITS*2),(root_shell,0),
      (arc,0),(root_shell,0),(body,0),(root_shell,0),(Self::cookie_layout(),0),(root_shell,0),(child_shell,0),(root_shell,0)])
 }
 pub(crate) fn prepare(callback:u32,parent:&NativeOwnedResponseBody,reusable:bool)->Result<Self,E>{
  let temporary=parent.reserve_future(Self::cookie_layout(),0)?;
  #[cfg(feature="native-reader-test-oracle")]
  temporary.observe_constructor(crate::native_response::NativeConstructorObservation::NonHeapSpan{layout:Layout::new::<Cookie>()});
  let fee=parent.reserve_future(Self::buffer_layout(),READER_JOB_UNITS*2)?;
  #[cfg(feature="native-reader-test-oracle")]
  fee.observe_constructor(crate::native_response::NativeConstructorObservation::Begin{layout:Layout::new::<Buffer>()});
  let mut buffer=Box::<Buffer>::new_uninit();let raw=buffer.as_mut_ptr();
  unsafe{
   ReaderJobScript::initialize_at(ptr::addr_of_mut!((*raw).script).cast());
   ptr::addr_of_mut!((*raw).scope).write(UnsafeCell::new(None));ptr::addr_of_mut!((*raw).job).cast::<u8>().write_bytes(0,96);ptr::addr_of_mut!((*raw).job_len).write(AtomicUsize::new(0));
  }
  let mut buffer=unsafe{buffer.assume_init()};
  #[cfg(feature="native-reader-test-oracle")]
  fee.observe_constructor(crate::native_response::NativeConstructorObservation::Bind{pointer:std::ptr::from_ref(&*buffer) as usize,layout:Layout::new::<Buffer>()});
  let buffer_pointer=NonNull::from(&mut *buffer);
  let mut body=NativeOwnedResponseBody::new(Owner{buffer:Some(buffer),fee:ManuallyDrop::new(fee)},Payer(parent.clone())).map_err(|(error,_owner,_payer)|error)?;
  let fee=body.reserve_future(Self::cookie_layout(),0)?;body.seal_future_admission()?;
  #[cfg(feature="native-reader-test-oracle")]
  fee.observe_constructor(crate::native_response::NativeConstructorObservation::Begin{layout:Layout::new::<Cookie>()});
  let cookie=Box::new(Cookie{refs:AtomicUsize::new(1),epoch:SlotGeneration::new(reusable),signal:AtomicPtr::new(ptr::null_mut()),context_token:UnsafeCell::new(None),buffer:buffer_pointer,body:ManuallyDrop::new(body),fee:ManuallyDrop::new(fee)});
  let cookie=unsafe{NonNull::new_unchecked(Box::into_raw(cookie))};
  #[cfg(feature="native-reader-test-oracle")]
  unsafe{value(cookie)}.fee.observe_constructor(crate::native_response::NativeConstructorObservation::Bind{pointer:cookie.as_ptr() as usize,layout:Layout::new::<Cookie>()});
  drop(temporary);Ok(Self{cookie,callback})
 }
 pub(crate) fn bind_scope(&mut self,parent:NativeOwnedResponseBody)->Result<(),E>{let info=unsafe{value(self.cookie)};if !info.epoch.can_write(){return Err(E::Closed);}let slot=unsafe{&mut *info.buffer.as_ref().scope.get()};if slot.is_some(){return Err(E::Invariant);}*slot=Some(parent);Ok(())}
 pub(crate) fn bind_job(&self,job:&str)->Result<(),E>{if job.is_empty()||job.len()>96||!job.is_ascii(){return Err(E::Invariant);}let info=unsafe{value(self.cookie)};let buffer=unsafe{info.buffer.as_ref()};if !info.epoch.can_write()||buffer.job_len.load(Ordering::Acquire)!=0{return Err(E::Closed);}unsafe{(&mut *buffer.job.get())[..job.len()].copy_from_slice(job.as_bytes());}buffer.job_len.store(job.len(),Ordering::Release);Ok(())}
 /// Caller holds a real source reference while arming. Only an operational
 /// CFRetain is added; no new source/actor/queue or Rust allocation appears.
 pub(crate) unsafe fn arm_signal(&self,source:Cf)->Result<(),E>{
  if source.is_null(){return Err(E::Invariant);}
  let info=unsafe{value(self.cookie)};let retained=objc2::exception::catch(AssertUnwindSafe(||unsafe{CFRetain(source)})).map_err(|_|E::Invariant)?;
  if retained.is_null(){poison(self.cookie);return Err(E::Invariant);}
  if info.signal.compare_exchange(ptr::null_mut(),retained.cast_mut(),Ordering::AcqRel,Ordering::Acquire).is_err(){
   if objc2::exception::catch(AssertUnwindSafe(||unsafe{CFRelease(retained)})).is_err(){poison(self.cookie);return Err(E::Invariant);}
   return Err(E::Closed);
  }Ok(())
 }
 /// Mandatory close/End cut BEFORE parent CFSourceInvalidate. Even a retained
 /// native string may outlive its source; its late retirement then has no raw
 /// source handle and may only wake the actual still-existing Job watch.
 pub(crate) fn detach_signal(&self)->Result<(),E>{
  let source=unsafe{value(self.cookie)}.signal.swap(ptr::null_mut(),Ordering::AcqRel);
  if !source.is_null()&&objc2::exception::catch(AssertUnwindSafe(||unsafe{CFRelease(source)})).is_err(){poison(self.cookie);return Err(E::Invariant);}Ok(())
 }
 // SAFETY: the parent Info holds this private slot and its live Cookie reference throughout the immutable generation check.
 pub(crate) fn generation_observation(&self)->crate::native_reader_test_channel_source::ReaderGenerationObservation {unsafe{value(self.cookie)}.epoch.observation()}
 pub(crate) fn retired_or_unused(&self)->bool{unsafe{value(self.cookie)}.epoch.can_destroy()}
 pub(crate) fn available(&self)->bool{unsafe{value(self.cookie)}.epoch.can_write()}
 pub(crate) fn faulted(&self)->bool{unsafe{value(self.cookie)}.epoch.is_faulted()}
 pub(crate) fn fill(&self,index:usize,event:ReaderJobEvent<'_>)->Result<GenerationToken,E>{
  let info=unsafe{value(self.cookie)};let buffer=unsafe{info.buffer.as_ref()};let bound=unsafe{&*buffer.job.get()};let bound=std::str::from_utf8(&bound[..buffer.job_len.load(Ordering::Acquire)]).map_err(|_|E::Invariant)?;
  if bound.is_empty()||event.job_id()!=bound{return Err(E::Invariant);}
  let token=checked(self.cookie,info.epoch.begin_write())?;
  // Only now may the immutable old context token be replaced. Native contexts,
  // Rust StringRefs and all callbacks for the prior phase are already gone.
  let filled=unsafe{*info.context_token.get()=Some(token);let script=&mut *info.buffer.as_ref().script.get();script.reset_after_retired_generation();script.fill(self.callback,index,event)};
  if let Err(error)=filled{poison(self.cookie);return Err(error);}
  checked(self.cookie,info.epoch.publish(token))?;Ok(token)
 }
 pub(crate) fn fill_canonical(&self,index:usize,event:&crate::native_reader_test_job::ReaderCanonicalJobMetadata)->Result<GenerationToken,E>{
  let info=unsafe{value(self.cookie)};let buffer=unsafe{info.buffer.as_ref()};let bound=unsafe{&*buffer.job.get()};let bound=std::str::from_utf8(&bound[..buffer.job_len.load(Ordering::Acquire)]).map_err(|_|E::Invariant)?;
  if bound.is_empty()||event.job()?!=bound{return Err(E::Invariant);}
  let token=checked(self.cookie,info.epoch.begin_write())?;
  let filled=unsafe{*info.context_token.get()=Some(token);let script=&mut *info.buffer.as_ref().script.get();script.reset_after_retired_generation();script.fill_canonical(event,self.callback,index)};
  if let Err(error)=filled{poison(self.cookie);return Err(error);}checked(self.cookie,info.epoch.publish(token))?;Ok(token)
 }
 pub(crate) fn perform(&self,binding:&ReaderTestBinding,lease:&mut ReaderTestIndexLease,token:GenerationToken)->Result<(),E>{
  if MainThreadMarker::new().is_none(){return Err(E::Closed);}let info=unsafe{value(self.cookie)};let buffer=unsafe{info.buffer.as_ref()};
  let job=unsafe{&*buffer.job.get()};let job=std::str::from_utf8(&job[..buffer.job_len.load(Ordering::Acquire)]).map_err(|_|E::Invariant)?;
  let scope=unsafe{(&*buffer.scope.get()).as_ref()}.and_then(NativeOwnedResponseBody::reader_test_channel_scope).ok_or(E::Invariant)?;
  if !binding.live()||!scope.current_job(job){lease.refuse_before_eval().map_err(|_|E::Invariant)?;return Err(E::Closed);}
  checked(self.cookie,info.epoch.begin_native(token))?;
  let mut context=Context{version:0,info:self.cookie.as_ptr().cast(),retain:Some(retain_context),release:Some(release_context),description:None,allocate:None,reallocate:None,deallocate:Some(retire_characters),preferred:None};
  let made=objc2::exception::catch(AssertUnwindSafe(||unsafe{CFAllocatorCreate(kCFAllocatorSystemDefault,&mut context)}));
  let allocator=match made{Ok(value)if !value.is_null()=>value,_=>{poison(self.cookie);return Err(E::Invariant);}};
  if !retain(self.cookie){poison(self.cookie);return Err(E::Invariant);}checked(self.cookie,info.epoch.create_rust_string(token))?;
  let script=unsafe{&*buffer.script.get()};let units=script.units();
  let made=objc2::exception::catch(AssertUnwindSafe(||unsafe{CFStringCreateWithCharactersNoCopy(kCFAllocatorSystemDefault,units.as_ptr(),units.len() as isize,allocator)}));
  let raw=match made{Ok(raw)if !raw.is_null()&&unsafe{CFGetAllocator(raw)}==unsafe{kCFAllocatorSystemDefault}&&unsafe{CFStringGetCharactersPtr(raw)}==units.as_ptr()=>raw,_=>{poison(self.cookie);return Err(E::Invariant);}};
  checked(self.cookie,info.epoch.activate(token))?;
  let text=StringRef{raw,cookie:self.cookie,token,_thread:PhantomData};
  // Relinquish this phase's PRIVATE allocator reference immediately. Its real
  // native context lives exactly as long as native String aliases require it.
  if objc2::exception::catch(AssertUnwindSafe(||unsafe{CFRelease(allocator)})).is_err(){poison(self.cookie);std::mem::forget(text);return Err(E::Invariant);}
  if info.epoch.is_faulted()||!binding.live()||!scope.current_job(job){lease.refuse_before_eval().map_err(|_|E::Invariant)?;drop(text);return Err(E::Closed);}
  let commit=lease.commit_for_eval().map_err(|_|E::Invariant)?;
  unsafe{binding.evaluate_native_job_cf(raw)}?;commit.complete();drop(text);Ok(())
 }
}
impl Drop for PreparedJobSlot {
 fn drop(&mut self){
  if std::thread::panicking(){poison(self.cookie);return;}
  if self.detach_signal().is_err()||!retain(self.cookie){return;}
  // Real extra guard protects the pointer across releasing this outside ref.
  // Only the second release can physically free; do not touch after it.
  if std::panic::catch_unwind(AssertUnwindSafe(||release(self.cookie))).is_err(){poison(self.cookie);return;}
  let _=std::panic::catch_unwind(AssertUnwindSafe(||release(self.cookie)));
 }
}
