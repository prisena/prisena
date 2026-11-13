//! Inline state in the SAME four original-paid runner slots. No new registry,
//! task, FD, account, pool or polling source. The existing state mutex is also
//! the real close/reuse-versus-write gate.
use super::*;
use crate::host_api::{HdfsReaderTestEcho, HdfsReaderTestPhase};
use prisena_format_plugin_contract::reader_test_barrier as wire;
use prisena_format_plugin_host::hdfs_reader_startup::{
    ReaderTestControlWriter, reader_monotonic_ns,
};

mod evidence;
mod withheld_ack;
pub use evidence::ReaderTestEvidenceData;
pub use withheld_ack::NativeWithheldAckCleanup;
use withheld_ack::WithheldAckState;

pub(super) struct Controller {
    phase: Option<HdfsReaderTestPhase>,
    withhold_dispatch_ack: bool,
    withheld: WithheldAckState,
    correlation: Option<Correlation>,
    fence: Option<super::super::reader_preparation::ReaderPreparationFence>,
    arm: Option<wire::Frame>,
    reached: Option<wire::Frame>,
    writer: Option<ReaderTestControlWriter>,
    wake: Option<Arc<Notify>>,
    delivered: bool,
    delivery_live: bool,
    released: bool,
    channel_adopted: bool,
    release_finance_open: bool,
    release_finance_spent: bool,
    evidence: Option<ReaderTestEvidenceData>,
    evidence_job_submitted: bool,
    evidence_taken: bool,
    evidence_discarded: bool,
}
impl Controller {
    pub(super) fn selected(phase: HdfsReaderTestPhase) -> Self {
        Self::selected_mode(Some(phase), false)
    }
    fn selected_mode(phase: Option<HdfsReaderTestPhase>, withhold_dispatch_ack: bool) -> Self {
        Self {
            phase,
            withhold_dispatch_ack,
            withheld: WithheldAckState::new(),
            correlation: None,
            fence: None,
            arm: None,
            reached: None,
            writer: None,
            wake: None,
            delivered: false,
            delivery_live: false,
            released: false,
            channel_adopted: false,
            release_finance_open: false,
            release_finance_spent: false,
            evidence: None,
            evidence_job_submitted: false,
            evidence_taken: false,
            evidence_discarded: false,
        }
    }
    pub(super) fn selected_with_channel(phase: HdfsReaderTestPhase, channel_adopted: bool) -> Self {
        let mut value = Self::selected(phase);
        value.channel_adopted = channel_adopted;
        value
    }
    pub(super) fn withheld_ack(channel_adopted: bool) -> Self {
        let mut value = Self::selected_mode(None, true);
        value.channel_adopted = channel_adopted;
        value
    }
    pub(super) fn evidence_pending(&self) -> bool {
        self.channel_adopted
            && self.evidence_job_submitted
            && ((self.evidence.is_some()&&!self.evidence_taken&&!self.evidence_discarded)
            // Keep the actual original slot/cleanup POD through the withheld
            // Promise and true source End. A joined task is not that End.
            ||(self.withhold_dispatch_ack&&!self.withheld.recipient_closed))
    }
    pub(super) fn writer_live(&self) -> bool {
        self.writer.is_some()
    }
    pub(super) fn delivery_live(&self) -> bool {
        self.delivery_live
    }
    fn live(&self) -> Result<()> {
        if !self.released
            && self.arm.is_some_and(|a| {
                reader_monotonic_ns().map_or(true, |now| now >= a.hold_deadline_ns)
            })
        {
            Err(ReaderRunnerFailure::Deadline)
        } else {
            Ok(())
        }
    }
}
/// Actual original reference from the accepted SAME Job, without a control or
/// Workbench back-edge. Neither slot number nor a copied identity is authority.
// Cloning this read-only original reference increments only its existing
// original account alias; it owns no delivery guard, runner or controller.
#[derive(Clone)]
pub struct ReaderTestJobRef {
    original: ledger::OperationAccount,
}
impl ReaderTestJobRef {
    pub(crate) fn matches_channel_original(
        &self,
        original: &ledger::NativeReaderTestChannelOriginal,
    ) -> bool {
        original.belongs_to(&self.original)
    }
}
/// One copied POD event. The genuine controller keeps its original owners;
/// delivery is neither release nor actual process/task retirement.
pub struct ReaderTestReached {
    correlation: Correlation,
    reached: wire::Frame,
    _delivery: Option<DeliveryGuard>,
}
struct DeliveryGuard {
    control: ControlArc<RunnerControl>,
}
/// Capability minted only from the actual affine event, never a copied echo,
/// slot index or read-only Job reference. Aliases retain the existing paid
/// control and original task Debt; no new Arc, current or account is created.
pub struct NativeReaderTestResponsePayer {
    control: ControlArc<RunnerControl>,
    task: OriginalReaderHostTask,
    correlation: Correlation,
    reached: wire::Frame,
}
impl NativeReaderTestResponsePayer {
    fn checked_controller<'a>(&self, state: &'a CompletionState) -> Result<&'a Controller> {
        self.task
            .checkpoint()
            .map_err(|_| ReaderRunnerFailure::Canceled)?;
        if state.fault
            || self.control.canceled.load(Ordering::Acquire)
            || !self
                .control
                .payment
                .as_ref()
                .and_then(RunnerPayment::intention_task)
                .is_some_and(|task| task.belongs_to(self.task.original()))
        {
            return Err(ReaderRunnerFailure::Funding);
        }
        let controller = state
            .test_controller
            .as_ref()
            .ok_or(ReaderRunnerFailure::Unavailable)?;
        if !controller.delivered
            || !controller.delivery_live
            || controller.writer.is_none()
            || controller.correlation != Some(self.correlation)
            || controller.reached != Some(self.reached)
        {
            return Err(ReaderRunnerFailure::Funding);
        }
        controller.live()?;
        controller
            .fence
            .as_ref()
            .ok_or(ReaderRunnerFailure::Unavailable)?
            .check()
            .map_err(|_| ReaderRunnerFailure::Canceled)?;
        Ok(controller)
    }
    /// Selected native constructors supply their actual complete Layout and
    /// disjoint IPC share before allocating. This cannot import wire amounts.
    /// Admission stays live-only; held aliases can retire after seal/deadline.
    pub fn reserve_live(
        &self,
        layout: Layout,
        ipc: usize,
    ) -> ledger::BudgetResult<ledger::NativeReaderTestLoan> {
        let state = self.control.state();
        self.checked_controller(&state)
            .map_err(|error| match error {
                ReaderRunnerFailure::Deadline => ledger::BudgetFailure::Deadline,
                ReaderRunnerFailure::Canceled => ledger::BudgetFailure::Closed,
                _ => ledger::BudgetFailure::InvalidClaim,
            })?;
        // The same gate excludes release/retirement while checking this real
        // lineage and reserving the original. A failed debit mutates no input.
        self.task.reserve_reader_test_native(layout, ipc)
    }
    pub fn poison_original(&self) {
        self.task.poison_reader_test_native();
    }
}
impl Drop for DeliveryGuard {
    fn drop(&mut self) {
        // The native sender must retain this real event through every owned
        // script/Info alias, dropping it only AFTER those outer shells free.
        let wake = {
            let mut state = self.control.state();
            if std::thread::panicking() {
                state.fault = true;
                return;
            }
            if let Some(c) = &mut state.test_controller {
                c.delivery_live = false;
            }
            state.drain_waker.take()
        };
        if let Some(wake) = wake {
            wake.wake();
        }
    }
}
impl ReaderTestReached {
    /// Read-only check against the SAME actual Task/source already retained by
    /// this affine event. A copied echo or Job reference cannot pass this gate.
    pub fn matches_channel_original(
        &self,
        original: &ledger::NativeReaderTestChannelOriginal,
    ) -> bool {
        self._delivery
            .as_ref()
            .and_then(|guard| guard.control.payment.as_ref())
            .and_then(RunnerPayment::intention_task)
            .is_some_and(|task| original.matches_actual_task(task))
    }

    pub fn native_response_payer(&self) -> Result<NativeReaderTestResponsePayer> {
        let guard = self
            ._delivery
            .as_ref()
            .ok_or(ReaderRunnerFailure::Unavailable)?;
        let Some(task) = guard
            .control
            .payment
            .as_ref()
            .and_then(RunnerPayment::intention_task)
        else {
            return Err(ReaderRunnerFailure::Funding);
        };
        let payer = NativeReaderTestResponsePayer {
            control: guard.control.clone(),
            task: task.retain(),
            correlation: self.correlation,
            reached: self.reached,
        };
        {
            let state = payer.control.state();
            payer.checked_controller(&state)?;
        }
        Ok(payer)
    }
    pub fn echo(&self) -> HdfsReaderTestEcho {
        let c = self.correlation;
        let f = self.reached;
        HdfsReaderTestEcho {
            correlation: [
                c.launch_nonce,
                c.reader_epoch,
                c.format_worker_epoch,
                c.format_worker_readiness,
                c.job,
                c.connection,
                c.binding,
                c.source,
                c.source_readiness,
                c.witness_fingerprint,
                c.credential_generation,
                c.funding_partition,
            ],
            connection_revision: c.connection_revision.to_be_bytes(),
            phase: match f.phase {
                wire::Phase::AfterInitial => HdfsReaderTestPhase::AfterInitial,
                wire::Phase::AfterData => HdfsReaderTestPhase::AfterData,
                wire::Phase::BeforeFinal => HdfsReaderTestPhase::BeforeFinal,
                wire::Phase::C2Isolation => HdfsReaderTestPhase::C2Isolation,
            },
            bootstrap_digest: f.bootstrap_digest,
            supply_nonce: f.supply_nonce,
            barrier_nonce: f.barrier_nonce,
            range_ordinal: f.range_sequence.to_be_bytes(),
            event_ordinal: f.event_sequence.to_be_bytes(),
            hold_deadline_ns: f.hold_deadline_ns.to_be_bytes(),
        }
    }
}
/// Exact simultaneous local copies for this named source path. This is added
/// to the real runner quote before its ControlArc/Box/closure is constructed.
pub(super) const fn ephemeral_bytes() -> usize {
    std::mem::size_of::<ReaderTestJobRef>()
        + std::mem::size_of::<ReaderTestReached>()
        + 2 * std::mem::size_of::<HdfsReaderTestEcho>()
        + std::mem::size_of::<NativeReaderTestResponsePayer>()
        + std::mem::size_of::<NativeReaderTestReleasePayer>()
        + std::mem::size_of::<ReleaseFinanceGuard>()
        + std::mem::size_of::<ledger::NativeReaderTestLoan>()
        + 2 * std::mem::size_of::<ReaderTestEvidenceData>()
        + std::mem::size_of::<crate::host_api::HdfsReaderTestEvidence>()
        + wire::FRAME_BYTES
}
impl ReaderRunnerContext<'_> {
    pub(crate) fn test_job_reference(
        &self,
        original: &ledger::OperationAccount,
    ) -> Result<Option<ReaderTestJobRef>> {
        self.check_original(original)?;
        let state = self.control.state();
        if state.fault {
            return Err(ReaderRunnerFailure::Canceled);
        }
        Ok(state.test_controller.as_ref().map(|_| ReaderTestJobRef {
            original: original.clone(),
        }))
    }
    pub(crate) fn test_phase(&self) -> Option<wire::Phase> {
        self.control
            .state()
            .test_controller
            .as_ref()
            .and_then(|c| c.phase.map(|phase| phase.wire()))
    }
    pub(crate) fn bind_test_correlation(
        &self,
        original: &ledger::OperationAccount,
        correlation: &Correlation,
        fence: &super::super::reader_preparation::ReaderPreparationFence,
    ) -> Result<()> {
        self.check_original(original)?;
        let mut state = self.control.state();
        if state.fault {
            return Err(ReaderRunnerFailure::Canceled);
        }
        if let Some(c) = &mut state.test_controller {
            if c.correlation.is_some() {
                return Err(ReaderRunnerFailure::Funding);
            }
            c.correlation = Some(*correlation);
            c.fence = Some(fence.retain_for_test_controller());
        }
        Ok(())
    }
    pub(crate) fn register_test_writer(
        &self,
        correlation: &Correlation,
        arm: wire::Frame,
        writer: ReaderTestControlWriter,
    ) -> Result<()> {
        self.checkpoint()?;
        let mut state = self.control.state();
        if state.fault {
            return Err(ReaderRunnerFailure::Canceled);
        }
        let c = state
            .test_controller
            .as_mut()
            .ok_or(ReaderRunnerFailure::Unavailable)?;
        if c.correlation.as_ref() != Some(correlation)
            || c.arm.is_some()
            || c.writer.is_some()
            || arm.kind != wire::Kind::Arm
            || arm.phase != c.phase.ok_or(ReaderRunnerFailure::Unavailable)?.wire()
        {
            return Err(ReaderRunnerFailure::Funding);
        }
        c.arm = Some(arm);
        c.writer = Some(writer);
        c.live()
    }
    pub(crate) fn record_test_reached(
        &self,
        correlation: &Correlation,
        reached: wire::Frame,
    ) -> Result<()> {
        self.checkpoint()?;
        let mut state = self.control.state();
        if state.fault {
            return Err(ReaderRunnerFailure::Canceled);
        }
        let c = state
            .test_controller
            .as_mut()
            .ok_or(ReaderRunnerFailure::Unavailable)?;
        let arm = c.arm.ok_or(ReaderRunnerFailure::Unavailable)?;
        if c.correlation.as_ref() != Some(correlation)
            || c.reached.is_some()
            || c.writer.is_none()
            || reached.kind != wire::Kind::Reached
            || (wire::Frame {
                kind: wire::Kind::Arm,
                range_sequence: 0,
                ..reached
            }) != arm
        {
            return Err(ReaderRunnerFailure::Funding);
        }
        c.reached = Some(reached);
        if let Some(wake) = &c.wake {
            wake.notify_one();
        }
        Ok(())
    }
    pub(crate) fn retire_test_writer(&self, correlation: &Correlation) -> Result<()> {
        let mut state = self.control.state();
        if state.fault {
            return Err(ReaderRunnerFailure::Canceled);
        }
        if let Some(c) = &mut state.test_controller {
            // Partial startup may close before correlation/writer registration.
            if c.writer.is_some() && c.correlation.as_ref() != Some(correlation) {
                return Err(ReaderRunnerFailure::Funding);
            }
            let _writer = c.writer.take();
        }
        Ok(())
    }
    pub(super) fn test_barrier_checkpoint(&self) -> Result<()> {
        let state = self.control.state();
        if state.fault {
            return Err(ReaderRunnerFailure::Canceled);
        }
        if let Some(c) = &state.test_controller {
            c.live()?;
        }
        Ok(())
    }
}
impl HdfsReaderRunners {
    fn test_control(&self, reference: &ReaderTestJobRef) -> Result<ControlArc<RunnerControl>> {
        let registry = self.0.state();
        if registry.fault || registry.closed {
            return Err(ReaderRunnerFailure::Canceled);
        }
        registry
            .slots
            .iter()
            .flatten()
            .find(|c| {
                c.payment
                    .as_ref()
                    .and_then(RunnerPayment::intention_task)
                    .is_some_and(|p| p.belongs_to(&reference.original))
            })
            .cloned()
            .ok_or(ReaderRunnerFailure::Unavailable)
    }
    /// The actual pre-Submitted finance entrance. The read-only reference is
    /// only a lookup: the real fixed slot, actual Intention task, original and
    /// live exclusive gate must all match before a payer scope can open.
    pub fn with_test_channel_adoption<T, E>(
        &self,
        reference: &ReaderTestJobRef,
        build: impl FnOnce(ledger::NativeReaderTestChannelAdoptionPayer) -> std::result::Result<T, E>,
    ) -> Result<std::result::Result<T, E>> {
        let control = self.test_control(reference)?;
        let mut state = control.state();
        if state.fault || control.canceled.load(Ordering::Acquire) {
            return Err(ReaderRunnerFailure::Canceled);
        }
        let task = control
            .payment
            .as_ref()
            .and_then(RunnerPayment::intention_task)
            .filter(|task| task.belongs_to(&reference.original))
            .ok_or(ReaderRunnerFailure::Funding)?;
        task.checkpoint()
            .map_err(|_| ReaderRunnerFailure::Canceled)?;
        let controller = state
            .test_controller
            .as_mut()
            .ok_or(ReaderRunnerFailure::Unavailable)?;
        if controller.channel_adopted || controller.delivered || controller.released {
            return Err(ReaderRunnerFailure::Funding);
        }
        controller.live()?;
        let held_deadline_ns = controller.arm.map(|arm| arm.hold_deadline_ns);
        let scope = task
            .begin_reader_test_channel_finance()
            .map_err(|_| ReaderRunnerFailure::Funding)?;
        let payer = task
            .reader_test_channel_adoption_payer(held_deadline_ns)
            .map_err(|_| ReaderRunnerFailure::Funding)?;
        let result = build(payer);
        drop(scope); // escaped payer can no longer reserve; no new allowance
        if result.is_ok() {
            controller.channel_adopted = true;
        }
        Ok(result)
    }
    pub fn wake_test_watch(&self, reference: &ReaderTestJobRef) -> Result<()> {
        let control = self.test_control(reference)?;
        let state = control.state();
        if state.fault || control.canceled.load(Ordering::Acquire) {
            return Err(ReaderRunnerFailure::Canceled);
        }
        let controller = state
            .test_controller
            .as_ref()
            .ok_or(ReaderRunnerFailure::Unavailable)?;
        controller.live()?;
        if let Some(wake) = &controller.wake {
            wake.notify_one();
        }
        Ok(())
    }
    pub fn bind_test_watch(&self, reference: &ReaderTestJobRef, wake: &Arc<Notify>) -> Result<()> {
        let control = self.test_control(reference)?;
        let mut state = control.state();
        if state.fault || control.canceled.load(Ordering::Acquire) {
            return Err(ReaderRunnerFailure::Canceled);
        }
        let c = state
            .test_controller
            .as_mut()
            .ok_or(ReaderRunnerFailure::Unavailable)?;
        if c.wake.is_some() {
            return Err(ReaderRunnerFailure::Funding);
        }
        // Alias the SAME existing connection watch; no new Notify/task/queue.
        c.wake = Some(Arc::clone(wake));
        if c.reached.is_some() {
            wake.notify_one();
        }
        Ok(())
    }
    pub fn take_test_reached(
        &self,
        reference: &ReaderTestJobRef,
    ) -> Result<Option<ReaderTestReached>> {
        let control = self.test_control(reference)?;
        let mut state = control.state();
        if state.fault || control.canceled.load(Ordering::Acquire) {
            return Err(ReaderRunnerFailure::Canceled);
        }
        let c = state
            .test_controller
            .as_mut()
            .ok_or(ReaderRunnerFailure::Unavailable)?;
        c.live()?;
        if c.delivered {
            return Ok(None);
        }
        let Some(reached) = c.reached else {
            return Ok(None);
        };
        let correlation = c.correlation.ok_or(ReaderRunnerFailure::Funding)?;
        c.delivered = true;
        c.delivery_live = true;
        Ok(Some(ReaderTestReached {
            correlation,
            reached,
            _delivery: Some(DeliveryGuard {
                control: control.clone(),
            }),
        }))
    }
}

/// Constructor/command working span is a distinct original Task obligation.
/// No event DeliveryGuard is needed: the genuine Controller still owns its
/// exact recorded frame/writer after the last native reached alias retires.
struct NativeReleaseWork {
    _expected: HdfsReaderTestEcho,
    _frame: wire::Frame,
    _bytes: [u8; wire::FRAME_BYTES],
    _payer: NativeReaderTestReleasePayer,
}
/// Scoped only by the actual source/window/job/full-echo lookup below. This
/// cannot be constructed from an echo/JobRef/read-only original by a caller.
pub struct NativeReaderTestReleasePayer {
    control: ControlArc<RunnerControl>,
    task: OriginalReaderHostTask,
    correlation: Correlation,
    reached: wire::Frame,
    work: Option<ledger::NativeReaderTestLoan>,
}
impl NativeReaderTestReleasePayer {
    fn checked<'a>(&self, state: &'a CompletionState) -> Result<&'a Controller> {
        if state.fault
            || self.control.canceled.load(Ordering::Acquire)
            || !self
                .control
                .payment
                .as_ref()
                .and_then(RunnerPayment::intention_task)
                .is_some_and(|task| task.same_task(&self.task))
        {
            return Err(ReaderRunnerFailure::Canceled);
        }
        self.task
            .checkpoint()
            .map_err(|_| ReaderRunnerFailure::Canceled)?;
        let c = state
            .test_controller
            .as_ref()
            .ok_or(ReaderRunnerFailure::Unavailable)?;
        // delivery_live is deliberately absent: release is legitimate after
        // the real reached body's final native alias/guard has physically freed.
        if !c.release_finance_open
            || !c.release_finance_spent
            || !c.delivered
            || c.released
            || c.writer.is_none()
            || c.correlation != Some(self.correlation)
            || c.reached != Some(self.reached)
        {
            return Err(ReaderRunnerFailure::Funding);
        }
        c.live()?;
        c.fence
            .as_ref()
            .ok_or(ReaderRunnerFailure::Funding)?
            .check()
            .map_err(|_| ReaderRunnerFailure::Canceled)?;
        Ok(c)
    }
    pub fn reserve_live(
        &self,
        layout: Layout,
        ipc: usize,
    ) -> ledger::BudgetResult<ledger::NativeReaderTestLoan> {
        let state = self.control.state();
        self.checked(&state)
            .map_err(|_| ledger::BudgetFailure::Closed)?;
        self.task.reserve_reader_test_native(layout, ipc)
    }
    pub fn poison_original(&self) {
        self.task.poison_reader_test_native();
    }
    /// Exactly one syscall under the SAME actual close/reuse/writer gate.
    /// Native reply/evaluation runs only AFTER this method's guard is gone.
    pub fn try_release(&self, abort: bool) -> Result<()> {
        let mut state = self.control.state();
        let result = (|| {
            self.checked(&state)?;
            let c = state
                .test_controller
                .as_mut()
                .ok_or(ReaderRunnerFailure::Unavailable)?;
            // The complete source frame working span was paid BEFORE this
            // stack buffer or encode. No native input is decoded into it.
            if self.work.is_none() {
                return Err(ReaderRunnerFailure::Funding);
            }
            let mut bytes = [0; wire::FRAME_BYTES];
            wire::Frame {
                kind: if abort {
                    wire::Kind::Abort
                } else {
                    wire::Kind::Release
                },
                ..self.reached
            }
            .encode(&mut bytes)
            .map_err(|_| ReaderRunnerFailure::Funding)?;
            let writer = c.writer.as_mut().ok_or(ReaderRunnerFailure::Unavailable)?;
            // SAFETY: real fixed-slot mutex excludes writer retirement/reuse.
            // Exact stored full echo, deadline, fence and same Task were checked.
            unsafe { writer.try_send_exact(&bytes) }.map_err(|_| ReaderRunnerFailure::Runtime)?;
            c.released = true;
            Ok(())
        })();
        if result.is_err() || abort {
            self.control.canceled.store(true, Ordering::Release);
        }
        result
    }
}
struct ReleaseFinanceGuard(ControlArc<RunnerControl>);
impl Drop for ReleaseFinanceGuard {
    fn drop(&mut self) {
        let mut state = self.0.state();
        if let Some(c) = state.test_controller.as_mut() {
            c.release_finance_open = false;
        }
        if std::thread::panicking() {
            state.fault = true;
            self.0.canceled.store(true, Ordering::Release);
        }
    }
}
impl HdfsReaderRunners {
    /// Exact borrowed echo matching happens before finance and before ANY owned
    /// input decode. `reply=false` is a sealed duplicate/foreign-source refusal;
    /// it must never fall through to ordinary input decode or a second Task.
    pub(crate) fn with_test_release_input<T>(
        &self,
        reference: &ReaderTestJobRef,
        matches_echo: impl FnOnce(&HdfsReaderTestEcho) -> bool,
        build: impl FnOnce(Option<&NativeReaderTestReleasePayer>, bool) -> T,
    ) -> Result<T> {
        let control = self.test_control(reference)?;
        let mut state = control.state();
        let blocked = state.fault || control.canceled.load(Ordering::Acquire);
        let task = control
            .payment
            .as_ref()
            .and_then(RunnerPayment::intention_task)
            .filter(|task| task.belongs_to(&reference.original))
            .ok_or(ReaderRunnerFailure::Funding)?;
        let c = state
            .test_controller
            .as_mut()
            .ok_or(ReaderRunnerFailure::Unavailable)?;
        let actual = ReaderTestReached {
            correlation: c.correlation.ok_or(ReaderRunnerFailure::Funding)?,
            reached: c.reached.ok_or(ReaderRunnerFailure::Unavailable)?,
            _delivery: None,
        };
        if !c.delivered || !matches_echo(&actual.echo()) || c.release_finance_spent || c.released {
            drop(state);
            return Ok(build(None, false));
        }
        c.release_finance_spent = true;
        c.release_finance_open = true;
        // Guard storage was already included in the original pre-constructor
        // controller ephemeral quote. Keep it across reservation/refusal/panic.
        let guard = ReleaseFinanceGuard(control.clone());
        let admitted = !blocked
            && task.checkpoint().is_ok()
            && c.live().is_ok()
            && c.fence.as_ref().is_some_and(|fence| fence.check().is_ok())
            && c.writer.is_some();
        // This SAME actual task is known under its real Controller gate. Pay
        // the whole new command/Payer/frame working span BEFORE constructing
        // that payer or copying any owned input/response control value.
        let work = if admitted {
            task.reserve_reader_test_native(Layout::new::<NativeReleaseWork>(), wire::FRAME_BYTES)
                .ok()
        } else {
            None
        };
        let payer = work.map(|work| NativeReaderTestReleasePayer {
            control: control.clone(),
            task: task.retain(),
            correlation: actual.correlation,
            reached: actual.reached,
            work: Some(work),
        });
        drop(state);
        let result = build(payer.as_ref(), true);
        drop(payer);
        drop(guard);
        Ok(result)
    }
}

#[cfg(test)]
mod native_payer_tests {
    use super::*;
    #[test]
    fn copied_echo_without_real_affine_delivery_cannot_mint_payer() {
        let copied = ReaderTestReached {
            correlation: Correlation {
                launch_nonce: [1; 32],
                reader_epoch: [2; 32],
                format_worker_epoch: [3; 32],
                format_worker_readiness: [4; 32],
                job: [5; 32],
                connection: [6; 32],
                binding: [7; 32],
                source: [8; 32],
                source_readiness: [9; 32],
                witness_fingerprint: [10; 32],
                credential_generation: [11; 32],
                funding_partition: [12; 32],
                connection_revision: 1,
            },
            reached: wire::Frame {
                kind: wire::Kind::Reached,
                phase: wire::Phase::BeforeFinal,
                bootstrap_digest: [1; 32],
                supply_nonce: [2; 32],
                barrier_nonce: [3; 32],
                range_sequence: 9,
                event_sequence: 1,
                hold_deadline_ns: 60_000_000_000,
            },
            _delivery: None,
        };
        assert!(matches!(
            copied.native_response_payer(),
            Err(ReaderRunnerFailure::Unavailable)
        ));
    }
}
