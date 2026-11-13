//! Data-only test coordination on the same original runner/control. No wait,
//! payer, new Scope, queue, task or receipt is created by this module.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeWithheldAckCleanup {
    Inactive,
    Pending,
    Confirmed {
        succeeded_observed: bool,
        request: [u8; 8],
        original_live_at_released_confirmation:
            crate::host_api::HdfsReaderTestOriginalAccountSnapshot,
    },
    Unknown,
}
pub(super) struct WithheldAckState {
    cut_seen: bool,
    terminal_retired: bool,
    pub(super) recipient_closed: bool,
    cancel_requested: bool,
    original_live_at_cut: Option<ledger::Live>,
    cleanup: NativeWithheldAckCleanup,
}
impl WithheldAckState {
    pub(super) const fn new() -> Self {
        Self {
            cut_seen: false,
            terminal_retired: false,
            recipient_closed: false,
            cancel_requested: false,
            original_live_at_cut: None,
            cleanup: NativeWithheldAckCleanup::Pending,
        }
    }
}
impl ReaderRunnerContext<'_> {
    pub(crate) fn withheld_ack_requested(&self) -> bool {
        self.control
            .state()
            .test_controller
            .as_ref()
            .is_some_and(|c| c.withhold_dispatch_ack)
    }
    pub(crate) fn withheld_ack_signal(
        &self,
    ) -> &prisena_format_plugin_host::NativeMetadataLifecycleSignal {
        &self.control.withheld_signal
    }
    pub(crate) fn withheld_ack_changed(&self) -> &Notify {
        self.control.changed()
    }
    /// Data only. The sole caller must first validate the actual opaque Host
    /// Released confirmation against this same accepted Job and original.
    pub(crate) fn withheld_ack_cleanup_confirmed(
        &self,
        succeeded_observed: bool,
        request: [u8; 8],
        original_live_at_released_confirmation: crate::host_api::HdfsReaderTestOriginalAccountSnapshot,
    ) -> Result<()> {
        let mut state = self.control.state();
        let c = state
            .test_controller
            .as_mut()
            .ok_or(ReaderRunnerFailure::Unavailable)?;
        c.confirm_cleanup(
            succeeded_observed,
            request,
            original_live_at_released_confirmation,
        )?;
        drop(state);
        self.control.changed().notify_waiters();
        Ok(())
    }
    pub(crate) fn withheld_ack_cleanup_unknown(&self) {
        let mut state = self.control.state();
        if let Some(c) = state.test_controller.as_mut()
            && c.withhold_dispatch_ack
        {
            c.withheld.cleanup = NativeWithheldAckCleanup::Unknown;
        }
        drop(state);
        self.control.changed().notify_waiters();
    }
}
impl HdfsReaderRunners {
    fn withheld_control(
        &self,
        original: &ledger::NativeReaderTestChannelOriginal,
    ) -> Option<ControlArc<RunnerControl>> {
        self.0
            .state()
            .slots
            .iter()
            .flatten()
            .find(|c| {
                c.payment
                    .as_ref()
                    .and_then(RunnerPayment::intention_task)
                    .is_some_and(|task| original.matches_actual_task(task))
            })
            .cloned()
    }
    /// Called only by the actual authorized CF source immediately AFTER its
    /// genuine Submitted evaluation/commit completed and before success ACK.
    pub fn post_submitted_withheld_ack_cut(
        &self,
        original: &ledger::NativeReaderTestChannelOriginal,
    ) -> Result<()> {
        let control = self
            .withheld_control(original)
            .ok_or(ReaderRunnerFailure::Unavailable)?;
        let mut state = control.state();
        if state.fault {
            return Err(ReaderRunnerFailure::Runtime);
        }
        let c = state
            .test_controller
            .as_mut()
            .ok_or(ReaderRunnerFailure::Unavailable)?;
        if !c.withhold_dispatch_ack || !c.evidence_job_submitted || c.withheld.cut_seen {
            return Err(ReaderRunnerFailure::Funding);
        }
        let task = control
            .payment
            .as_ref()
            .and_then(RunnerPayment::intention_task)
            .ok_or(ReaderRunnerFailure::Funding)?;
        c.withheld.original_live_at_cut = Some(task.original().snapshot().live);
        c.withheld.cut_seen = true;
        c.withheld.cancel_requested = true;
        control.withheld_signal.mark_cut();
        drop(state);
        // Same existing cancel path closes the original and wakes its real
        // producer. This is not a stopped/joined/result-discard confirmation.
        control.request_native_metadata_cancel();
        control.changed().notify_waiters();
        Ok(())
    }
    pub fn mark_withheld_ack_terminal_retired(
        &self,
        original: &ledger::NativeReaderTestChannelOriginal,
    ) -> Result<()> {
        let control = self
            .withheld_control(original)
            .ok_or(ReaderRunnerFailure::Unavailable)?;
        let mut state = control.state();
        let c = state
            .test_controller
            .as_mut()
            .ok_or(ReaderRunnerFailure::Unavailable)?;
        if !c.withhold_dispatch_ack || !c.withheld.cut_seen {
            return Err(ReaderRunnerFailure::Funding);
        }
        c.withheld.terminal_retired = true;
        control.withheld_signal.mark_terminal_or_closed();
        drop(state);
        control.changed().notify_waiters();
        Ok(())
    }
    pub fn mark_withheld_ack_recipient_closed(
        &self,
        original: &ledger::NativeReaderTestChannelOriginal,
    ) {
        let Some(control) = self.withheld_control(original) else {
            return;
        };
        let mut state = control.state();
        let selected = if let Some(c) = state.test_controller.as_mut() {
            if c.withhold_dispatch_ack {
                c.withheld.recipient_closed = true;
                control.withheld_signal.mark_terminal_or_closed();
                true
            } else {
                false
            }
        } else {
            false
        };
        drop(state);
        if selected {
            control.request_native_metadata_cancel();
            control.changed().notify_waiters();
        }
    }
    pub fn withheld_ack_cleanup_status(
        &self,
        original: &ledger::NativeReaderTestChannelOriginal,
    ) -> NativeWithheldAckCleanup {
        let Some(control) = self.withheld_control(original) else {
            return NativeWithheldAckCleanup::Inactive;
        };
        let state = control.state();
        state
            .test_controller
            .as_ref()
            .filter(|c| c.withhold_dispatch_ack)
            .map_or(NativeWithheldAckCleanup::Inactive, |c| c.withheld.cleanup)
    }
}

impl Controller {
    // POD recording only. Actual opaque same-Job proof is checked by the sole
    // native_cleanup caller, not minted by this state helper or its tests.
    fn confirm_cleanup(
        &mut self,
        succeeded_observed: bool,
        request: [u8; 8],
        original_live_at_released_confirmation:crate::host_api::HdfsReaderTestOriginalAccountSnapshot,
    ) -> Result<()> {
        if request == [0; 8]
            || !self.withhold_dispatch_ack
            || !self.evidence_job_submitted
            || !matches!(self.withheld.cleanup, NativeWithheldAckCleanup::Pending)
            || !(self.withheld.cut_seen || self.withheld.recipient_closed)
        {
            return Err(ReaderRunnerFailure::Funding);
        }
        self.withheld.cleanup = NativeWithheldAckCleanup::Confirmed {
            succeeded_observed,
            request,
            original_live_at_released_confirmation,
        };
        Ok(())
    }
    pub(super) fn withheld_ack_cut_metadata(
        &self,
    ) -> Option<crate::host_api::HdfsReaderTestWithheldAckCut> {
        use crate::host_api::{
            HdfsReaderTestSnapshot as Snapshot, HdfsReaderTestWithheldAckCode as Code,
            HdfsReaderTestWithheldAckCut as Cut,
        };
        if !self.withhold_dispatch_ack || !self.withheld.cut_seen {
            return None;
        }
        let live = self.withheld.original_live_at_cut?;
        Some(Cut {
            mode: Code::PostSubmittedWithheldAck,
            native_submitted_observed: true,
            original_cancel_requested: self.withheld.cancel_requested,
            original_live_at_cut: Snapshot {
                bytes: (live.bytes as u64).to_be_bytes(),
                kerberos_bytes: (live.kerberos_bytes as u64).to_be_bytes(),
                ipc_bytes: (live.ipc_bytes as u64).to_be_bytes(),
                namenode_channels: live.nn_channels.try_into().ok()?,
                datanode_attempts: live.dn_attempts.try_into().ok()?,
                tasks: live.tasks.try_into().ok()?,
                queues: live.queued_operations.try_into().ok()?,
            },
        })
    }
}

#[cfg(test)]
mod cleanup_recording_tests {
    use super::*;
    fn sample() -> crate::host_api::HdfsReaderTestOriginalAccountSnapshot {
        crate::host_api::HdfsReaderTestOriginalAccountSnapshot {
            live: [[255; 8]; 12],
            admission_closed: true,
            accounting_fault: true,
        }
    }
    #[test]
    fn recording_refuses_unsubmitted_uncut_zero_and_repeated_confirmations() {
        let mut c = Controller::withheld_ack(true);
        assert!(
            c.confirm_cleanup(false, 1u64.to_be_bytes(), sample())
                .is_err()
        );
        c.evidence_job_submitted = true;
        assert!(
            c.confirm_cleanup(false, 1u64.to_be_bytes(), sample())
                .is_err()
        );
        c.withheld.cut_seen = true;
        assert!(c.confirm_cleanup(false, [0; 8], sample()).is_err());
        assert!(matches!(
            c.withheld.cleanup,
            NativeWithheldAckCleanup::Pending
        ));
        c.confirm_cleanup(true, u64::MAX.to_be_bytes(), sample())
            .unwrap();
        assert_eq!(
            c.withheld.cleanup,
            NativeWithheldAckCleanup::Confirmed {
                succeeded_observed: true,
                request: u64::MAX.to_be_bytes(),
                original_live_at_released_confirmation: sample()
            }
        );
        assert!(
            c.confirm_cleanup(false, 2u64.to_be_bytes(), sample())
                .is_err()
        );
        c.withheld.cleanup = NativeWithheldAckCleanup::Unknown;
        assert!(
            c.confirm_cleanup(false, 2u64.to_be_bytes(), sample())
                .is_err()
        );
        assert_eq!(c.withheld.cleanup, NativeWithheldAckCleanup::Unknown);
    }
}
