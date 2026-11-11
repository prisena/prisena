//! Actual existing RunJobs push projection. Constructor/captures are paid on
//! the original UI Task before any Arc/Box/fixed buffer. No Hub/poll/new actor.
use super::*;
use prisena_core::hdfs_account::{
    NativeReaderTestChannelAdoptionPayer as Payer, NativeReaderTestChannelOriginal as Original,
    NativeReaderTestLoan as Loan,
};
use prisena_format_plugin_host::contract::grpc_wire::{
    JobSnapshot, JobState, ResultDisposition, WorkerJobTiming,
};
use prisena_format_plugin_host::{NativeJobSnapshotObserver, WorkerConnectionError as E};
use std::{
    alloc::Layout,
    cell::UnsafeCell,
    mem::ManuallyDrop,
    sync::{
        Mutex, Weak,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
};
use tauri::ipc::{
    Channel, InvokeResponseBody,
    reader_test_channel_source::ReaderMetadataEmissionHandle,
    reader_test_job::{
        READER_JOB_UNITS, ReaderCanonicalJobMetadata as Canonical, ReaderJobDiagnostic,
        ReaderJobEvent, ReaderJobFailure, ReaderJobProgress, ReaderJobStage, ReaderJobState,
        ReaderJobTiming,
    },
};
// Selected Rust 1.98.1 Darwin std Mutex exact pthread backing request.
const MUTEX_CONTROL: usize = 64;
#[cfg(feature = "hdfs-reader-test-barriers")]
use prisena_core::connection_registry::hdfs_access::ReaderTestEvidenceData;
#[cfg(feature = "hdfs-reader-test-barriers")]
use tauri::ipc::reader_test_job::{
    ReaderJobAttemptPlan, ReaderJobEvidence, ReaderJobEvidenceSnapshot, ReaderJobObservation,
    ReaderJobProbe, ReaderJobWithheldAckCut,
};
struct State {
    evidence: Canonical,
    evidence_expected: bool,
    evidence_live: bool,
    evidence_queued: bool,
    last: Canonical,
    latest: Canonical,
    terminal: Canonical,
    latest_live: bool,
    terminal_live: bool,
    last_live: bool,
    generation: u64,
    terminal_queued: bool,
}
impl State {
    #[cfg(test)]
    fn new() -> Self {
        Self::with_evidence(false)
    }
    fn with_evidence(evidence_expected: bool) -> Self {
        Self {
            evidence: Canonical::empty(),
            evidence_expected,
            evidence_live: false,
            evidence_queued: false,
            last: Canonical::empty(),
            latest: Canonical::empty(),
            terminal: Canonical::empty(),
            latest_live: false,
            terminal_live: false,
            last_live: false,
            generation: 0,
            terminal_queued: false,
        }
    }
    fn commit_accepted(
        &mut self,
        terminal: bool,
        evidence: bool,
        generation: u64,
        scratch: &Canonical,
    ) -> Result<(), E> {
        // Selection is captured before unlocked native offer. A new evidence
        // arrival during a progress offer must not be marked as delivered.
        if evidence {
            self.evidence_live = false;
            self.evidence_queued = true;
        } else if terminal {
            self.terminal_live = false;
            self.terminal_queued = true;
        } else {
            self.last
                .copy_from(scratch)
                .map_err(|_| E::ProtocolFailure)?;
            self.last_live = true;
            self.latest_live =
                self.generation != generation && !self.latest.same_metadata(&self.last);
        }
        Ok(())
    }
    fn observe(&mut self, incoming: &Canonical) -> Result<(), E> {
        if incoming.is_terminal() {
            if !self.terminal_live && !self.terminal_queued {
                self.terminal
                    .copy_from(incoming)
                    .map_err(|_| E::ProtocolFailure)?;
                self.terminal_live = true;
                self.latest_live = false;
            }
        } else if !self.terminal_live && !self.terminal_queued {
            self.latest
                .copy_from(incoming)
                .map_err(|_| E::ProtocolFailure)?;
            self.latest_live = !self.last_live || !self.last.same_metadata(incoming);
            self.generation = self.generation.checked_add(1).ok_or(E::ProtocolFailure)?;
        }
        Ok(())
    }
}
const EVIDENCE_DIRTY: u8 = 1;
const TERMINAL_DIRTY: u8 = 2;

#[repr(transparent)]
#[derive(Default)]
struct OutputWake(AtomicU8);
const _: () = {
    assert!(std::mem::size_of::<OutputWake>() == std::mem::size_of::<AtomicBool>());
    assert!(std::mem::align_of::<OutputWake>() == std::mem::align_of::<AtomicBool>());
};
impl OutputWake {
    fn record(&self, output: u8) {
        self.0.fetch_or(output, Ordering::Release);
    }

    fn delivered(&self, output: u8) {
        self.0.fetch_and(!output, Ordering::AcqRel);
    }

    fn take(&self) -> bool {
        self.0.swap(0, Ordering::AcqRel) != 0
    }
}

struct Inner {
    state: Option<Mutex<State>>,
    scratch: Option<UnsafeCell<Canonical>>,
    flushing: AtomicBool,
    closed: AtomicBool,
    close_requested: AtomicBool,
    reached_requested: AtomicBool,
    evidence_requested: AtomicBool,
    output_dirty: OutputWake,
    evidence_work: ManuallyDrop<[Option<Loan>; 2]>,
    channel: Option<Mutex<Option<Channel<InvokeResponseBody>>>>,
    emitter: Option<Mutex<Option<ReaderMetadataEmissionHandle>>>,
    workbench: Option<Weak<Workbench>>,
    original: Option<Original>,
    callback: u32,
    job: Option<Mutex<([u8; 96], usize)>>,
    fees: ManuallyDrop<[Loan; 5]>,
}
// Every scratch access has the private flushing CAS. Other mutable buffers and
// aliases use their actual original-paid Mutex; no field/Arc/pointer escapes.
unsafe impl Send for Inner {}
unsafe impl Sync for Inner {}
impl Drop for Inner {
    fn drop(&mut self) {
        if std::thread::panicking() {
            for fee in self.fees.iter() {
                fee.poison_original();
            }
            for fee in self.evidence_work.iter().flatten() {
                fee.poison_original();
            }
            std::mem::forget(self.state.take());
            std::mem::forget(self.channel.take());
            std::mem::forget(self.emitter.take());
            #[expect(
                clippy::forget_non_drop,
                reason = "Preserve the original panic branch's explicit scratch retention alongside the poisoned original loans; this canonical scratch is inline POD with no destructor."
            )]
            std::mem::forget(self.scratch.take());
            std::mem::forget(self.job.take());
            std::mem::forget(self.original.take());
            std::mem::forget(self.workbench.take());
            return;
        }
        let fees = ManuallyDrop::new(unsafe { ManuallyDrop::take(&mut self.fees) });
        let evidence_work =
            ManuallyDrop::new(unsafe { ManuallyDrop::take(&mut self.evidence_work) });
        let freed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drop(self.channel.take());
            drop(self.emitter.take());
            drop(self.state.take());
            {
                let _ended_scratch = self.scratch.take();
            }
            drop(self.job.take());
            drop(self.original.take());
            drop(self.workbench.take());
        }));
        if let Err(panic) = freed {
            for fee in fees.iter() {
                fee.poison_original();
            }
            for fee in evidence_work.iter().flatten() {
                fee.poison_original();
            }
            std::panic::resume_unwind(panic);
        }
        drop(ManuallyDrop::into_inner(evidence_work));
        drop(ManuallyDrop::into_inner(fees));
    }
}
pub(super) struct Projection(Option<Arc<Inner>>);
impl Clone for Projection {
    fn clone(&self) -> Self {
        Self(Some(Arc::clone(
            self.0.as_ref().expect("one paid projection"),
        )))
    }
}
impl Drop for Projection {
    fn drop(&mut self) {
        if let Some(inner) = self.0.take() {
            drop(Arc::into_inner(inner));
        }
    }
}
impl Projection {
    fn actual(&self) -> &Inner {
        self.0.as_deref().expect("one paid projection")
    }
    #[cfg(all(test, feature = "hdfs-reader-test-barriers"))]
    pub(super) fn new(
        payer: &Payer,
        workbench: &Arc<Workbench>,
        callback: u32,
    ) -> Result<Self, prisena_core::NativeHdfsInputFailure> {
        Self::new_for_evidence(payer, workbench, callback, false)
    }
    pub(super) fn new_for_evidence(
        payer: &Payer,
        workbench: &Arc<Workbench>,
        callback: u32,
        armed: bool,
    ) -> Result<Self, prisena_core::NativeHdfsInputFailure> {
        use prisena_core::NativeHdfsInputFailure as F;
        let layout = projection_heap_layout().map_err(|_| F::Capacity)?;
        let temporary = payer
            .reserve_live(projection_inner_layout(), 0)
            .map_err(|_| F::Capacity)?;
        let heap = payer
            .reserve_live(layout, projection_heap_ipc_bytes())
            .map_err(|_| F::Capacity)?;
        let mutex1 = payer
            .reserve_live(projection_mutex_layout().map_err(|_| F::Capacity)?, 0)
            .map_err(|_| F::Capacity)?;
        let mutex2 = payer
            .reserve_live(projection_mutex_layout().map_err(|_| F::Capacity)?, 0)
            .map_err(|_| F::Capacity)?;
        let mutex3 = payer
            .reserve_live(projection_mutex_layout().map_err(|_| F::Capacity)?, 0)
            .map_err(|_| F::Capacity)?;
        let mutex4 = payer
            .reserve_live(projection_mutex_layout().map_err(|_| F::Capacity)?, 0)
            .map_err(|_| F::Capacity)?;
        let original = payer.original_reference().map_err(|_| F::OwnerMismatch)?;
        #[cfg(feature = "hdfs-reader-test-barriers")]
        let evidence_work = {
            let mut work = [None, None];
            if armed {
                for (index, place) in work.iter_mut().enumerate() {
                    *place = Some(
                        payer
                            .reserve_live(evidence_working_layout(index), 0)
                            .map_err(|_| F::Capacity)?,
                    );
                }
            }
            work
        };
        #[cfg(not(feature = "hdfs-reader-test-barriers"))]
        let evidence_work = if armed {
            return Err(F::Unavailable);
        } else {
            [None, None]
        };
        let inner = Arc::new(Inner {
            state: Some(Mutex::new(State::with_evidence(armed))),
            scratch: Some(UnsafeCell::new(Canonical::empty())),
            flushing: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            close_requested: AtomicBool::new(false),
            reached_requested: AtomicBool::new(false),
            evidence_requested: AtomicBool::new(false),
            output_dirty: OutputWake::default(),
            evidence_work: ManuallyDrop::new(evidence_work),
            channel: Some(Mutex::new(None)),
            emitter: Some(Mutex::new(None)),
            workbench: Some(Arc::downgrade(workbench)),
            original: Some(original),
            callback,
            job: Some(Mutex::new(([0; 96], 0))),
            fees: ManuallyDrop::new([heap, mutex1, mutex2, mutex3, mutex4]),
        });
        drop(temporary);
        Ok(Self(Some(inner)))
    }
    pub(super) fn bind_channel(&self, channel: Channel<InvokeResponseBody>) -> Result<(), E> {
        let inner = self.actual();
        let handle = channel
            .reader_metadata_emission_handle()
            .map_err(|_| E::FailedPrecondition)?;
        let mut slot = inner
            .channel
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .lock()
            .map_err(|_| E::ProtocolFailure)?;
        let mut emitter = inner
            .emitter
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .lock()
            .map_err(|_| E::ProtocolFailure)?;
        if slot.is_some() || emitter.is_some() {
            return Err(E::Conflict);
        }
        *slot = Some(channel);
        *emitter = Some(handle);
        Ok(())
    }
    pub(super) fn bind_job(&self, job: &str) -> Result<(), E> {
        if job.is_empty() || job.len() > 96 || !job.is_ascii() {
            return Err(E::ProtocolFailure);
        }
        let mut actual = self
            .actual()
            .job
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .lock()
            .map_err(|_| E::ProtocolFailure)?;
        if actual.1 != 0 {
            return Err(E::Conflict);
        }
        actual.0[..job.len()].copy_from_slice(job.as_bytes());
        actual.1 = job.len();
        Ok(())
    }
    pub(super) fn poison_original(&self) {
        self.poison();
    }
    pub(super) fn close_requested(&self) -> bool {
        self.actual().close_requested.load(Ordering::Acquire)
    }
    pub(super) fn reached_pending(&self) -> bool {
        self.actual().reached_requested.load(Ordering::Acquire)
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn take_reached_request(&self) -> bool {
        self.actual()
            .reached_requested
            .swap(false, Ordering::AcqRel)
    }
    pub(super) fn request_reached(&self) {
        self.actual()
            .reached_requested
            .store(true, Ordering::Release);
    }
    pub(super) fn request_close(&self) {
        self.actual().close_requested.store(true, Ordering::Release);
    }
    pub(super) fn close(&self) {
        let inner = self.actual();
        if inner.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let channel = match inner.channel.as_ref().map(Mutex::lock) {
            Some(Ok(mut slot)) => slot.take(),
            Some(Err(error)) => {
                drop(error);
                self.poison();
                return;
            }
            None => None,
        };
        let emitter = match inner.emitter.as_ref().map(Mutex::lock) {
            Some(Ok(mut slot)) => slot.take(),
            Some(Err(error)) => {
                // Any already-taken actual Channel stays owned, too. Unlock before Root
                // poison and retain whole actual original debt; no clean End/free claim.
                drop(error);
                std::mem::forget(channel);
                self.poison();
                return;
            }
            None => None,
        };
        // All actual field/global/native finalizers run AFTER both Mutex guards end.
        drop(channel);
        drop(emitter);
    }
    pub(super) fn on_native_wake(&self) {
        if self.close_requested() {
            self.close();
        } else if self.flush().is_err() {
            self.poison();
        }
    }
    fn poison(&self) {
        for fee in self.actual().fees.iter() {
            fee.poison_original();
        }
        if let Some(slot) = &self.actual().emitter
            && let Ok(slot) = slot.lock()
            && let Some(emitter) = slot.as_ref()
        {
            emitter.poison_original();
        }
    }
    fn feed(&self, incoming: &Canonical) -> Result<(), E> {
        let inner = self.actual();
        if inner.closed.load(Ordering::Acquire) {
            return Ok(());
        }
        let mut state = inner
            .state
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .lock()
            .map_err(|_| E::ProtocolFailure)?;
        let had_terminal = state.terminal_live || state.terminal_queued;
        state.observe(incoming)?;
        if !had_terminal && state.terminal_live {
            inner.output_dirty.record(TERMINAL_DIRTY);
        }
        drop(state);
        self.flush()
    }
    fn flush(&self) -> Result<(), E> {
        let inner = self.actual();
        if inner.closed.load(Ordering::Acquire)
            || inner
                .flushing
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
        {
            return Ok(());
        }
        struct Guard<'a>(&'a Inner);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                self.0.flushing.store(false, Ordering::Release);
                // One wake for newly recorded Evidence or a terminal that
                // arrived during another flush. A busy native generation then
                // relies on its actual retirement wake, not a polling retry.
                if self.0.output_dirty.take() {
                    let emitter = {
                        self.0
                            .emitter
                            .as_ref()
                            .and_then(|slot| slot.lock().ok())
                            .and_then(|slot| slot.as_ref().and_then(|e| e.retain().ok()))
                    };
                    if let Some(emitter) = emitter {
                        let _ = emitter.signal();
                    }
                }
            }
        }
        let _guard = Guard(inner);
        let (terminal, evidence, generation) = {
            let state = inner
                .state
                .as_ref()
                .ok_or(E::FailedPrecondition)?
                .lock()
                .map_err(|_| E::ProtocolFailure)?;
            if state.terminal_queued {
                return Ok(());
            }
            let terminal = state.terminal_live && !state.evidence_live;
            if terminal && state.evidence_expected && !state.evidence_queued {
                drop(state);
                if !inner.evidence_requested.swap(true, Ordering::AcqRel) {
                    let emitter = {
                        let slot = inner
                            .emitter
                            .as_ref()
                            .ok_or(E::FailedPrecondition)?
                            .lock()
                            .map_err(|_| E::ProtocolFailure)?;
                        slot.as_ref()
                            .map(ReaderMetadataEmissionHandle::retain)
                            .transpose()
                            .map_err(|_| E::ProtocolFailure)?
                    };
                    if let Some(emitter) = emitter {
                        emitter.signal().map_err(|_| E::ProtocolFailure)?;
                    }
                }
                return Ok(());
            }
            let selected = if state.evidence_live {
                &state.evidence
            } else if terminal {
                &state.terminal
            } else if state.latest_live {
                &state.latest
            } else {
                return Ok(());
            };
            unsafe {
                (&mut *inner.scratch.as_ref().ok_or(E::FailedPrecondition)?.get())
                    .copy_from(selected)
            }
            .map_err(|_| E::ProtocolFailure)?;
            (terminal, state.evidence_live, state.generation)
        };
        let emitter = {
            let slot = inner
                .emitter
                .as_ref()
                .ok_or(E::FailedPrecondition)?
                .lock()
                .map_err(|_| E::ProtocolFailure)?;
            slot.as_ref()
                .map(ReaderMetadataEmissionHandle::retain)
                .transpose()
                .map_err(|_| E::ProtocolFailure)?
        };
        let Some(emitter) = emitter else {
            return Ok(());
        };
        // No Root/projection/Host/watch/payer lock is held during actual Source checks
        // or signalling. Scratch is immutable under the private flushing CAS.
        let accepted = match emitter
            .offer(unsafe { &*inner.scratch.as_ref().ok_or(E::FailedPrecondition)?.get() })
        {
            Ok(accepted) => accepted,
            Err(_) => {
                let fenced = inner
                    .workbench
                    .as_ref()
                    .and_then(Weak::upgrade)
                    .is_none_or(|owner| {
                        owner.native_hdfs_metadata_recipient_fenced(
                            inner.original.as_ref().expect("same original"),
                        )
                    });
                if fenced {
                    self.close();
                    return Ok(());
                }
                return Err(E::ProtocolFailure);
            }
        };
        if accepted {
            let mut state = inner
                .state
                .as_ref()
                .ok_or(E::FailedPrecondition)?
                .lock()
                .map_err(|_| E::ProtocolFailure)?;
            // SAFETY: the private flushing CAS retains exclusive scratch access through this commit.
            state.commit_accepted(terminal, evidence, generation, unsafe {
                &*inner.scratch.as_ref().ok_or(E::FailedPrecondition)?.get()
            })?;
            if evidence {
                inner.output_dirty.delivered(EVIDENCE_DIRTY);
            } else if terminal {
                inner.output_dirty.delivered(TERMINAL_DIRTY);
            }
            drop(state);
            if terminal {
                // Real terminal is now retained in the independent original-paid Source
                // slot, including blocked prior alias. Last Channel Drop requests End;
                // actual Source will perform terminal BEFORE End, never skip it.
                let channel = inner
                    .channel
                    .as_ref()
                    .and_then(|slot| slot.lock().ok())
                    .and_then(|mut slot| slot.take());
                let emitter = inner
                    .emitter
                    .as_ref()
                    .and_then(|slot| slot.lock().ok())
                    .and_then(|mut slot| slot.take());
                // Both operational strong routes leave the controller after the real
                // independent terminal slot accepted the event. Finalizers run unlocked.
                drop(channel);
                drop(emitter);
            }
        }
        Ok(())
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn pump_evidence(
        &self,
        runners: &prisena_core::connection_registry::hdfs_access::HdfsReaderRunners,
        original: &Original,
    ) -> Result<(), E> {
        let inner = self.actual();
        if inner.closed.load(Ordering::Acquire) {
            return Ok(());
        }
        {
            let state = inner
                .state
                .as_ref()
                .ok_or(E::FailedPrecondition)?
                .lock()
                .map_err(|_| E::ProtocolFailure)?;
            if !state.evidence_expected
                || state.evidence_live
                || state.evidence_queued
                || state.terminal_queued
            {
                return Ok(());
            }
        }
        let job = inner
            .job
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .lock()
            .map_err(|_| E::ProtocolFailure)?;
        let name = std::str::from_utf8(&job.0[..job.1]).map_err(|_| E::ProtocolFailure)?;
        if name.is_empty() {
            return Ok(());
        } // actual NoAcceptedJob never names one
        let Some(data) = runners
            .take_test_evidence_for_original(original)
            .map_err(|_| E::ProtocolFailure)?
        else {
            return Ok(());
        };
        if inner.evidence_work.iter().any(Option::is_none) {
            self.poison();
            return Err(E::ProtocolFailure);
        }
        let working = EvidenceWorking::new(data);
        let view = working.view();
        let mut state = inner
            .state
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .lock()
            .map_err(|_| E::ProtocolFailure)?;
        state
            .evidence
            .fill(
                inner.callback,
                ReaderJobEvent::ReaderTestEvidence {
                    job: name,
                    evidence: view,
                },
            )
            .map_err(|_| E::ProtocolFailure)?;
        state.evidence_live = true;
        inner.output_dirty.record(EVIDENCE_DIRTY);
        drop(state);
        drop(job);
        self.flush()
    }
    pub(super) fn host_failed(&self, error: &SelectedHostError) -> Result<(), E> {
        use prisena_core::SelectedHostErrorCode as C;
        let code = match error.code {
            C::InvalidIdentity => "invalidIdentity",
            C::InvalidCatalog => "invalidCatalog",
            C::DuplicateWorker => "duplicateWorker",
            C::DuplicateOperation => "duplicateOperation",
            C::UnknownWorker => "unknownWorker",
            C::UnknownOperation => "unknownOperation",
            C::OwnerMismatch => "ownerMismatch",
            C::InvalidAuthority => "invalidAuthority",
            C::RequestConflict => "requestConflict",
            C::ReferenceNotFound => "referenceNotFound",
            C::InvalidState => "invalidState",
            C::PermissionDenied => "permissionDenied",
            C::PayloadTooLarge => "payloadTooLarge",
            C::CapacityExceeded => "capacityExceeded",
            C::OperationInFlight => "operationInFlight",
            C::OperationCancelled => "operationCancelled",
            C::WorkerFailure => "workerFailure",
            C::WorkerEpochFailed => "workerEpochFailed",
        };
        self.offer_failure(
            code,
            (!error.subject.is_empty()).then_some(error.subject.as_str()),
        )
    }
    fn offer_failure(&self, code: &str, subject: Option<&str>) -> Result<(), E> {
        let inner = self.actual();
        if inner.closed.load(Ordering::Acquire) {
            return Ok(());
        }
        let job = inner
            .job
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .lock()
            .map_err(|_| E::ProtocolFailure)?;
        let name = std::str::from_utf8(&job.0[..job.1]).map_err(|_| E::ProtocolFailure)?;
        if name.is_empty() {
            return Err(E::FailedPrecondition);
        }
        let mut state = inner
            .state
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .lock()
            .map_err(|_| E::ProtocolFailure)?;
        if !state.terminal_live && !state.terminal_queued {
            state
                .terminal
                .fill(
                    inner.callback,
                    ReaderJobEvent::Failed {
                        job: name,
                        failure: ReaderJobFailure {
                            code,
                            subject,
                            diagnostic: None,
                            detail_omitted: false,
                            timing: None,
                            result_available: false,
                        },
                    },
                )
                .map_err(|_| E::ProtocolFailure)?;
            state.terminal_live = true;
            state.latest_live = false;
            inner.output_dirty.record(TERMINAL_DIRTY);
        }
        drop(state);
        drop(job);
        self.flush()
    }
    pub(super) fn recipient_fenced(&self) -> bool {
        self.actual()
            .workbench
            .as_ref()
            .and_then(Weak::upgrade)
            .is_none_or(|owner| {
                owner.native_hdfs_metadata_recipient_fenced(
                    self.actual().original.as_ref().expect("same original"),
                )
            })
    }
    pub(super) fn terminal_pending_or_queued(&self) -> bool {
        self.actual()
            .state
            .as_ref()
            .and_then(|state| state.lock().ok())
            .is_some_and(|state| state.terminal_live || state.terminal_queued)
    }
    pub(super) fn make_close_signal(
        &self,
        payer: &Payer,
        channel: &Channel<InvokeResponseBody>,
    ) -> Result<prisena_core::NativeHdfsMetadataCloseOwner, prisena_core::NativeHdfsInputFailure>
    {
        use prisena_core::NativeHdfsInputFailure as F;
        let work = payer
            .reserve_live(Layout::new::<CloseSignal>(), 0)
            .map_err(|_| F::Capacity)?;
        let fee = payer
            .reserve_live(Layout::new::<CloseSignal>(), 0)
            .map_err(|_| F::Capacity)?;
        let original = payer.original_reference().map_err(|_| F::OwnerMismatch)?;
        let signal = channel
            .reader_metadata_emission_handle()
            .map_err(|_| F::Unavailable)?;
        let owner = Box::new(CloseSignal {
            projection: self.clone(),
            signal: Some(signal),
            original: Some(original),
            fee: ManuallyDrop::new(fee),
        }) as Box<dyn prisena_core::NativeHdfsMetadataCloseSignal>;
        let result = match prisena_core::NativeHdfsMetadataCloseOwner::new(payer, owner) {
            Ok(owner) => Ok(owner),
            Err((_error, owner)) => {
                owner.destroy();
                Err(F::Capacity)
            }
        };
        drop(work);
        result
    }
    pub(super) fn observer_plan(
        payer: &Payer,
    ) -> Result<ObserverPlan, prisena_core::NativeHdfsInputFailure> {
        use prisena_core::NativeHdfsInputFailure as F;
        Ok(ObserverPlan{temporary:Some(payer.reserve_live(Layout::new::<Observer>(),0).map_err(|_|F::Capacity)?),fee:Some(payer.reserve_live(Layout::new::<Observer>(),READER_JOB_UNITS*2).map_err(|_|F::Capacity)?),dispatch:Some(payer.reserve_live(prisena_format_plugin_host::native_job_snapshot_observer_dispatch_working_layout(),0).map_err(|_|F::Capacity)?)})
    }
}
pub(super) struct ObserverPlan {
    temporary: Option<Loan>,
    fee: Option<Loan>,
    dispatch: Option<Loan>,
}
impl ObserverPlan {
    pub(super) fn finish(mut self, projection: &Projection) -> Box<Observer> {
        let observer = Box::new(Observer {
            projection: projection.clone(),
            incoming: Canonical::empty(),
            job: [0; 96],
            job_len: 0,
            callback: projection.actual().callback,
            fee: ManuallyDrop::new(self.fee.take().expect("actual observer Box quote")),
            dispatch: ManuallyDrop::new(self.dispatch.take().expect("actual Host dispatch quote")),
        });
        drop(self.temporary.take());
        observer
    }
}
pub(super) struct Observer {
    projection: Projection,
    incoming: Canonical,
    job: [u8; 96],
    job_len: usize,
    callback: u32,
    fee: ManuallyDrop<Loan>,
    dispatch: ManuallyDrop<Loan>,
}
impl Observer {
    #[inline(never)]
    #[allow(clippy::boxed_local)]
    fn unbox_actual_owner(owner: Box<Self>) -> Self {
        *owner
    }
    pub(super) fn bind_job(&mut self, job: &str) -> Result<(), E> {
        if self.job_len != 0 || job.is_empty() || job.len() > 96 || !job.is_ascii() {
            return Err(E::ProtocolFailure);
        }
        self.job[..job.len()].copy_from_slice(job.as_bytes());
        self.job_len = job.len();
        Ok(())
    }
}
// This source's complete actual Box/state/captures and dispatch span were paid
// on original UI Task before construction. Copy does no locks/IO/allocation.
unsafe impl NativeJobSnapshotObserver for Observer {
    fn copy_snapshot(&mut self, snapshot: &JobSnapshot) -> Result<(), E> {
        let job = std::str::from_utf8(&self.job[..self.job_len]).map_err(|_| E::ProtocolFailure)?;
        if job.is_empty() {
            return Err(E::FailedPrecondition);
        }
        let event = borrow_snapshot(job, snapshot)?;
        // No mutex (including our own projection), original/payer/root/watch
        // reentry, IO, signal or allocation occurs under the Host's short watch Ref.
        self.incoming
            .fill(self.callback, event)
            .map_err(|_| E::ProtocolFailure)
    }
    fn publish(&mut self) -> Result<(), E> {
        self.projection.feed(&self.incoming)
    }
    fn publish_channel_loss(&mut self, _error: E) -> Result<(), E> {
        if self.projection.recipient_fenced() {
            self.projection.close();
            return Ok(());
        }
        self.projection.offer_failure("workerEpochFailed", None)
    }
    fn poison_original(&self) {
        self.fee.poison_original();
        self.dispatch.poison_original();
        self.projection.poison();
    }
    fn destroy(self: Box<Self>) {
        let value = Self::unbox_actual_owner(self);
        let Observer {
            projection,
            incoming,
            job: _,
            job_len,
            callback: _,
            fee,
            dispatch,
        } = value;
        let fee = ManuallyDrop::new(ManuallyDrop::into_inner(fee));
        let dispatch = ManuallyDrop::new(ManuallyDrop::into_inner(dispatch));
        let freed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if projection.recipient_fenced() {
                projection.close();
            } else if self::Projection::terminal_pending_or_queued(&projection) {
            } else if job_len != 0 {
                projection.poison();
                std::mem::forget(projection);
                {
                    let _ended_incoming = incoming;
                }
                return;
            }
            {
                let _ended_incoming = incoming;
            }
            drop(projection);
        }));
        if let Err(panic) = freed {
            fee.poison_original();
            dispatch.poison_original();
            std::panic::resume_unwind(panic);
        }
        drop(ManuallyDrop::into_inner(fee));
        drop(ManuallyDrop::into_inner(dispatch));
    }
}
fn timing(value: &WorkerJobTiming) -> ReaderJobTiming {
    let WorkerJobTiming {
        execution_micros,
        finalization_micros,
        private_result_bytes,
        open_source_micros,
        open_read_micros,
        open_decode_micros,
        open_capture_micros,
        open_document_micros,
        query_queue_wait_micros,
        query_plan_micros,
        query_execute_micros,
        query_encode_micros,
        query_metrics_micros,
    } = value;
    ReaderJobTiming([
        *execution_micros,
        *finalization_micros,
        *private_result_bytes,
        *open_source_micros,
        *open_read_micros,
        *open_decode_micros,
        *open_capture_micros,
        *open_document_micros,
        *query_queue_wait_micros,
        *query_plan_micros,
        *query_execute_micros,
        *query_encode_micros,
        *query_metrics_micros,
    ])
}
fn borrow_snapshot<'a>(job: &'a str, snapshot: &'a JobSnapshot) -> Result<ReaderJobEvent<'a>, E> {
    let available = snapshot.result.is_some()
        && snapshot.result_disposition == ResultDisposition::Available as i32;
    Ok(
        match JobState::try_from(snapshot.state).map_err(|_| E::ProtocolFailure)? {
            JobState::Succeeded => ReaderJobEvent::Completed {
                job,
                timing: snapshot.worker_timing.as_ref().map(timing),
            },
            JobState::Canceled => ReaderJobEvent::Canceled {
                job,
                result_available: available,
            },
            JobState::Failed => {
                let failure = snapshot.failure.as_ref();
                let detail = failure
                    .and_then(|failure| failure.diagnostic.as_ref())
                    .map(|detail| {
                        let stage = match detail.stage {
                            1 => ReaderJobStage::Planning,
                            2 => ReaderJobStage::Execution,
                            3 => ReaderJobStage::Projection,
                            _ => return Err(E::ProtocolFailure),
                        };
                        Ok(ReaderJobDiagnostic {
                            stage,
                            message: &detail.message,
                            truncated: detail.truncated,
                        })
                    })
                    .transpose()?;
                ReaderJobEvent::Failed {
                    job,
                    failure: ReaderJobFailure {
                        code: failure
                            .and_then(|failure| failure.code.as_deref())
                            .unwrap_or("unspecified"),
                        subject: failure.and_then(|failure| failure.subject.as_deref()),
                        diagnostic: detail,
                        detail_omitted: failure.is_some_and(|failure| failure.detail_omitted),
                        timing: snapshot.worker_timing.as_ref().map(timing),
                        result_available: available,
                    },
                }
            }
            state => {
                let state = match state {
                    JobState::Queued => ReaderJobState::Queued,
                    JobState::AwaitingCredentials => ReaderJobState::AwaitingCredentials,
                    JobState::Running => ReaderJobState::Running,
                    JobState::Canceling => ReaderJobState::Canceling,
                    _ => return Err(E::ProtocolFailure),
                };
                let p = snapshot.progress.as_ref();
                ReaderJobEvent::Progress {
                    job,
                    progress: ReaderJobProgress {
                        state,
                        phase: p.and_then(|p| p.phase.as_deref()),
                        completed: p.and_then(|p| p.completed.as_deref()),
                        total: p.and_then(|p| p.total.as_deref()),
                        current_table: p.and_then(|p| p.current_table.as_deref()),
                        current_format: p.and_then(|p| p.current_format.as_deref()),
                        acknowledged_rows: p.and_then(|p| p.acknowledged_rows),
                        completed_outputs: p.and_then(|p| p.completed_outputs),
                        total_outputs: p.and_then(|p| p.total_outputs),
                    },
                }
            }
        },
    )
}

pub(super) struct CloseSignal {
    projection: Projection,
    signal: Option<ReaderMetadataEmissionHandle>,
    original: Option<Original>,
    fee: ManuallyDrop<Loan>,
}
impl CloseSignal {
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn finish_release_input(
        &self,
        callbacks: (u32, u32),
        reply: bool,
        commit: impl FnOnce() -> bool,
    ) -> tauri::ipc::reader_metadata_input::ReaderMetadataInputOutcome {
        let signal = self
            .signal
            .as_ref()
            .expect("actual same-source close/release handle");
        // SAFETY: actual selected App caller obtained this very record signal only
        // after true Window/Job/source lookup and full Controller echo/Task finance.
        // `commit` is the real gated one-shot writer; source working was prepaid at
        // complete Channel construction. Unknown native failure never owns-decodes.
        match unsafe { signal.finish_release_input_on_ui(callbacks, reply, commit) } {
            Ok(receipt) => receipt,
            Err(_) => signal.retain_unknown_release_input(),
        }
    }

    #[inline(never)]
    #[allow(clippy::boxed_local)]
    fn unbox_actual_owner(owner: Box<Self>) -> Self {
        *owner
    }
}
impl prisena_core::NativeHdfsMetadataCloseSignal for CloseSignal {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn original(&self) -> &Original {
        self.original.as_ref().expect("same original close source")
    }
    fn request_reached(&self) {
        self.projection.request_reached();
        if let Some(signal) = &self.signal {
            let _ = signal.signal();
        }
    }
    fn request_close(&self) {
        self.projection.request_close();
        if let Some(signal) = &self.signal {
            let _ = signal.signal();
        }
    }
    fn poison_original(&self) {
        self.fee.poison_original();
        self.projection.poison();
    }
    fn destroy(self: Box<Self>) {
        let mut value = Self::unbox_actual_owner(self);
        let fee = ManuallyDrop::new(unsafe { ManuallyDrop::take(&mut value.fee) });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drop(value.signal.take());
            drop(value.original.take());
            drop(value);
        }));
        if let Err(panic) = result {
            fee.poison_original();
            std::panic::resume_unwind(panic);
        }
        drop(ManuallyDrop::into_inner(fee));
    }
}

/// One concrete paid working copy. It is descriptive metadata, never a new
/// current or an inference that the underlying original account is zero.
#[cfg(feature = "hdfs-reader-test-barriers")]
struct EvidenceWorking {
    data: ReaderTestEvidenceData,
    probes: [ReaderJobProbe; 7],
}
#[cfg(feature = "hdfs-reader-test-barriers")]
fn evidence_working_layout(index: usize) -> Layout {
    match index {
        0 => Layout::new::<EvidenceWorking>(),
        1 => Layout::new::<ReaderJobEvidence<'static>>(),
        _ => unreachable!("closed two-item evidence working source"),
    }
}
#[cfg(feature = "hdfs-reader-test-barriers")]
pub(super) fn evidence_working_layouts() -> [Layout; 2] {
    [evidence_working_layout(0), evidence_working_layout(1)]
}

#[cfg(feature = "hdfs-reader-test-barriers")]
impl EvidenceWorking {
    fn new(data: ReaderTestEvidenceData) -> Self {
        let value = data.metadata();
        let probes = std::array::from_fn(|index| {
            let p = value.observation.map(|o| o.results[index]);
            ReaderJobProbe {
                stage: p.map_or(0, |p| p.stage as u8),
                fd_flags: p.map_or(0, |p| p.fd_flags),
                poll_result: p.map_or(0, |p| p.poll_result),
                operation_result: p.map_or(0, |p| p.operation_result),
                os_error: p.map_or(0, |p| p.os_error),
                close_error: p.map_or(0, |p| p.close_error),
                initial_receive_bytes: p.map_or(0, |p| p.initial_receive_bytes),
                initial_send_bytes: p.map_or(0, |p| p.initial_send_bytes),
                configured_receive_bytes: p.map_or(0, |p| p.configured_receive_bytes),
                configured_send_bytes: p.map_or(0, |p| p.configured_send_bytes),
            }
        });
        Self { data, probes }
    }
    fn snapshot(
        value: &prisena_core::host_api::HdfsReaderTestSnapshot,
    ) -> ReaderJobEvidenceSnapshot<'_> {
        ReaderJobEvidenceSnapshot {
            bytes: &value.bytes,
            kerberos_bytes: &value.kerberos_bytes,
            ipc_bytes: &value.ipc_bytes,
            namenode_channels: value.namenode_channels,
            datanode_attempts: value.datanode_attempts,
            tasks: value.tasks,
            queues: value.queues,
        }
    }
    fn view(&self) -> ReaderJobEvidence<'_> {
        use prisena_core::host_api::{
            HdfsReaderTestEvidenceAvailability as A, HdfsReaderTestOutcome as O,
            HdfsReaderTestPhase as P,
        };
        use tauri::ipc::reader_test_channel_source::ReaderTestPhase as W;
        let v = self.data.metadata();
        ReaderJobEvidence {
            phase: v.phase.map(|phase| match phase {
                P::AfterInitial => W::AfterInitial,
                P::AfterData => W::AfterData,
                P::BeforeFinal => W::BeforeFinal,
                P::C2Isolation => W::C2Isolation,
            }),
            reported: v.availability == A::Reported,
            correlation: v.correlation.as_ref(),
            connection_revision: v.connection_revision.as_ref(),
            bootstrap_digest: v.bootstrap_digest.as_ref(),
            outcome: v.outcome.map(|o| match o {
                O::Done => 1,
                O::Failed => 2,
                O::Closed => 3,
            }),
            failure_code: v.failure_code,
            attempt_plan: v.attempt_plan.map(|p| ReaderJobAttemptPlan {
                original_physical_cap: p.original_physical_cap,
                grant_namenode: p.grant_namenode,
                grant_datanode: p.grant_datanode,
                grant_final: p.grant_final,
            }),
            counters: v.counters.as_ref(),
            observation: v.observation.as_ref().map(|o| ReaderJobObservation {
                binding_digest: &o.binding_digest,
                bootstrap_digest: &o.bootstrap_digest,
                supply_nonce: &o.supply_nonce,
                barrier_nonce: &o.barrier_nonce,
                plan_digest: &o.plan_digest,
                fixture_tag: &o.fixture_tag,
                results: &self.probes,
                live: Self::snapshot(&o.live),
                peak: Self::snapshot(&o.peak),
                attempts_admitted: o.attempts_admitted,
                flags: o.flags,
            }),
            host_reap_observed: v.host_reap_observed,
            withheld_ack_cut: v
                .withheld_ack_cut
                .as_ref()
                .map(|cut| ReaderJobWithheldAckCut {
                    native_submitted_observed: cut.native_submitted_observed,
                    original_cancel_requested: cut.original_cancel_requested,
                    original_live_at_cut: Self::snapshot(&cut.original_live_at_cut),
                }),
        }
    }
}

// The source-only census and genuine payer use these SAME concrete helpers.
// Five Canonical buffers live in State/scratch; the whole Inner/Arc spans and
// exact heap IPC are independently visible, with no handwritten byte mirror.
fn projection_inner_layout() -> Layout {
    Layout::new::<Inner>()
}
fn projection_heap_layout() -> Result<Layout, E> {
    Ok(Layout::new::<[usize; 2]>()
        .extend(projection_inner_layout())
        .map_err(|_| E::CapacityExceeded)?
        .0
        .pad_to_align())
}
fn projection_mutex_layout() -> Result<Layout, E> {
    Layout::from_size_align(MUTEX_CONTROL, 8).map_err(|_| E::CapacityExceeded)
}
fn projection_heap_ipc_bytes() -> usize {
    5 * READER_JOB_UNITS * 2
}

pub(super) fn visit_projection_source_layouts(
    mut emit: impl FnMut(&'static str, Layout, usize, usize),
) -> Result<(), E> {
    emit("projection-inner-working", projection_inner_layout(), 0, 1);
    emit(
        "projection-arc-heap",
        projection_heap_layout()?,
        projection_heap_ipc_bytes(),
        1,
    );
    emit("projection-mutex-backend", projection_mutex_layout()?, 0, 4);
    #[cfg(feature = "hdfs-reader-test-barriers")]
    {
        let [working, view] = evidence_working_layouts();
        emit("evidence-working-copy", working, 0, 1);
        emit("evidence-raw-view-working", view, 0, 1);
    }
    Ok(())
}

#[cfg(test)]
mod projection_state_tests {
    use super::*;
    fn progress(completed: &str) -> Canonical {
        let mut value = Canonical::empty();
        value
            .fill(
                17,
                ReaderJobEvent::Progress {
                    job: "job-real-cache-1",
                    progress: ReaderJobProgress {
                        state: ReaderJobState::Running,
                        phase: Some("capture"),
                        completed: Some(completed),
                        total: Some("100"),
                        current_table: None,
                        current_format: Some("parquet"),
                        acknowledged_rows: None,
                        completed_outputs: None,
                        total_outputs: None,
                    },
                },
            )
            .unwrap();
        value
    }
    #[test]
    fn evidence_arriving_during_progress_offer_remains_due_until_its_own_acceptance() {
        let mut state = State::with_evidence(true);
        let one = progress("1");
        state.observe(&one).unwrap();
        let generation = state.generation;
        // The native offer is outside the state lock. A real source wake may
        // stage final evidence while that older progress offer is still busy.
        let mut final_evidence = Canonical::empty();
        final_evidence
            .fill(
                17,
                ReaderJobEvent::ReaderTestEvidence {
                    job: "job-real-cache-1",
                    evidence: tauri::ipc::reader_test_job::ReaderJobEvidence {
                        phase: Some(
                            tauri::ipc::reader_test_channel_source::ReaderTestPhase::AfterInitial,
                        ),
                        reported: false,
                        correlation: None,
                        connection_revision: None,
                        bootstrap_digest: None,
                        outcome: None,
                        attempt_plan: None,
                        failure_code: None,
                        counters: None,
                        observation: None,
                        host_reap_observed: false,
                        withheld_ack_cut: None,
                    },
                },
            )
            .unwrap();
        state.evidence.copy_from(&final_evidence).unwrap();
        state.evidence_live = true;
        state
            .commit_accepted(false, false, generation, &one)
            .unwrap();
        assert!(state.evidence_live);
        assert!(!state.evidence_queued);
        state
            .commit_accepted(false, true, generation, &one)
            .unwrap();
        assert!(!state.evidence_live);
        assert!(state.evidence_queued);
        assert!(!state.terminal_queued);
    }
    #[test]
    fn full_metadata_reversal_clears_pending_change_and_new_same_value_can_become_changed_again() {
        let one = progress("1");
        let two = progress("2");
        let mut state = State::new();
        state.last.copy_from(&one).unwrap();
        state.last_live = true;
        state.observe(&two).unwrap();
        assert!(state.latest_live);
        let before = state.generation;
        state.observe(&one).unwrap();
        assert!(!state.latest_live);
        assert!(state.generation > before);
        state.last.copy_from(&two).unwrap();
        state.observe(&one).unwrap();
        assert!(state.latest_live);
    }
    #[test]
    fn busy_evidence_flush_leaves_one_wake_for_a_new_terminal() {
        let dirty = OutputWake::default();
        dirty.record(EVIDENCE_DIRTY);
        dirty.record(TERMINAL_DIRTY);
        dirty.delivered(EVIDENCE_DIRTY);
        assert!(dirty.take());
        assert!(!dirty.take());

        dirty.record(TERMINAL_DIRTY);
        dirty.delivered(TERMINAL_DIRTY);
        assert!(!dirty.take());
    }

    #[test]
    fn first_observed_terminal_preserves_full_failure_and_blocks_later_progress_or_terminal() {
        let mut first = Canonical::empty();
        first
            .fill(
                17,
                ReaderJobEvent::Failed {
                    job: "job-real-cache-1",
                    failure: ReaderJobFailure {
                        code: "actual-first",
                        subject: Some("source"),
                        diagnostic: Some(ReaderJobDiagnostic {
                            stage: ReaderJobStage::Execution,
                            message: "first detail",
                            truncated: true,
                        }),
                        detail_omitted: true,
                        timing: Some(ReaderJobTiming([Some(9); 13])),
                        result_available: true,
                    },
                },
            )
            .unwrap();
        let mut second = Canonical::empty();
        second
            .fill(
                17,
                ReaderJobEvent::Canceled {
                    job: "job-real-cache-1",
                    result_available: false,
                },
            )
            .unwrap();
        let mut state = State::new();
        state.observe(&progress("1")).unwrap();
        assert!(state.latest_live);
        state.observe(&first).unwrap();
        assert!(state.terminal_live);
        assert!(!state.latest_live);
        assert!(state.terminal.same_metadata(&first));
        state.observe(&progress("2")).unwrap();
        state.observe(&second).unwrap();
        assert!(state.terminal.same_metadata(&first));
        assert!(!state.latest_live);
    }
}

#[cfg(all(test, feature = "hdfs-reader-test-barriers"))]
mod physical_tests;
