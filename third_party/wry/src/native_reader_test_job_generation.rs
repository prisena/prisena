//! Actual private cookie state used by the reusable native slot. These atomics
//! allocate no storage, create no payment and do not supply a native receipt.
use std::sync::atomic::{AtomicBool,AtomicU64,AtomicUsize,Ordering};
const SHIFT:u64=60;
const MAX_GENERATION:u64=(1<<SHIFT)-1;
const IDLE:u64=0;
const WRITING:u64=1;
const READY:u64=2;
const CREATING:u64=3;
const ACTIVE:u64=4;
const RETIRED:u64=5;
const UNKNOWN:u64=6;
const fn word(phase:u64,generation:u64)->u64{(phase<<SHIFT)|generation}
fn phase(value:u64)->u64{value>>SHIFT}
fn generation(value:u64)->u64{value&MAX_GENERATION}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) struct GenerationToken(u64);
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum GenerationError{Busy,Closed,Invariant}
pub(crate) struct SlotGeneration {
 state:AtomicU64,contexts:AtomicUsize,rust_strings:AtomicUsize,callbacks:AtomicUsize,
 characters_retired:AtomicU64,context_retired:AtomicU64,fault:AtomicBool,reusable:bool,
}
impl SlotGeneration {
 pub(crate) const fn new(reusable:bool)->Self{Self{state:AtomicU64::new(word(IDLE,0)),contexts:AtomicUsize::new(0),rust_strings:AtomicUsize::new(0),callbacks:AtomicUsize::new(0),characters_retired:AtomicU64::new(0),context_retired:AtomicU64::new(0),fault:AtomicBool::new(false),reusable}}
 fn fail<T>(&self)->Result<T,GenerationError>{self.fault.store(true,Ordering::Release);self.state.fetch_update(Ordering::AcqRel,Ordering::Acquire,|old|Some(word(UNKNOWN,generation(old)))).ok();Err(GenerationError::Invariant)}
 pub(crate) fn poison(&self){let _:Result<(),_>=self.fail();}
 pub(crate) fn is_faulted(&self)->bool{self.fault.load(Ordering::Acquire)}
 fn valid(&self,token:GenerationToken)->Result<u64,GenerationError>{let current=self.state.load(Ordering::Acquire);if self.is_faulted(){return Err(GenerationError::Closed);}if generation(current)!=token.0||token.0==0{return self.fail();}Ok(current)}
 pub(crate) fn can_write(&self)->bool{
  if self.is_faulted(){return false;}let value=self.state.load(Ordering::Acquire);
  (phase(value)==IDLE||(self.reusable&&phase(value)==RETIRED))&&self.contexts.load(Ordering::Acquire)==0&&self.rust_strings.load(Ordering::Acquire)==0&&self.callbacks.load(Ordering::Acquire)==0
 }
 pub(crate) fn begin_write(&self)->Result<GenerationToken,GenerationError>{
  if !self.can_write(){return Err(if self.is_faulted(){GenerationError::Closed}else{GenerationError::Busy});}
  let old=self.state.load(Ordering::Acquire);let old_generation=generation(old);
  if phase(old)==RETIRED&&(self.characters_retired.load(Ordering::Acquire)!=old_generation||self.context_retired.load(Ordering::Acquire)!=old_generation){return self.fail();}
  let Some(next)=old_generation.checked_add(1).filter(|n|*n<=MAX_GENERATION)else{return self.fail();};
  self.state.compare_exchange(old,word(WRITING,next),Ordering::AcqRel,Ordering::Acquire).map_err(|_|GenerationError::Busy)?;
  // Real contexts/OwnedCf aliases prevent the CAS precondition. A callback
  // racing this transition is unknown, never permission to overwrite bytes.
  if self.contexts.load(Ordering::Acquire)!=0||self.rust_strings.load(Ordering::Acquire)!=0||self.callbacks.load(Ordering::Acquire)!=0{return self.fail();}
  self.characters_retired.store(0,Ordering::Release);self.context_retired.store(0,Ordering::Release);
  Ok(GenerationToken(next))
 }
 pub(crate) fn publish(&self,token:GenerationToken)->Result<(),GenerationError>{self.valid(token)?;self.state.compare_exchange(word(WRITING,token.0),word(READY,token.0),Ordering::Release,Ordering::Acquire).map_err(|_|GenerationError::Invariant).or_else(|_|self.fail())?;Ok(())}
 pub(crate) fn begin_native(&self,token:GenerationToken)->Result<(),GenerationError>{self.valid(token)?;self.state.compare_exchange(word(READY,token.0),word(CREATING,token.0),Ordering::AcqRel,Ordering::Acquire).map_err(|_|GenerationError::Invariant).or_else(|_|self.fail())?;Ok(())}
 pub(crate) fn enter_callback(&self,token:GenerationToken)->Result<(),GenerationError>{
  let current=self.valid(token)?;if !matches!(phase(current),CREATING|ACTIVE){return self.fail();}
  if self.callbacks.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|n.checked_add(1)).is_err(){return self.fail();}
  self.valid(token)?;Ok(())
 }
 pub(crate) fn retain_context(&self,token:GenerationToken)->Result<(),GenerationError>{self.valid(token)?;if self.callbacks.load(Ordering::Acquire)==0{return self.fail();}self.contexts.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|n.checked_add(1)).map_err(|_|GenerationError::Invariant).or_else(|_|self.fail())?;Ok(())}
 pub(crate) fn release_context(&self,token:GenerationToken)->Result<(),GenerationError>{
  self.valid(token)?;if self.callbacks.load(Ordering::Acquire)==0{return self.fail();}
  let before=self.contexts.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|n.checked_sub(1)).map_err(|_|GenerationError::Invariant).or_else(|_|self.fail())?;
  if before==1{self.context_retired.store(token.0,Ordering::Release);}Ok(())
 }
 pub(crate) fn retire_characters(&self,token:GenerationToken)->Result<(),GenerationError>{
  self.valid(token)?;if self.callbacks.load(Ordering::Acquire)==0||self.contexts.load(Ordering::Acquire)==0{return self.fail();}
  if self.characters_retired.swap(token.0,Ordering::AcqRel)==token.0{return self.fail();}Ok(())
 }
 pub(crate) fn create_rust_string(&self,token:GenerationToken)->Result<(),GenerationError>{let current=self.valid(token)?;if phase(current)!=CREATING{return self.fail();}self.rust_strings.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|n.checked_add(1)).map_err(|_|GenerationError::Invariant).or_else(|_|self.fail())?;Ok(())}
 pub(crate) fn activate(&self,token:GenerationToken)->Result<(),GenerationError>{
  self.valid(token)?;if self.contexts.load(Ordering::Acquire)==0||self.rust_strings.load(Ordering::Acquire)==0||self.characters_retired.load(Ordering::Acquire)!=0{return self.fail();}
  self.state.compare_exchange(word(CREATING,token.0),word(ACTIVE,token.0),Ordering::Release,Ordering::Acquire).map_err(|_|GenerationError::Invariant).or_else(|_|self.fail())?;Ok(())
 }
 pub(crate) fn leave_callback(&self,token:GenerationToken)->Result<bool,GenerationError>{self.valid(token)?;self.callbacks.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|n.checked_sub(1)).map_err(|_|GenerationError::Invariant).or_else(|_|self.fail())?;self.try_retire(token)}
 /// Called only AFTER actual CFRelease of the Rust-owned CFString returned.
 pub(crate) fn release_rust_string(&self,token:GenerationToken)->Result<bool,GenerationError>{self.valid(token)?;self.rust_strings.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|n.checked_sub(1)).map_err(|_|GenerationError::Invariant).or_else(|_|self.fail())?;self.try_retire(token)}
 fn try_retire(&self,token:GenerationToken)->Result<bool,GenerationError>{
  let current=self.valid(token)?;
  if phase(current)!=ACTIVE{return Ok(false);}
  if self.contexts.load(Ordering::Acquire)!=0||self.rust_strings.load(Ordering::Acquire)!=0||self.callbacks.load(Ordering::Acquire)!=0||self.characters_retired.load(Ordering::Acquire)!=token.0||self.context_retired.load(Ordering::Acquire)!=token.0{return Ok(false);}
  Ok(self.state.compare_exchange(word(ACTIVE,token.0),word(RETIRED,token.0),Ordering::AcqRel,Ordering::Acquire).is_ok())
 }
 /// Read only; no refcount, source, callback, payment or generation mutation.
 pub(crate) fn observation(&self)->crate::native_reader_test_channel_source::ReaderGenerationObservation {
  use crate::native_reader_test_channel_source::ReaderGenerationObservation as O;
  let value=self.state.load(Ordering::Acquire);
  if self.is_faulted() || self.contexts.load(Ordering::Acquire)!=0 || self.rust_strings.load(Ordering::Acquire)!=0 || self.callbacks.load(Ordering::Acquire)!=0 { return O::Unavailable; }
  match phase(value) {
   IDLE if generation(value)==0 => O::Unused,
   RETIRED if self.characters_retired.load(Ordering::Acquire)==generation(value)
       && self.context_retired.load(Ordering::Acquire)==generation(value) => O::Retired,
   _ => O::Unavailable,
  }
 }
 pub(crate) fn can_destroy(&self)->bool{let value=self.state.load(Ordering::Acquire);!self.is_faulted()&&matches!(phase(value),IDLE|READY|RETIRED)&&self.contexts.load(Ordering::Acquire)==0&&self.rust_strings.load(Ordering::Acquire)==0&&self.callbacks.load(Ordering::Acquire)==0}
}
#[cfg(test)]
mod tests{
 use super::*;
 fn active(slot:&SlotGeneration)->GenerationToken{let token=slot.begin_write().unwrap();slot.publish(token).unwrap();slot.begin_native(token).unwrap();slot.enter_callback(token).unwrap();slot.retain_context(token).unwrap();assert!(!slot.leave_callback(token).unwrap());slot.create_rust_string(token).unwrap();slot.activate(token).unwrap();token}
 #[test]
 fn one_shot_evidence_waits_for_all_real_generation_receipts_without_enabling_reuse(){
  let slot=SlotGeneration::new(false);assert!(slot.can_destroy());
  let token=active(&slot);assert!(!slot.can_destroy());
  slot.enter_callback(token).unwrap();slot.retire_characters(token).unwrap();
  slot.release_context(token).unwrap();assert!(!slot.leave_callback(token).unwrap());
  assert!(!slot.can_destroy());assert!(slot.release_rust_string(token).unwrap());
  assert!(slot.can_destroy());assert!(!slot.can_write());
  assert_eq!(slot.begin_write(),Err(GenerationError::Busy));
 }
 #[test]
 fn actual_slot_requires_characters_context_and_rust_aliases_of_the_same_generation(){
  let slot=SlotGeneration::new(true);let one=active(&slot);assert!(!slot.can_write());assert_eq!(slot.begin_write(),Err(GenerationError::Busy));
  slot.enter_callback(one).unwrap();slot.retire_characters(one).unwrap();assert!(!slot.leave_callback(one).unwrap());assert!(!slot.can_write());
  slot.enter_callback(one).unwrap();slot.release_context(one).unwrap();assert!(!slot.leave_callback(one).unwrap());assert!(!slot.can_write(),"Rust OwnedCf still alive");
  assert!(slot.release_rust_string(one).unwrap());assert!(slot.can_write());let two=slot.begin_write().unwrap();assert_ne!(one,two);
  assert_eq!(slot.enter_callback(one),Err(GenerationError::Invariant));assert!(slot.is_faulted());assert!(!slot.can_write());
 }
 #[test]
 fn deallocator_or_context_alone_cannot_open_the_next_generation(){let slot=SlotGeneration::new(true);let token=active(&slot);assert!(!slot.release_rust_string(token).unwrap());slot.enter_callback(token).unwrap();slot.retire_characters(token).unwrap();assert!(!slot.leave_callback(token).unwrap());assert!(!slot.can_write());slot.enter_callback(token).unwrap();slot.release_context(token).unwrap();assert!(slot.leave_callback(token).unwrap());assert!(slot.can_write());}
 #[test]
 fn one_shot_terminal_never_reissues_even_after_true_retirement(){let slot=SlotGeneration::new(false);let token=active(&slot);slot.enter_callback(token).unwrap();slot.retire_characters(token).unwrap();slot.release_context(token).unwrap();assert!(!slot.leave_callback(token).unwrap());assert!(slot.release_rust_string(token).unwrap());assert!(!slot.can_write());assert!(slot.can_destroy());}
 #[test]
 fn generation_exhaustion_is_unknown_not_an_aba_reset(){let slot=SlotGeneration::new(true);slot.state.store(word(RETIRED,MAX_GENERATION),Ordering::SeqCst);slot.characters_retired.store(MAX_GENERATION,Ordering::SeqCst);slot.context_retired.store(MAX_GENERATION,Ordering::SeqCst);assert_eq!(slot.begin_write(),Err(GenerationError::Invariant));assert!(slot.is_faulted());assert!(!slot.can_destroy());}
 #[test]
 fn explicit_unknown_closes_reuse_and_physical_destroy(){let slot=SlotGeneration::new(true);assert!(slot.can_destroy());slot.poison();assert!(slot.is_faulted());assert!(!slot.can_write());assert!(!slot.can_destroy());assert_eq!(slot.begin_write(),Err(GenerationError::Closed));}

 #[test]
 fn descriptive_generation_state_distinguishes_unused_queued_active_and_real_retirement(){
  use crate::native_reader_test_channel_source::ReaderGenerationObservation as O;
  let slot=SlotGeneration::new(false);assert_eq!(slot.observation(),O::Unused);
  let token=slot.begin_write().unwrap();slot.publish(token).unwrap();
  assert!(slot.can_destroy());assert_eq!(slot.observation(),O::Unavailable,"READY is not a native retirement fact");
  slot.begin_native(token).unwrap();slot.enter_callback(token).unwrap();slot.retain_context(token).unwrap();
  assert!(!slot.leave_callback(token).unwrap());slot.create_rust_string(token).unwrap();slot.activate(token).unwrap();
  slot.enter_callback(token).unwrap();slot.retire_characters(token).unwrap();slot.release_context(token).unwrap();
  assert_eq!(slot.observation(),O::Unavailable,"actual callback access still live");
  assert!(!slot.leave_callback(token).unwrap());assert_eq!(slot.observation(),O::Unavailable,"real Rust CF alias remains");
  assert!(slot.release_rust_string(token).unwrap());assert_eq!(slot.observation(),O::Retired);
  slot.poison();assert_eq!(slot.observation(),O::Unavailable);
 }

}
