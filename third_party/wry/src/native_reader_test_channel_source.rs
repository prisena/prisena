//! Original-paid native Channel Submitted/End source; other event slots attach
//! through the same source separately. No generic Native/evidence/JS evaluator.
use crate::native_reader_test::ReaderTestBinding;
pub use crate::native_reader_test::{
  PreparedSameSourceReached, ReaderTestMetadata, ReaderTestMetadataOwner, ReaderTestPhase,
};
use crate::native_reader_test_channel::{ReaderTestChannelCounter, ReaderTestIndexLease};
use crate::native_reader_test_control::PreparedControl;
use crate::native_reader_test_job::ReaderJobEvent;
use crate::native_reader_test_job_generation::GenerationToken;
use crate::native_reader_test_job_slot::PreparedJobSlot;
use crate::native_response::{
  NativeOwnedResponseBody, NativeResponseError as E, NativeResponseOwner, NativeResponsePayer,
  NativeResponseReservation,
};
use objc2::MainThreadMarker;
use std::{
  alloc::Layout,
  any::Any,
  cell::UnsafeCell,
  ffi::c_void,
  mem::ManuallyDrop,
  panic::AssertUnwindSafe,
  ptr::{self, NonNull},
  sync::{
    Arc,
    atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering},
  },
};
type Cf = *const c_void;
#[repr(C)]
struct Context {
  version: isize,
  info: *mut c_void,
  retain: Option<unsafe extern "C" fn(*const c_void) -> *const c_void>,
  release: Option<unsafe extern "C" fn(*const c_void)>,
  description: Option<unsafe extern "C" fn(*const c_void) -> Cf>,
  equal: Option<unsafe extern "C" fn(*const c_void, *const c_void) -> u8>,
  hash: Option<unsafe extern "C" fn(*const c_void) -> usize>,
  schedule: Option<unsafe extern "C" fn(*mut c_void, Cf, Cf)>,
  cancel: Option<unsafe extern "C" fn(*mut c_void, Cf, Cf)>,
  perform: Option<unsafe extern "C" fn(*mut c_void)>,
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C-unwind" {
  static kCFAllocatorSystemDefault: Cf;
  static kCFRunLoopCommonModes: Cf;
  fn CFRunLoopGetMain() -> Cf;
  fn CFRunLoopSourceCreate(allocator: Cf, order: isize, context: *mut Context) -> Cf;
  fn CFRunLoopAddSource(loop_: Cf, source: Cf, mode: Cf);
  fn CFRunLoopSourceSignal(source: Cf);
  fn CFRunLoopSourceInvalidate(source: Cf);
  fn CFRunLoopWakeUp(loop_: Cf);
  fn CFRelease(value: Cf);
  fn CFRetain(value: Cf) -> Cf;
}
const PREPARED: usize = 0;
const WRITING: usize = 1;
const SUBMITTED: usize = 2;
const PERFORMED: usize = 3;
const REFUSED: usize = 4;
/// Implementation uses actual Window/Job/source lookup and the same original
/// task reference; this is not a Source/Ready or financial constructor.
/// Test-feature-only lifecycle observation, never a source/currency signal.
#[cfg(feature = "native-reader-test-oracle")]
#[derive(Clone, Copy)]
pub enum NativePhaseObservation {
  /// UI really reached the terminal branch while prior progress was held.
  TerminalBlocked,
  /// Every slot source lease was detached before parent SourceInvalidate.
  CloseDetached,
  /// A real native deallocator/context callback still holds its access guard.
  CallbackAccessEnding,
}
/// Actual registered Window/Job/original scope; no method creates currency or Source.
/// Descriptive same-original cleanup state. Only the Host's actual native
/// Released receipt may make the App return Confirmed; this enum is not proof.
#[derive(Clone, Copy)]
pub enum ReaderWithheldAckCleanup {
  Pending,
  Confirmed { /// Actual success observed before lifecycle release, not an assumed cancellation.
    succeeded_observed:bool, /// Actual authenticated Release request sequence.
    request:[u8;8],
    /// Complete actual original sample, including still-live native debt.
    original: ReaderOriginalAccountSnapshot },
  Unknown,
}
/// Complete actual original Live dimensions in Rust DTO order; descriptive only.
#[derive(Clone, Copy)]
pub struct ReaderOriginalAccountSnapshot {
  /// bytes, kerberos, IPC, retained, NN, DN, queues, tasks, readers, dirs, entries, cursors.
  pub live: [[u8; 8]; 12],
  /// Actual closed admission bit.
  pub admission_closed: bool,
  /// Actual original fault bit.
  pub accounting_fault: bool,
}
/// Native generation observation; never physical slot destruction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReaderGenerationObservation {
  /// No native generation was issued.
  Unused,
  /// Exact native generation passed all actual retirement checks.
  Retired,
  /// No matching native generation retirement observation is available.
  Unavailable,
}
/// Actual Source branch's fixed simultaneous working, paid before Submit.
pub(crate) struct CleanupSourceWorking {
  pub(crate) cleanup: ReaderWithheldAckCleanup,
  pub(crate) generations: [ReaderGenerationObservation; 3],
}
/// Pure fixed formatter and concrete simultaneous working quantities.
pub use crate::native_reader_test_promise::{ReaderWithheldAckRejectionView, READER_CLEANUP_REPLY_UNITS,
  write_reader_cleanup_rejection};
pub trait ReaderTestChannelScope: Send + Sync + 'static {
  /// Test-only independent observer. No product callback, queue or owned field
  /// is introduced; fixtures may pause/panic here to exercise guarded races.
  #[cfg(feature = "native-reader-test-oracle")]
  fn observe_native_phase(&self, _phase: NativePhaseObservation) {}

  /// Exact concrete App mapper working; selected only for the explicit fault.
  fn cleanup_caller_working_layout(&self) -> Option<Layout> { None }
  fn release_caller_working_layout(&self) -> Option<Layout> {
    None
  }
  /// Enabled only by the actual armed App input. No Job or Source is minted.
  fn evidence_enabled(&self) -> bool { false }
  /// Explicit compiled App/native input test mode only. Ordinary sources false.
  fn withhold_dispatch_ack(&self)->bool{false}
  /// Called only immediately after genuine Submitted native evaluation/commit.
  fn post_submitted_withheld_ack_cut(&self,_job:&str)->Result<(),E>{Err(E::Closed)}
  /// Actual evidence and terminal native generations have really retired.
  fn withheld_ack_terminal_retired(&self,_job:&str)->Result<(),E>{Err(E::Closed)}
  /// Actual same-original cleanup facts; never infer from queue/timeout/EOF.
  fn withheld_ack_cleanup(&self,_job:&str)->ReaderWithheldAckCleanup{ReaderWithheldAckCleanup::Unknown}

  /// Fill already-prepaid staging from the original Controller's POD only.
  /// No allocation, new payer, task, watch or evaluation may occur here.
  fn pump_evidence(&self) -> Result<(), E> { Ok(()) }
  fn current_job(&self, job: &str) -> bool;
  fn wake_existing_watch(&self, job: &str);
  /// Same UI Source only, after its existing event slot is exclusively held.
  /// Return the actual affine event's immutable prepaid body, or no event.
  /// The callback must not evaluate, queue, spawn or retain a source alias.
  fn reached_pending(&self) -> bool {
    false
  }
  fn prepare_reached(
    &self,
    _job: &str,
    _callback: u32,
    _index: usize,
  ) -> Result<Option<crate::native_reader_test::PreparedSameSourceReached>, E> {
    Ok(None)
  }
  /// Mandatory all-known-End cut for any native producer's operational
  /// source reference. No callback is a payment/retirement certificate.
  fn metadata_close_requested(&self) -> bool {
    false
  }
  fn close_metadata_source(&self) {}
  /// Only the real Source Channel End branch invokes this after releasing
  /// its binding and marking finished. Not a Worker ACK/snapshot or credit
  /// for any still-live native/data/transport finalizer.
  fn channel_end_performed(&self) {}
  fn as_any(&self) -> &dyn Any;
}
struct ScopeOwner<C>(C);
impl<C: ReaderTestChannelScope> NativeResponseOwner for ScopeOwner<C> {
  fn borrow_bytes(&self) -> &[u8] {
    &[]
  }
  fn reader_test_channel_scope(&self) -> Option<&dyn ReaderTestChannelScope> {
    Some(&self.0)
  }
}
/// All preparation happens before touching the old Channel's native fields.
/// No old counter alias is retained until its full original loan is acquired.
pub struct ReaderTestChannelPlan {
  funding: NativeOwnedResponseBody,
  captures: [Option<NativeResponseReservation>; 5],
  counter_fee: NativeResponseReservation,
  submitted: PreparedControl,
  promise: Option<PreparedControl>,
  end: PreparedControl,
  progress: PreparedJobSlot,
  terminal: PreparedJobSlot,
  evidence: Option<PreparedJobSlot>,
  release: Option<PreparedControl>,
  release_work: [Option<NativeResponseReservation>; 2],
  fee: NativeResponseReservation,
  callback: u32,
  input_callbacks: Option<(u32, u32, u32)>,
}
struct Info {
  refs: AtomicUsize,
  fault: AtomicBool,
  phase: AtomicUsize,
  end_requested: AtomicBool,
  finished: AtomicBool,
  source: AtomicPtr<c_void>,
  job: UnsafeCell<[u8; 96]>,
  job_len: AtomicUsize,
  binding: UnsafeCell<Option<ReaderTestBinding>>,
  submitted: UnsafeCell<Option<PreparedControl>>,
  promise: UnsafeCell<Option<PreparedControl>>,
  promise_outcome: AtomicUsize,
  input_callbacks: Option<(u32, u32, u32)>,
  end: UnsafeCell<Option<PreparedControl>>,
  progress: UnsafeCell<Option<PreparedJobSlot>>,
  terminal: UnsafeCell<Option<PreparedJobSlot>>,
  evidence: UnsafeCell<Option<PreparedJobSlot>>,
  evidence_offered: AtomicBool,
  evidence_performed: AtomicBool,
  release: UnsafeCell<Option<PreparedControl>>,
  release_work: [Option<NativeResponseReservation>; 2],
  release_taken: AtomicBool,
  event_state: AtomicUsize,
  event_token: UnsafeCell<Option<GenerationToken>>,
  reached: UnsafeCell<Option<crate::native_reader_test::PreparedSameSourceReached>>,
  terminal_started: AtomicBool,
  terminal_performed: AtomicBool,
  counter: UnsafeCell<Option<Arc<ReaderTestChannelCounter>>>,
  pause: UnsafeCell<Option<ReaderTestIndexLease>>,
  counter_fee: ManuallyDrop<NativeResponseReservation>,
  captures: ManuallyDrop<[Option<NativeResponseReservation>; 5]>,
  funding: ManuallyDrop<NativeOwnedResponseBody>,
  fee: ManuallyDrop<NativeResponseReservation>,
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(v: Box<T>) -> T {
  *v
}
unsafe fn value<'a>(p: NonNull<Info>) -> &'a Info {
  unsafe { p.as_ref() }
}
fn poison(p: NonNull<Info>) {
  let v = unsafe { value(p) };
  v.fault.store(true, Ordering::Release);
  let _ = std::panic::catch_unwind(AssertUnwindSafe(|| v.funding.poison_original()));
}
fn retain_info(p: NonNull<Info>) -> bool {
  let v = unsafe { value(p) };
  !v.fault.load(Ordering::Acquire)
    && v
      .refs
      .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1))
      .is_ok()
}
fn release_info(p: NonNull<Info>) {
  let v = unsafe { value(p) };
  if v.fault.load(Ordering::Acquire) {
    return;
  }
  let Ok(before) = v
    .refs
    .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
  else {
    poison(p);
    return;
  };
  if before != 1 {
    return;
  }
  if !v.finished.load(Ordering::Acquire) || unsafe { (&*v.binding.get()).is_some() } {
    poison(p);
    return;
  }
  let mut v = unbox(unsafe { Box::from_raw(p.as_ptr()) });
  let fee = ManuallyDrop::new(unsafe { ManuallyDrop::take(&mut v.fee) });
  let funding = ManuallyDrop::new(unsafe { ManuallyDrop::take(&mut v.funding) });
  let captures = ManuallyDrop::new(unsafe { ManuallyDrop::take(&mut v.captures) });
  let counter_fee = ManuallyDrop::new(unsafe { ManuallyDrop::take(&mut v.counter_fee) });
  // End already consumed the final real counter owner before evaluating its
  // prepaid script. Any survivor is unknown custody, never early credit.
  if v.counter.get_mut().is_some() || v.pause.get_mut().is_some() {
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| funding.poison_original()));
    std::mem::forget(v);
    return;
  }
  let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
    drop(unsafe { (&mut *v.submitted.get()).take() });
    drop(unsafe { (&mut *v.promise.get()).take() });
    drop(unsafe { (&mut *v.end.get()).take() });
    drop(unsafe { (&mut *v.evidence.get()).take() });
    drop(unsafe { (&mut *v.reached.get()).take() });
    drop(unsafe { (&mut *v.release.get()).take() });
    drop(v);
  }));
  if let Err(panic) = result {
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| funding.poison_original()));
    std::panic::resume_unwind(panic);
  }
  drop(ManuallyDrop::into_inner(counter_fee));
  drop(ManuallyDrop::into_inner(captures));
  drop(ManuallyDrop::into_inner(funding));
  drop(ManuallyDrop::into_inner(fee));
}
unsafe extern "C" fn retain(raw: *const c_void) -> *const c_void {
  if let Some(p) = NonNull::new(raw.cast_mut().cast::<Info>()) {
    if !retain_info(p) {
      poison(p);
    }
  }
  raw
}
unsafe extern "C" fn release(raw: *const c_void) {
  let Some(p) = NonNull::new(raw.cast_mut().cast::<Info>()) else {
    return;
  };
  if !retain_info(p) {
    return;
  }
  if std::panic::catch_unwind(AssertUnwindSafe(|| release_info(p))).is_err() {
    poison(p);
    return;
  }
  let _ = std::panic::catch_unwind(AssertUnwindSafe(|| release_info(p)));
}
fn perform_inner(p: NonNull<Info>) -> Result<(), E> {
  if MainThreadMarker::new().is_none() {
    return Err(E::Invariant);
  }
  let v = unsafe { value(p) };
  if v
    .funding
    .reader_test_channel_scope()
    .ok_or(E::Invariant)?
    .metadata_close_requested()
  {
    // True independent WB/record fence signalled this same source. Do not
    // wait for last Channel Drop to begin breaking the operational cycle.
    v.funding
      .reader_test_channel_scope()
      .ok_or(E::Invariant)?
      .close_metadata_source();
  }
  let binding = unsafe { (&mut *v.binding.get()).as_mut() }.ok_or(E::Invariant)?;
  let withhold_ack=v.funding.reader_test_channel_scope().ok_or(E::Invariant)?.withhold_dispatch_ack();
  // This Promise has independent original-paid immutable storage and no
  // Channel index. Only real ACK selects success; refusal carries no Job.
  if !(withhold_ack&&v.phase.load(Ordering::Acquire)==SUBMITTED&&v.promise_outcome.load(Ordering::Acquire)==1) {
  if matches!(v.phase.load(Ordering::Acquire), SUBMITTED | REFUSED) {
    let outcome = v.promise_outcome.load(Ordering::Acquire);
    if matches!(outcome, 1 | 2) {
      let scope = v.funding.reader_test_channel_scope().ok_or(E::Invariant)?;
      let job = if outcome == 1 {
        let bytes = unsafe { &*v.job.get() };
        Some(
          std::str::from_utf8(&bytes[..v.job_len.load(Ordering::Acquire)])
            .map_err(|_| E::Invariant)?,
        )
      } else {
        None
      };
      if binding.live() && job.is_none_or(|job| scope.current_job(job)) {
        let reply = unsafe { (&mut *v.promise.get()).as_mut() }.ok_or(E::Invariant)?;
        let text = reply.create_reply_on_ui(job)?;
        binding.evaluate_control(&text)?;
        drop(text);
      }
      // Remove the source alias only. WebKit/CF aliases keep their real
      // separately paid body/UTF16 after Info or native Channel is gone.
      drop(unsafe { (&mut *v.promise.get()).take() });
      v.promise_outcome.store(3, Ordering::Release);
    }
  }
  }
  if v.phase.load(Ordering::Acquire) == SUBMITTED {
    // Test-only reentrancy guard while the real Submitted callback runs.
    // Normal Promise-before-Submitted sequencing above remains unchanged.
    if withhold_ack {
      v.promise_outcome.compare_exchange(1,4,Ordering::AcqRel,Ordering::Acquire).map_err(|_|E::Invariant)?;
      v.phase.store(WRITING,Ordering::Release);
    }
    let bytes = unsafe { &*v.job.get() };
    let job =
      std::str::from_utf8(&bytes[..v.job_len.load(Ordering::Acquire)]).map_err(|_| E::Invariant)?;
    let scope = v.funding.reader_test_channel_scope().ok_or(E::Invariant)?;
    let performed = if !binding.live() || !scope.current_job(job) {
      unsafe { (&mut *v.pause.get()).as_mut() }
        .ok_or(E::Invariant)?
        .refuse_before_eval()
        .map_err(|_| E::Invariant)?;
      v.phase.store(REFUSED, Ordering::Release);
      false
    } else {
      // The actual lease froze this original counter only after complete
      // payment during commit; UI must never pause a second alias/event.
      let index = unsafe { (&mut *v.pause.get()).as_mut() }.ok_or(E::Invariant)?;
      let text = unsafe { (&mut *v.submitted.get()).as_mut() }
        .ok_or(E::Invariant)?
        .create_on_ui(index.index(), Some(job))?;
      let performed = if !scope.current_job(job) || !binding.live() {
        index.refuse_before_eval().map_err(|_| E::Invariant)?;
        v.phase.store(REFUSED, Ordering::Release);
        false
      } else {
        let commit = index.commit_for_eval().map_err(|_| E::Invariant)?;
        binding.evaluate_control(&text)?;
        commit.complete();
        true
      };
      drop(text);
      performed
    };
    // Each phase has its own immutable body. Removing this source reference does
    // not free/overwrite any CF/WebKit retained alias or manufacture its fee.
    drop(unsafe { (&mut *v.submitted.get()).take() });
    // Return the Submitted lease before publishing PERFORMED. The next
    // producer can immediately install its own lease in this same slot.
    drop(unsafe { (&mut *v.pause.get()).take() });
    if performed {
      v.phase.store(PERFORMED, Ordering::Release);
      if withhold_ack {
        // The actual Submitted was performed before this test-only cut.
        scope.post_submitted_withheld_ack_cut(job)?;
      }
    }
    scope.wake_existing_watch(job);
  }
  if v.phase.load(Ordering::Acquire) == PERFORMED
    && !v.end_requested.load(Ordering::Acquire)
    && !v.terminal_started.load(Ordering::Acquire) {
    v.funding.reader_test_channel_scope().ok_or(E::Invariant)?.pump_evidence()?;
  }
  // Existing one event/pause slot is acquired BEFORE Core can remove the
  // affine guard from its actual Controller. Busy leaves the fact there.
  if v.phase.load(Ordering::Acquire) == PERFORMED
    && v
      .funding
      .reader_test_channel_scope()
      .ok_or(E::Invariant)?
      .reached_pending()
    && !v.end_requested.load(Ordering::Acquire)
    && !v.terminal_started.load(Ordering::Acquire)
    && v
      .event_state
      .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
      .is_ok()
  {
    let scope = v.funding.reader_test_channel_scope().ok_or(E::Invariant)?;
    let bytes = unsafe { &*v.job.get() };
    let job =
      std::str::from_utf8(&bytes[..v.job_len.load(Ordering::Acquire)]).map_err(|_| E::Invariant)?;
    let counter = unsafe { (&*v.counter.get()).as_ref() }.ok_or(E::Invariant)?;
    let mut lease = match unsafe { counter.pause_native() } {
      Ok(lease) => lease,
      Err(crate::native_reader_test_channel::ReaderTestCounterError::Closed) => {
        // Known counter backpressure. Neither request flag nor the
        // Controller's affine fact was touched. The existing native
        // last-alias callback signals this SAME source to retry.
        v.event_state.store(0, Ordering::Release);
        return Ok(());
      }
      Err(crate::native_reader_test_channel::ReaderTestCounterError::Capacity) => {
        return Err(E::Capacity);
      }
      Err(crate::native_reader_test_channel::ReaderTestCounterError::Invariant) => {
        return Err(E::Invariant);
      }
    };
    if !binding.live() || !scope.current_job(job) {
      lease.refuse_before_eval().map_err(|_| E::Invariant)?;
      drop(lease);
      v.event_state.store(0, Ordering::Release);
    } else {
      match scope.prepare_reached(job, binding.channel_callback_id(), lease.index()) {
        Ok(Some(reached)) => {
          if reached.job()? != job {
            return Err(E::Invariant);
          }
          unsafe {
            *v.reached.get() = Some(reached);
            *v.pause.get() = Some(lease);
          }
          v.event_state.store(4, Ordering::Release);
        }
        Ok(None) => {
          lease.refuse_before_eval().map_err(|_| E::Invariant)?;
          drop(lease);
          v.event_state.store(0, Ordering::Release);
        }
        Err(error) => return Err(error), // actual callback custody is unknown: outer perform poisons whole source
      }
    }
  }
  if v.event_state.load(Ordering::Acquire) == 4 {
    let scope = v.funding.reader_test_channel_scope().ok_or(E::Invariant)?;
    let bytes = unsafe { &*v.job.get() };
    let job =
      std::str::from_utf8(&bytes[..v.job_len.load(Ordering::Acquire)]).map_err(|_| E::Invariant)?;
    let lease = unsafe { (&mut *v.pause.get()).as_mut() }.ok_or(E::Invariant)?;
    if !binding.live() || !scope.current_job(job) {
      lease.refuse_before_eval().map_err(|_| E::Invariant)?;
    } else {
      match unsafe { (&*v.reached.get()).as_ref() }
        .ok_or(E::Invariant)?
        .perform(binding, lease)
      {
        Ok(()) | Err(E::Closed) => {}
        Err(error) => return Err(error),
      }
    }
    // Remove only this Source alias IMMEDIATELY. CF/WebKit aliases retain
    // the sealed immutable body and real affine guard until last real free.
    drop(unsafe { (&mut *v.reached.get()).take() });
    drop(unsafe { (&mut *v.pause.get()).take() });
    v.event_state.store(0, Ordering::Release);
    scope.wake_existing_watch(job);
  }
  let event_state = v.event_state.load(Ordering::Acquire);
  if matches!(event_state, 2 | 3 | 5) {
    let scope = v.funding.reader_test_channel_scope().ok_or(E::Invariant)?;
    let bytes = unsafe { &*v.job.get() };
    let job =
      std::str::from_utf8(&bytes[..v.job_len.load(Ordering::Acquire)]).map_err(|_| E::Invariant)?;
    let closing = v.end_requested.load(Ordering::Acquire);
    if closing && (!binding.live() || !scope.current_job(job)) {
      // Known recipient/source close cancels unissued metadata, never a
      // fake terminal event/Job identity. Existing native aliases retain
      // their independent original-paid buffers until true last free.
      if let Some(lease) = unsafe { (&mut *v.pause.get()).as_mut() } {
        lease.refuse_before_eval().map_err(|_| E::Invariant)?;
      }
    } else {
      if event_state == 3
        && (!unsafe { (&*v.progress.get()).as_ref() }
          .ok_or(E::Invariant)?.available()
          || unsafe { (&*v.evidence.get()).as_ref() }.is_some_and(|slot|
              !v.evidence_performed.load(Ordering::Acquire)||!slot.retired_or_unused()))
      {
        #[cfg(feature = "native-reader-test-oracle")]
        scope.observe_native_phase(NativePhaseObservation::TerminalBlocked);
        return Ok(());
      }
      let slot = if event_state == 2 {
        unsafe { (&*v.progress.get()).as_ref() }
      } else if event_state == 5 {
        unsafe { (&*v.evidence.get()).as_ref() }
      } else {
        unsafe { (&*v.terminal.get()).as_ref() }
      }
      .ok_or(E::Invariant)?;
      let token = unsafe { *v.event_token.get() }.ok_or(E::Invariant)?;
      let lease = unsafe { (&mut *v.pause.get()).as_mut() }.ok_or(E::Invariant)?;
      match slot.perform(binding, lease, token) {
        Ok(()) => {
          if event_state == 3 { v.terminal_performed.store(true, Ordering::Release); }
          if event_state == 5 { v.evidence_performed.store(true, Ordering::Release); }
        }
        Err(E::Closed) if !slot.faulted() => {}
        Err(error) => return Err(error),
      }
    }
    drop(unsafe { (&mut *v.pause.get()).take() });
    unsafe {
      *v.event_token.get() = None;
    }
    v.event_state.store(0, Ordering::Release);
    scope.wake_existing_watch(job);
    // A real reached fact may have signalled while this SAME slot still
    // contained progress. That signal was consumed by this perform, so
    // the actual 2/3 -> 0 transition must rearm the SAME source once.
    // This is event-driven capacity return, not a polling/retry task.
    if scope.reached_pending()
      && !v.end_requested.load(Ordering::Acquire)
      && !v.terminal_started.load(Ordering::Acquire)
      && v.event_state.load(Ordering::Acquire) == 0
    {
      unsafe {
        CFRunLoopSourceSignal(v.source.load(Ordering::Acquire));
        CFRunLoopWakeUp(CFRunLoopGetMain());
      }
    }
  }
  if withhold_ack&&v.promise_outcome.load(Ordering::Acquire)==4 {
    let scope=v.funding.reader_test_channel_scope().ok_or(E::Invariant)?;
    let bytes=unsafe{&*v.job.get()};
    let job=std::str::from_utf8(&bytes[..v.job_len.load(Ordering::Acquire)]).map_err(|_|E::Invariant)?;
    let before_submitted_refused=v.phase.load(Ordering::Acquire)==REFUSED;
    let closed=!binding.live()||scope.metadata_close_requested()||before_submitted_refused;
    if closed {
      // Known lost recipient cannot receive a reply. Existing source close
      // cancels the same original; Core still confirms release or retains debt.
      scope.close_metadata_source();
      if binding.live(){
        // Real Host acceptance may exist, but no frontend Submitted does.
        // This is generic unavailability, never the unique fault-point proof.
        let text=unsafe{(&mut *v.promise.get()).as_mut()}.ok_or(E::Invariant)?.create_reply_on_ui(None)?;
        binding.evaluate_control(&text)?;drop(text);
      }
      drop(unsafe{(&mut *v.promise.get()).take()});v.promise_outcome.store(3,Ordering::Release);
    }else{
      let retired=v.terminal_performed.load(Ordering::Acquire)
        &&unsafe{(&*v.progress.get()).as_ref()}.is_some_and(PreparedJobSlot::retired_or_unused)
        &&unsafe{(&*v.evidence.get()).as_ref()}.is_some_and(PreparedJobSlot::retired_or_unused)
        &&unsafe{(&*v.terminal.get()).as_ref()}.is_some_and(PreparedJobSlot::retired_or_unused)
        &&v.event_state.load(Ordering::Acquire)==0;
      if !retired{return Ok(());}
      scope.withheld_ack_terminal_retired(job)?;
      let work = CleanupSourceWorking {
        cleanup: scope.withheld_ack_cleanup(job),
        generations: [
          unsafe { (&*v.progress.get()).as_ref() }.map_or(ReaderGenerationObservation::Unavailable, PreparedJobSlot::generation_observation),
          unsafe { (&*v.evidence.get()).as_ref() }.map_or(ReaderGenerationObservation::Unavailable, PreparedJobSlot::generation_observation),
          unsafe { (&*v.terminal.get()).as_ref() }.map_or(ReaderGenerationObservation::Unavailable, PreparedJobSlot::generation_observation),
        ],
      };
      match &work.cleanup {
        ReaderWithheldAckCleanup::Pending=>return Ok(()),
        ReaderWithheldAckCleanup::Confirmed{succeeded_observed, request, original}=>{
          // Uniqueness before reentrant JS: the successful ACK never exists.
          v.promise_outcome.compare_exchange(4,5,Ordering::AcqRel,Ordering::Acquire).map_err(|_|E::Invariant)?;
          let text=unsafe{(&mut *v.promise.get()).as_mut()}.ok_or(E::Invariant)?.create_withheld_ack_error_on_ui(&ReaderWithheldAckRejectionView {
            job, request, succeeded_observed: *succeeded_observed, original,
            generations: work.generations,
          })?;
          binding.evaluate_control(&text)?;drop(text);
          drop(unsafe{(&mut *v.promise.get()).take()});v.promise_outcome.store(3,Ordering::Release);
        }
        ReaderWithheldAckCleanup::Unknown=>{
          // No Released receipt is fabricated. Preserve source/original debt
          // on this unknown fault rather than declaring a clean test result.
          return Err(E::Invariant);
        }
      }
    }
  }
  if v.end_requested.load(Ordering::Acquire)
    && v.phase.load(Ordering::Acquire) != WRITING
    && v.event_state.load(Ordering::Acquire) != 1
  {
    // The actual outside finalizer freed both callback Boxes/labels and
    // Inner Arc before setting end_requested. Drop the final private lease,
    // then consume the real counter Arc; only its successful into_inner
    // winner proves actual backing free. End owns independent prepaid debt.
    drop(unsafe { (&mut *v.pause.get()).take() });
    let counter = unsafe { (&mut *v.counter.get()).take() }.ok_or(E::Invariant)?;
    let end_index = counter.current();
    let _counter = Arc::into_inner(counter).ok_or(E::Invariant)?;
    // Fee stays conservatively in Info until its own real outer free.
    if binding.live() {
      let text = unsafe { (&mut *v.end.get()).as_mut() }
        .ok_or(E::Invariant)?
        .create_on_ui(end_index, None)?;
      binding.evaluate_control(&text)?;
      drop(text);
    }
    // Mandatory all-close cut BEFORE invalidation, including active alias,
    // queued terminal, cancellation and no-Job constructor/dispatch refusal.
    if let Some(slot) = unsafe { (&*v.progress.get()).as_ref() } {
      slot.detach_signal()?;
    }
    if let Some(slot) = unsafe { (&*v.terminal.get()).as_ref() } {
      slot.detach_signal()?;
    }
    if let Some(slot) = unsafe { (&*v.evidence.get()).as_ref() } {
      slot.detach_signal()?;
    }
    #[cfg(feature = "native-reader-test-oracle")]
    v.funding
      .reader_test_channel_scope()
      .ok_or(E::Invariant)?
      .observe_native_phase(NativePhaseObservation::CloseDetached);

    // Outside source projection locks. This cuts the Scope->producer->
    // emission-Info operational reference before binding/source invalidation.
    v.funding
      .reader_test_channel_scope()
      .ok_or(E::Invariant)?
      .close_metadata_source();
    binding.release_on_ui()?;
    drop(unsafe { (&mut *v.binding.get()).take() });
    v.finished.store(true, Ordering::Release);
    // This positive source fact is emitted exactly here, never by the
    // earlier operational close requested at the start of this callback.
    v.funding
      .reader_test_channel_scope()
      .ok_or(E::Invariant)?
      .channel_end_performed();
    unsafe {
      CFRunLoopSourceInvalidate(v.source.load(Ordering::Acquire));
    }
  }
  Ok(())
}
unsafe extern "C" fn perform(raw: *mut c_void) {
  let Some(p) = NonNull::new(raw.cast::<Info>()) else {
    return;
  };
  if !retain_info(p) {
    return;
  }
  match std::panic::catch_unwind(AssertUnwindSafe(|| {
    objc2::exception::catch(AssertUnwindSafe(|| perform_inner(p)))
  })) {
    Ok(Ok(Ok(()))) => {
      let _ = std::panic::catch_unwind(AssertUnwindSafe(|| release_info(p)));
    }
    _ => poison(p),
  }
}
impl ReaderTestChannelPlan {
  /// Actual extra Promise requests, including every independent working invoice.
  pub fn cleanup_preparation_requests<P:NativeResponsePayer>(caller:Layout) -> Result<[(Layout,usize);20],E> {
    PreparedControl::cleanup_preparation_requests::<P>(caller)
  }
  /// Pure exact additional Evidence requests of the actual same-P source.
  /// The constructor consumes the same concrete slot recipe before Submit.
  pub fn evidence_preparation_requests<P:NativeResponsePayer>() -> Result<[(Layout,usize);12],E> {
    PreparedJobSlot::parent_preparation_requests::<P>()
  }
  /// Test-only exact source constructor observation; not an owner/loan getter.
  #[cfg(feature = "native-reader-test-oracle")]
  pub fn observe_capture(
    &self,
    index: usize,
    event: crate::native_response::NativeConstructorObservation,
  ) {
    self.captures[index]
      .as_ref()
      .expect("paid actual capture")
      .observe_constructor(event);
  }
  /// Test-only original counter constructor observation, never a new counter.
  #[cfg(feature = "native-reader-test-oracle")]
  pub fn observe_counter(&self, event: crate::native_response::NativeConstructorObservation) {
    self.counter_fee.observe_constructor(event);
  }

  /// # Safety
  /// Layouts come from the selected actual old Channel constructor/census,
  /// never DTO amounts. No old field is mutated/aliased by this preparation.
  pub unsafe fn prepare<P: NativeResponsePayer, C: ReaderTestChannelScope>(
    callback: u32,
    capture_layouts: [Layout; 5],
    payer: P,
    scope: C,
  ) -> Result<Self, E> {
    unsafe { Self::prepare_with_reply(callback, None, capture_layouts, payer, scope) }
  }
  /// Same real source constructor, plus one disjoint prepaid Promise reply.
  /// # Safety
  /// Callbacks are from the same authorized borrowed empty-Open input and
  /// the actual callee receives the same genuine early original payer.
  pub unsafe fn prepare_metadata<P: NativeResponsePayer, C: ReaderTestChannelScope>(
    callback: u32,
    promise: u32,
    error: u32,
    capture_layouts: [Layout; 5],
    payer: P,
    scope: C,
  ) -> Result<Self, E> {
    unsafe {
      Self::prepare_with_reply(
        callback,
        Some((promise, error)),
        capture_layouts,
        payer,
        scope,
      )
    }
  }
  unsafe fn prepare_with_reply<P: NativeResponsePayer, C: ReaderTestChannelScope>(
    callback: u32,
    reply: Option<(u32, u32)>,
    capture_layouts: [Layout; 5],
    payer: P,
    scope: C,
  ) -> Result<Self, E> {
    let release_caller = scope.release_caller_working_layout();
    let cleanup_caller = scope.cleanup_caller_working_layout();
    if scope.withhold_dispatch_ack() != cleanup_caller.is_some() { return Err(E::Invariant); }
    let evidence_enabled = scope.evidence_enabled();
    let funding = NativeOwnedResponseBody::new(ScopeOwner(scope), payer)
      .map_err(|(error, _owner, _payer)| error)?;
    let mut captures = [None, None, None, None, None];
    for (place, layout) in captures.iter_mut().zip(capture_layouts) {
      *place = Some(funding.reserve_future(layout, 0)?);
    }
    let counter_layout = Layout::new::<[usize; 2]>()
      .extend(Layout::new::<ReaderTestChannelCounter>())
      .map_err(|_| E::Capacity)?
      .0
      .pad_to_align();
    let counter_fee = funding.reserve_future(counter_layout, 0)?;
    let submitted = PreparedControl::new(callback, &funding)?;
    let end = PreparedControl::new(callback, &funding)?;
    let (release, release_work) = if let Some(caller) = release_caller.filter(|_| reply.is_some()) {
      // Same original, disjoint exact native and concrete App callback
      // spans, held from BEFORE construction through source retirement.
      let work = [
        Some(funding.reserve_future(Layout::new::<ReleaseInputWork>(), 0)?),
        Some(funding.reserve_future(caller, 0)?),
      ];
      (Some(PreparedControl::new_reply(0, 0, &funding)?), work)
    } else {
      (None, [None, None])
    };
    let promise = reply
      .map(|(callback, error)| match cleanup_caller {
        Some(caller) => PreparedControl::new_cleanup_reply(callback, error, &funding, caller),
        None => PreparedControl::new_reply(callback, error, &funding),
      })
      .transpose()?;
    let mut progress = PreparedJobSlot::prepare(callback, &funding, true)?;
    let mut terminal = PreparedJobSlot::prepare(callback, &funding, false)?;
    // One independent already-paid generation, on the SAME native index and
    // admission counter. No terminal-time reserve or generic event bypass.
    let mut evidence = evidence_enabled.then(||PreparedJobSlot::prepare(callback,&funding,false)).transpose()?;
    let fee = funding.reserve_future(Layout::new::<Info>(), 0)?;
    let mut funding = funding;
    funding.seal_future_admission()?;
    // Bind only AFTER the parent is uniquely sealed. The independent
    // buffers retain only that closed scope/Task debt, never its payer.
    progress.bind_scope(funding.clone())?;
    terminal.bind_scope(funding.clone())?;
    if let Some(slot)=evidence.as_mut(){slot.bind_scope(funding.clone())?;}
    Ok(Self {
      funding,
      captures,
      counter_fee,
      submitted,
      promise,
      end,
      progress,
      terminal,
      evidence,
      release,
      release_work,
      fee,
      callback,
      input_callbacks: reply.map(|(promise, error)| (callback, promise, error)),
    })
  }
  /// # Safety
  /// Old Channel mutates only after this complete plan is paid. Binding and
  /// counter are actual same Channel source. Failed foreign/native construction
  /// retains this complete plan; parent must not issue ordinary fallback.
  pub unsafe fn commit_in_place(
    pending: &mut Option<Self>,
    binding: &mut Option<ReaderTestBinding>,
    counter: &Arc<ReaderTestChannelCounter>,
  ) -> Result<ReaderTestChannelSource, E> {
    // All known refusals leave the actual pending plan and native capsule
    // in their caller slots. No old loan is hidden in an allocating Err.
    let plan = pending.as_ref().ok_or(E::Closed)?;
    if binding
      .as_ref()
      .is_none_or(|b| b.channel_callback_id() != plan.callback)
    {
      return Err(E::Invariant);
    }
    // This is after the exact old/full and all new constructor reservations.
    // pause_native creates only an alias of the already-adopted counter.
    let pause = unsafe { counter.pause_native() }.map_err(|_| E::Closed)?;
    let plan = pending.take().ok_or(E::Invariant)?;
    let binding = binding.take().ok_or(E::Invariant)?;
    #[cfg(feature = "native-reader-test-oracle")]
    plan.fee.observe_constructor(
      crate::native_response::NativeConstructorObservation::Begin {
        layout: Layout::new::<Info>(),
      },
    );
    let info = Box::new(Info {
      refs: AtomicUsize::new(1),
      fault: AtomicBool::new(false),
      phase: AtomicUsize::new(PREPARED),
      end_requested: AtomicBool::new(false),
      finished: AtomicBool::new(false),
      source: AtomicPtr::new(ptr::null_mut()),
      job: UnsafeCell::new([0; 96]),
      job_len: AtomicUsize::new(0),
      binding: UnsafeCell::new(Some(binding)),
      submitted: UnsafeCell::new(Some(plan.submitted)),
      promise: UnsafeCell::new(plan.promise),
      promise_outcome: AtomicUsize::new(0),
      input_callbacks: plan.input_callbacks,
      end: UnsafeCell::new(Some(plan.end)),
      progress: UnsafeCell::new(Some(plan.progress)),
      terminal: UnsafeCell::new(Some(plan.terminal)),
      evidence: UnsafeCell::new(plan.evidence),
      evidence_offered: AtomicBool::new(false),
      evidence_performed: AtomicBool::new(false),
      release: UnsafeCell::new(plan.release),
      release_work: plan.release_work,
      release_taken: AtomicBool::new(false),
      event_state: AtomicUsize::new(0),
      event_token: UnsafeCell::new(None),
      reached: UnsafeCell::new(None),
      terminal_started: AtomicBool::new(false),
      terminal_performed: AtomicBool::new(false),
      counter: UnsafeCell::new(Some(Arc::clone(counter))),
      pause: UnsafeCell::new(Some(pause)),
      counter_fee: ManuallyDrop::new(plan.counter_fee),
      captures: ManuallyDrop::new(plan.captures),
      funding: ManuallyDrop::new(plan.funding),
      fee: ManuallyDrop::new(plan.fee),
    });
    let p = unsafe { NonNull::new_unchecked(Box::into_raw(info)) };
    #[cfg(feature = "native-reader-test-oracle")]
    unsafe { value(p) }.fee.observe_constructor(
      crate::native_response::NativeConstructorObservation::Bind {
        pointer: p.as_ptr() as usize,
        layout: Layout::new::<Info>(),
      },
    );

    let mut context = Context {
      version: 0,
      info: p.as_ptr().cast(),
      retain: Some(retain),
      release: Some(release),
      description: None,
      equal: None,
      hash: None,
      schedule: None,
      cancel: None,
      perform: Some(perform),
    };
    // Public Core Foundation run-loop functions are cross-thread; no WK or
    // NSRunLoop operation runs here. Native binding is released only on UI.
    let made = objc2::exception::catch(AssertUnwindSafe(|| unsafe {
      let source = CFRunLoopSourceCreate(kCFAllocatorSystemDefault, 0, &mut context);
      if !source.is_null() {
        value(p).source.store(source.cast_mut(), Ordering::Release);
        CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
      }
      source
    }));
    match made {
      Ok(source) if !source.is_null() => Ok(ReaderTestChannelSource {
        source,
        info: p,
        closing: false,
      }),
      _ => {
        poison(p);
        Err(E::Invariant)
      }
    }
  }
}
/// One actual original-paid CF source. No Clone/Weak/raw handle is exposed.
pub struct ReaderTestChannelSource {
  source: Cf,
  info: NonNull<Info>,
  closing: bool,
}
// SAFETY: BG only fills bounded POD under state or signals/releases thread-safe
// CF. WK/native binding access and successful destruction occur on UI perform.
unsafe impl Send for ReaderTestChannelSource {}
unsafe impl Sync for ReaderTestChannelSource {}
impl ReaderTestChannelSource {
  pub fn scope(&self) -> &dyn ReaderTestChannelScope {
    unsafe { value(self.info) }
      .funding
      .reader_test_channel_scope()
      .expect("actual source scope")
  }
  pub fn submit_actual_job(&self, job: &str) -> Result<(), E> {
    if job.is_empty()
      || job.len() > 96
      || job
        .bytes()
        .any(|b| !b.is_ascii_alphanumeric() && !b"._+-".contains(&b))
      || job.as_bytes().windows(2).any(|w| w == b"..")
      || !self.scope().current_job(job)
    {
      return Err(E::Closed);
    }
    let v = unsafe { value(self.info) };
    v.phase
      .compare_exchange(PREPARED, WRITING, Ordering::AcqRel, Ordering::Acquire)
      .map_err(|_| E::Closed)?;
    unsafe {
      (&mut *v.job.get())[..job.len()].copy_from_slice(job.as_bytes());
    }
    v.job_len.store(job.len(), Ordering::Release);
    unsafe { (&*v.progress.get()).as_ref() }
      .ok_or(E::Invariant)?
      .bind_job(job)?;
    unsafe { (&*v.terminal.get()).as_ref() }
      .ok_or(E::Invariant)?
      .bind_job(job)?;
    if let Some(slot)=unsafe{(&*v.evidence.get()).as_ref()}{slot.bind_job(job)?;}
    if unsafe { (&*v.promise.get()).is_some() } {
      v.promise_outcome.store(1, Ordering::Release);
    }
    v.phase.store(SUBMITTED, Ordering::Release);
    unsafe {
      CFRunLoopSourceSignal(self.source);
      CFRunLoopWakeUp(CFRunLoopGetMain());
    }
    Ok(())
  }
  /// Known no-ACK refusal on this same source. Never for post-ACK failure.
  /// Source publication is one-shot and cannot race a real ACK into a fake Job.
  pub fn refuse_metadata_before_ack(&self) -> Result<(), E> {
    let v = unsafe { value(self.info) };
    v.phase
      .compare_exchange(PREPARED, WRITING, Ordering::AcqRel, Ordering::Acquire)
      .map_err(|_| E::Closed)?;
    if unsafe { (&*v.promise.get()).is_none() } {
      v.phase.store(PREPARED, Ordering::Release);
      return Err(E::Closed);
    }
    v.promise_outcome.store(2, Ordering::Release);
    v.phase.store(REFUSED, Ordering::Release);
    unsafe {
      CFRunLoopSourceSignal(self.source);
      CFRunLoopWakeUp(CFRunLoopGetMain());
    }
    Ok(())
  }
  /// Same fixed prepaid progress slot. A busy native alias returns false
  /// BEFORE any new observation/DTO allocation; caller keeps the same Job and
  /// original last_progress policy until the actual retirement wake arrives.
  pub fn progress_available(&self) -> bool {
    let v = unsafe { value(self.info) };
    !v.fault.load(Ordering::Acquire)
      && v.phase.load(Ordering::Acquire) == PERFORMED
      && v.event_state.load(Ordering::Acquire) == 0
      && !v.terminal_started.load(Ordering::Acquire)
      && unsafe { (&*v.progress.get()).as_ref() }.is_some_and(PreparedJobSlot::available)
  }
  /// Offer full actual borrowed progress metadata, never arbitrary JS/JSON.
  pub fn offer_progress(&self, event: ReaderJobEvent<'_>) -> Result<bool, E> {
    if !matches!(event, ReaderJobEvent::Progress { .. }) {
      return Err(E::Invariant);
    }
    if !self.progress_available() {
      return Ok(false);
    }
    self.offer_event(event, false)
  }
  /// Fill the independent one-shot already-paid terminal body. It cannot
  /// pass an uncleared progress generation or emit more than one terminal.
  pub fn offer_terminal(&self, event: ReaderJobEvent<'_>) -> Result<bool, E> {
    if !matches!(
      event,
      ReaderJobEvent::Completed { .. }
        | ReaderJobEvent::Failed { .. }
        | ReaderJobEvent::Canceled { .. }
    ) {
      return Err(E::Invariant);
    }
    self.offer_event(event, true)
  }
  fn offer_event(&self, event: ReaderJobEvent<'_>, terminal: bool) -> Result<bool, E> {
    let v = unsafe { value(self.info) };
    if v.fault.load(Ordering::Acquire) || v.phase.load(Ordering::Acquire) != PERFORMED {
      return Ok(false);
    }
    let bytes = unsafe { &*v.job.get() };
    let job =
      std::str::from_utf8(&bytes[..v.job_len.load(Ordering::Acquire)]).map_err(|_| E::Invariant)?;
    if event.job_id() != job || !self.scope().current_job(job) {
      return Err(E::Closed);
    }
    if v
      .event_state
      .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
      .is_err()
    {
      return Ok(false);
    }
    if v.terminal_started.load(Ordering::Acquire) {
      v.event_state.store(0, Ordering::Release);
      return Err(E::Closed);
    }
    if terminal && unsafe{(&*v.evidence.get()).is_some()}
      && !v.evidence_offered.load(Ordering::Acquire) {
      v.event_state.store(0,Ordering::Release);return Ok(false);
    }
    let slot = if terminal {
      unsafe { (&*v.terminal.get()).as_ref() }
    } else {
      unsafe { (&*v.progress.get()).as_ref() }
    }
    .ok_or(E::Invariant)?;
    if !slot.available() {
      v.event_state.store(0, Ordering::Release);
      return Ok(false);
    }
    let counter = unsafe { (&*v.counter.get()).as_ref() }.ok_or(E::Invariant)?;
    let pause = match unsafe { counter.pause_native() } {
      Ok(value) => value,
      Err(_) => {
        v.event_state.store(0, Ordering::Release);
        return Ok(false);
      }
    };
    unsafe {
      *v.pause.get() = Some(pause);
    }
    let index = unsafe { (&*v.pause.get()).as_ref() }
      .ok_or(E::Invariant)?
      .index();
    let token = match slot.fill(index, event) {
      Ok(value) => value,
      Err(error) => {
        poison(self.info);
        return Err(error);
      }
    };
    if let Err(error) = unsafe { slot.arm_signal(self.source) } {
      poison(self.info);
      return Err(error);
    }
    unsafe {
      *v.event_token.get() = Some(token);
    }
    if terminal {
      v.terminal_started.store(true, Ordering::Release);
    }
    v.event_state
      .store(if terminal { 3 } else { 2 }, Ordering::Release);
    unsafe {
      CFRunLoopSourceSignal(self.source);
      CFRunLoopWakeUp(CFRunLoopGetMain());
    }
    Ok(true)
  }
  /// Canonical source-owned staging is independent from the immutable CF
  /// generation. Native/source checks and index lease are still actual here.
  pub fn offer_canonical(
    &self,
    event: &crate::native_reader_test_job::ReaderCanonicalJobMetadata,
  ) -> Result<bool, E> {
    offer_canonical_at(self.info, self.source, event)
  }
  /// Source-owned strong emission alias, not a Channel clone or a raw/Weak
  /// source owner. Its value/storage must already be part of caller invoice.
  pub fn metadata_emission_handle(&self) -> Result<ReaderMetadataEmissionHandle, E> {
    if unsafe { value(self.info) }.input_callbacks.is_none() {
      return Err(E::Closed);
    }
    retain_emission(self.info, self.source)
  }

  /// Actual native terminal invocation completed; not value/producer/task
  /// retirement. Caller may now remove its watch/last Channel outside owner.
  /// Only thread-safe CF signal/wake and immutable/atomic reads. This is safe
  /// in the actual WB/funding fence; it acquires no Root/payer/user mutex.
  pub fn signal(&self) -> Result<(), E> {
    let v = unsafe { value(self.info) };
    if v.finished.load(Ordering::Acquire) || v.fault.load(Ordering::Acquire) {
      return Err(E::Closed);
    }
    unsafe {
      CFRunLoopSourceSignal(self.source);
      CFRunLoopWakeUp(CFRunLoopGetMain());
    }
    Ok(())
  }
  pub fn terminal_performed(&self) -> bool {
    unsafe { value(self.info) }
      .terminal_performed
      .load(Ordering::Acquire)
  }
  pub fn submitted_performed(&self) -> bool {
    unsafe { value(self.info) }.phase.load(Ordering::Acquire) == PERFORMED
  }
  pub fn submitted_refused(&self) -> bool {
    unsafe { value(self.info) }.phase.load(Ordering::Acquire) == REFUSED
  }
  /// # Safety
  /// Actual last Channel Inner Arc and both callback Boxes/all label buffers
  /// have been physically destroyed by its consuming outside finalizer. Only
  /// the private source counter alias remains, charged until actual Arc free.
  pub unsafe fn finish_after_channel_free(mut self) {
    self.closing = true;
    unsafe { value(self.info) }
      .end_requested
      .store(true, Ordering::Release);
    unsafe {
      CFRunLoopSourceSignal(self.source);
      CFRunLoopWakeUp(CFRunLoopGetMain());
    }
  }
  pub fn poison_and_retain(self) {
    poison(self.info);
    std::mem::forget(self);
  }
}
impl Drop for ReaderTestChannelSource {
  fn drop(&mut self) {
    if !self.closing || std::thread::panicking() {
      poison(self.info);
      return;
    }
    match objc2::exception::catch(AssertUnwindSafe(|| unsafe { CFRelease(self.source) })) {
      Ok(()) => release_info(self.info),
      Err(_) => poison(self.info),
    }
  }
}

/// Internal actual Info strong alias for the finite input receipt only. No raw
/// ownership, Weak, payer or new Source escapes the native implementation.
pub(crate) struct NativeMetadataSourceLease {
  info: NonNull<Info>,
}
unsafe impl Send for NativeMetadataSourceLease {}
unsafe impl Sync for NativeMetadataSourceLease {}
impl NativeMetadataSourceLease {
  pub(crate) fn poison_original(&self) {
    poison(self.info);
  }
  pub(crate) fn callbacks(&self) -> Option<(u32, u32, u32)> {
    unsafe { value(self.info) }.input_callbacks
  }
  pub(crate) fn scope(&self) -> &dyn ReaderTestChannelScope {
    unsafe { value(self.info) }
      .funding
      .reader_test_channel_scope()
      .expect("actual paid source scope")
  }
  pub(crate) fn binding_live(&self) -> bool {
    MainThreadMarker::new().is_some()
      && unsafe { (&*value(self.info).binding.get()).as_ref() }.is_some_and(ReaderTestBinding::live)
  }
  pub(crate) fn refuse_before_ack(&self) -> Result<(), E> {
    let v = unsafe { value(self.info) };
    if v.phase.load(Ordering::Acquire) == REFUSED
      && v.job_len.load(Ordering::Acquire) == 0
      && matches!(v.promise_outcome.load(Ordering::Acquire), 2 | 3)
    {
      return Ok(());
    }
    v.phase
      .compare_exchange(PREPARED, WRITING, Ordering::AcqRel, Ordering::Acquire)
      .map_err(|_| E::Closed)?;
    if v.input_callbacks.is_none() {
      v.phase.store(PREPARED, Ordering::Release);
      return Err(E::Invariant);
    }
    v.promise_outcome.store(2, Ordering::Release);
    v.phase.store(REFUSED, Ordering::Release);
    unsafe {
      CFRunLoopSourceSignal(v.source.load(Ordering::Acquire));
      CFRunLoopWakeUp(CFRunLoopGetMain());
    }
    Ok(())
  }
}
impl Drop for NativeMetadataSourceLease {
  fn drop(&mut self) {
    if std::thread::panicking() {
      poison(self.info);
      return;
    }
    // Extra real access guard prevents inspecting possibly freed Info after
    // a last-release destructor panic; never touch the cursor after tail free.
    if !retain_info(self.info) {
      return;
    }
    if std::panic::catch_unwind(AssertUnwindSafe(|| release_info(self.info))).is_err() {
      poison(self.info);
      return;
    }
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| release_info(self.info)));
  }
}
impl ReaderTestChannelSource {
  pub fn bind_metadata_input<
    C: crate::native_reader_metadata_input::ReaderMetadataInputIdentity,
  >(
    &self,
    pending: &mut crate::native_reader_metadata_input::PreparedMetadataInput<C>,
  ) -> Result<(), E> {
    let v = unsafe { value(self.info) };
    if MainThreadMarker::new().is_none()
      || v.phase.load(Ordering::Acquire) != PREPARED
      || v.input_callbacks.is_none()
      || !retain_info(self.info)
    {
      return Err(E::Closed);
    }
    pending.bind_source(NativeMetadataSourceLease { info: self.info })
  }
}

fn offer_canonical_at(
  pointer: NonNull<Info>,
  source: Cf,
  event: &crate::native_reader_test_job::ReaderCanonicalJobMetadata,
) -> Result<bool, E> {
  let terminal = event.is_terminal();
  let evidence = event.is_evidence();
  let v = unsafe { value(pointer) };
  if v.fault.load(Ordering::Acquire) || v.phase.load(Ordering::Acquire) != PERFORMED {
    return Ok(false);
  }
  let bytes = unsafe { &*v.job.get() };
  let job =
    std::str::from_utf8(&bytes[..v.job_len.load(Ordering::Acquire)]).map_err(|_| E::Invariant)?;
  if event.job()? != job
    || !v
      .funding
      .reader_test_channel_scope()
      .ok_or(E::Invariant)?
      .current_job(job)
  {
    return Err(E::Closed);
  }
  if v
    .event_state
    .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
    .is_err()
  {
    return Ok(false);
  }
  if v.terminal_started.load(Ordering::Acquire) {
    v.event_state.store(0, Ordering::Release);
    return Err(E::Closed);
  }
  if terminal && unsafe{(&*v.evidence.get()).is_some()}
    && !v.evidence_offered.load(Ordering::Acquire) {
    v.event_state.store(0,Ordering::Release);return Ok(false);
  }
  let slot = if terminal {
    unsafe { (&*v.terminal.get()).as_ref() }
  } else if evidence {
    unsafe { (&*v.evidence.get()).as_ref() }
  } else {
    unsafe { (&*v.progress.get()).as_ref() }
  }
  .ok_or(E::Invariant)?;
  if !slot.available() {
    v.event_state.store(0, Ordering::Release);
    return Ok(false);
  }
  let counter = unsafe { (&*v.counter.get()).as_ref() }.ok_or(E::Invariant)?;
  let pause = match unsafe { counter.pause_native() } {
    Ok(value) => value,
    Err(_) => {
      v.event_state.store(0, Ordering::Release);
      return Ok(false);
    }
  };
  unsafe {
    *v.pause.get() = Some(pause);
  }
  let index = unsafe { (&*v.pause.get()).as_ref() }
    .ok_or(E::Invariant)?
    .index();
  let token = match slot.fill_canonical(index, event) {
    Ok(value) => value,
    Err(error) => {
      poison(pointer);
      return Err(error);
    }
  };
  if let Err(error) = unsafe { slot.arm_signal(source) } {
    poison(pointer);
    return Err(error);
  }
  unsafe {
    *v.event_token.get() = Some(token);
  }
  if evidence {v.evidence_offered.store(true,Ordering::Release);}
  if terminal {
    v.terminal_started.store(true, Ordering::Release);
  }
  v.event_state
    .store(if terminal { 3 } else if evidence { 5 } else { 2 }, Ordering::Release);
  unsafe {
    CFRunLoopSourceSignal(source);
    CFRunLoopWakeUp(CFRunLoopGetMain());
  }
  Ok(true)
}
/// Actual same-CFSource strong alias. No Clone/Weak/raw handle export exists.
/// Projection owners retain it operationally and must close on all End/cancel/
/// refusal/unused/window paths; Info's same original remains paid through last
/// actual native/Rust alias. This object grants no current or source authority.
pub struct ReaderMetadataEmissionHandle {
  source: Cf,
  info: NonNull<Info>,
}
unsafe impl Send for ReaderMetadataEmissionHandle {}
unsafe impl Sync for ReaderMetadataEmissionHandle {}
fn retain_emission(pointer: NonNull<Info>, source: Cf) -> Result<ReaderMetadataEmissionHandle, E> {
  let v = unsafe { value(pointer) };
  if v.finished.load(Ordering::Acquire) || v.fault.load(Ordering::Acquire) || !retain_info(pointer)
  {
    return Err(E::Closed);
  }
  let retained = objc2::exception::catch(AssertUnwindSafe(|| unsafe { CFRetain(source) }));
  match retained {
    Ok(source) if !source.is_null() => Ok(ReaderMetadataEmissionHandle {
      source,
      info: pointer,
    }),
    _ => {
      poison(pointer);
      Err(E::Invariant)
    }
  }
}
impl ReaderMetadataEmissionHandle {
  pub fn retain_unknown_release_input(
    &self,
  ) -> crate::native_reader_metadata_input::ReaderMetadataInputOutcome {
    poison(self.info);
    let body = NativeOwnedResponseBody::clone(&unsafe { value(self.info) }.funding);
    crate::native_reader_metadata_input::ReaderMetadataInputOutcome::RetainUnknown(body)
  }
  /// Exact source-owned simultaneous working control; no fixed byte guess or
  /// new backing/account. Constructor/mutex/string backends are already the
  /// independently paid and sealed one-shot Release PreparedControl above.
  pub fn release_input_working_layout() -> Layout {
    Layout::new::<ReleaseInputWork>()
  }
  /// # Safety
  /// Actual caller proved authenticated borrowed input, same real Window,
  /// source/Job/controller and full stored echo BEFORE original Task finance.
  /// `reply` marks only the first exact matching invocation (including quota
  /// refusal); `commit` performs the actual gated writer once and returns its
  /// real result. Caller has paid release_input_working_layout before any
  /// new owned input/control copies. No generic owned decode may follow.
  pub unsafe fn finish_release_input_on_ui(
    &self,
    callbacks: (u32, u32),
    reply: bool,
    commit: impl FnOnce() -> bool,
  ) -> Result<crate::native_reader_metadata_input::ReaderMetadataInputOutcome, E> {
    if MainThreadMarker::new().is_none() {
      return Err(E::Closed);
    }
    let v = unsafe { value(self.info) };
    if v.fault.load(Ordering::Acquire) || !retain_info(self.info) {
      return Err(E::Invariant);
    }
    let lease = NativeMetadataSourceLease { info: self.info };
    // A duplicate/foreign echo consumes no buffer and cannot invoke writer.
    // A previously retained first reply is never mutated or overwritten.
    if !reply || v.release_taken.swap(true, Ordering::AcqRel) {
      return Ok(
        crate::native_reader_metadata_input::ReaderMetadataInputOutcome::Release(
          crate::native_reader_metadata_input::ReaderReleaseInputHandoff::from_source(lease),
        ),
      );
    }
    let binding = unsafe { (&*v.binding.get()).as_ref() };
    let bytes = unsafe { &*v.job.get() };
    let job =
      std::str::from_utf8(&bytes[..v.job_len.load(Ordering::Acquire)]).map_err(|_| E::Invariant)?;
    let live = v.phase.load(Ordering::Acquire) == PERFORMED
      && !v.end_requested.load(Ordering::Acquire)
      && binding.is_some_and(ReaderTestBinding::live)
      && v
        .funding
        .reader_test_channel_scope()
        .ok_or(E::Invariant)?
        .current_job(job);
    if live {
      if v.release_work.iter().any(Option::is_none) {
        return Err(E::Invariant);
      }
      let success = commit(); // actual Controller lock ends before any CF/WK call
      let text = unsafe { (&mut *v.release.get()).as_mut() }
        .ok_or(E::Invariant)?
        .create_release_on_ui(callbacks.0, callbacks.1, success)?;
      binding.ok_or(E::Invariant)?.evaluate_control(&text)?;
      drop(text);
    }
    // Only Source's alias is removed. Native CF aliases keep the immutable
    // independently paid reply body/Info until their actual final release.
    drop(unsafe { (&mut *v.release.get()).take() });
    Ok(
      crate::native_reader_metadata_input::ReaderMetadataInputOutcome::Release(
        crate::native_reader_metadata_input::ReaderReleaseInputHandoff::from_source(lease),
      ),
    )
  }

  /// Wake this SAME live CF source without filling metadata or evaluating JS.
  /// Only atomics and thread-safe CF signal/wake are used; no Root/payer lock.
  pub fn signal(&self) -> Result<(), E> {
    let v = unsafe { value(self.info) };
    if v.finished.load(Ordering::Acquire) || v.fault.load(Ordering::Acquire) {
      return Err(E::Closed);
    }
    unsafe {
      CFRunLoopSourceSignal(self.source);
      CFRunLoopWakeUp(CFRunLoopGetMain());
    }
    Ok(())
  }
  pub fn retain(&self) -> Result<Self, E> {
    retain_emission(self.info, self.source)
  }
  pub fn offer(
    &self,
    event: &crate::native_reader_test_job::ReaderCanonicalJobMetadata,
  ) -> Result<bool, E> {
    let v = unsafe { value(self.info) };
    if v.finished.load(Ordering::Acquire) {
      return Err(E::Closed);
    }
    offer_canonical_at(self.info, self.source, event)
  }
  pub fn terminal_performed(&self) -> bool {
    unsafe { value(self.info) }
      .terminal_performed
      .load(Ordering::Acquire)
  }
  pub fn submitted_performed(&self) -> bool {
    unsafe { value(self.info) }.phase.load(Ordering::Acquire) == PERFORMED
  }
  pub fn poison_original(&self) {
    poison(self.info);
  }
}
impl Drop for ReaderMetadataEmissionHandle {
  fn drop(&mut self) {
    if std::thread::panicking() {
      poison(self.info);
      return;
    }
    if objc2::exception::catch(AssertUnwindSafe(|| unsafe { CFRelease(self.source) })).is_err() {
      poison(self.info);
      return;
    }
    if !retain_info(self.info) {
      return;
    }
    if std::panic::catch_unwind(AssertUnwindSafe(|| release_info(self.info))).is_err() {
      poison(self.info);
      return;
    }
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| release_info(self.info)));
  }
}

struct ReleaseInputWork {
  _callbacks: (u32, u32),
  _lease: Option<NativeMetadataSourceLease>,
  _text: Option<crate::native_reader_test_cf::OwnedCf>,
  _result: Option<crate::native_reader_metadata_input::ReaderMetadataInputOutcome>,
}

/// Borrowed exact Controller evidence for the allocation-free release parser.
/// It contains only references to real stored bytes; no WebView DTO is made.
pub struct ReaderTestEchoView<'a> {
  pub correlation: &'a [[u8; 32]; 12],
  pub connection_revision: &'a [u8; 8],
  pub phase: ReaderTestPhase,
  pub bootstrap_digest: &'a [u8; 32],
  pub supply_nonce: &'a [u8; 32],
  pub barrier_nonce: &'a [u8; 32],
  pub range_ordinal: &'a [u8; 8],
  pub event_ordinal: &'a [u8; 8],
  pub hold_deadline_ns: &'a [u8; 8],
}
