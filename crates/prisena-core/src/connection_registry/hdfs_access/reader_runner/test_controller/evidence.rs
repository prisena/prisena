//! Descriptive same-original final facts; no method creates funding or Source.
use super::*;
use crate::host_api::{
    HdfsReaderTestAttemptPlan, HdfsReaderTestEvidence,
    HdfsReaderTestEvidenceAvailability as Availability, HdfsReaderTestObservation,
    HdfsReaderTestOutcome, HdfsReaderTestSnapshot,
};
use prisena_format_plugin_contract::{
    hdfs_reader_source::{ReaderCounters, ReaderOutcome},
    reader_test_observation::{self as observation, Observation},
};
use prisena_format_plugin_host::hdfs_reader_startup::ReaderTestReapEvidence;

/// Copying these already-recorded values conveys no writer, payer or receipt.
/// The native source separately retains its actual pre-Submitted original.
#[derive(Clone, Copy)]
pub struct ReaderTestEvidenceData {
    value: HdfsReaderTestEvidence,
}
impl ReaderTestEvidenceData {
    pub fn metadata(&self) -> &HdfsReaderTestEvidence {
        &self.value
    }
}
fn correlation(value: Correlation) -> [[u8; 32]; 12] {
    [
        value.launch_nonce,
        value.reader_epoch,
        value.format_worker_epoch,
        value.format_worker_readiness,
        value.job,
        value.connection,
        value.binding,
        value.source,
        value.source_readiness,
        value.witness_fingerprint,
        value.credential_generation,
        value.funding_partition,
    ]
}
fn snapshot(value: observation::Snapshot) -> HdfsReaderTestSnapshot {
    HdfsReaderTestSnapshot {
        bytes: value.bytes.to_be_bytes(),
        kerberos_bytes: value.kerberos_bytes.to_be_bytes(),
        ipc_bytes: value.ipc_bytes.to_be_bytes(),
        namenode_channels: value.namenode_channels,
        datanode_attempts: value.datanode_attempts,
        tasks: value.tasks,
        queues: value.queues,
    }
}
fn observed(value: Observation) -> HdfsReaderTestObservation {
    HdfsReaderTestObservation {
        binding_digest: value.binding_digest,
        bootstrap_digest: value.bootstrap_digest,
        supply_nonce: value.supply_nonce,
        barrier_nonce: value.barrier_nonce,
        plan_digest: value.plan_digest,
        fixture_tag: value.fixture_tag,
        results: value.results,
        live: snapshot(value.live),
        peak: snapshot(value.peak),
        attempts_admitted: value.attempts_admitted,
        flags: value.flags,
    }
}
fn counters(c: ReaderCounters) -> [[u8; 8]; 25] {
    [
        c.legacy_nn_connections_assigned,
        c.legacy_nn_calls_assigned,
        c.legacy_nn_stream_assigned,
        c.legacy_nn_logical_assigned,
        c.legacy_nn_logical_admitted,
        c.nn_calls_admitted,
        c.nn_logical_delivered,
        c.nn_stream_sent,
        c.nn_stream_received,
        c.matching_nn_calls_assigned,
        c.matching_nn_attempts_assigned,
        c.matching_nn_stream_assigned,
        c.matching_dn_segments_assigned,
        c.matching_dn_attempts_assigned,
        c.matching_dn_decoded_assigned,
        c.matching_dn_stream_assigned,
        c.dn_attempts_admitted,
        c.dn_decoded_admitted,
        c.dn_validated,
        c.dn_quarantine,
        c.dn_stream_sent,
        c.dn_stream_received,
        c.ipc_admitted,
        c.ipc_sent_before_report,
        c.ipc_received,
    ]
    .map(u64::to_be_bytes)
}
fn unavailable(c: &Controller) -> ReaderTestEvidenceData {
    ReaderTestEvidenceData {
        value: HdfsReaderTestEvidence {
            phase: c.phase,
            availability: Availability::Unavailable,
            correlation: c.correlation.map(correlation),
            connection_revision: c.correlation.map(|c| c.connection_revision.to_be_bytes()),
            bootstrap_digest: c.arm.map(|a| a.bootstrap_digest),
            outcome: None,
            failure_code: None,
            attempt_plan: None,
            counters: None,
            observation: None,
            host_reap_observed: false,
            withheld_ack_cut: None,
        },
    }
}
fn finish_missing(c: &mut Controller) -> bool {
    if !c.channel_adopted
        || !c.evidence_job_submitted
        || c.evidence_discarded
        || c.evidence_taken
        || c.evidence.is_some()
    {
        return false;
    }
    c.evidence = Some(unavailable(c));
    true
}
impl ReaderRunnerContext<'_> {
    /// Historical real native ACK only; cancellation cannot un-accept that Job.
    pub(crate) fn mark_test_evidence_job_submitted(
        &self,
        original: &ledger::OperationAccount,
    ) -> Result<()> {
        if std::thread::current().id() != self.thread
            || self.handle.id() != self.runtime
            || Handle::try_current().map(|h| h.id()).ok() != Some(self.runtime)
            || !self
                .control
                .payment
                .as_ref()
                .and_then(RunnerPayment::intention_task)
                .is_some_and(|task| task.belongs_to(original))
        {
            return Err(ReaderRunnerFailure::Funding);
        }
        let mut state = self.control.state();
        if let Some(c) = state.test_controller.as_mut() {
            if c.evidence_job_submitted {
                return Err(ReaderRunnerFailure::Funding);
            }
            c.evidence_job_submitted = true;
        }
        Ok(())
    }

    /// Accept only the opaque Host view minted after actual waitpid, empty
    /// process-group verification and endpoint/process owner destruction.
    pub(crate) fn record_test_reap_evidence(
        &self,
        actual: &ReaderTestReapEvidence<'_>,
    ) -> Result<()> {
        if std::thread::current().id() != self.thread || self.handle.id() != self.runtime {
            return Err(ReaderRunnerFailure::Runtime);
        }
        let mut state = self.control.state();
        let Some(c) = state.test_controller.as_mut() else {
            return Ok(());
        };
        if !c.channel_adopted || !c.evidence_job_submitted || c.evidence_discarded {
            return Ok(());
        }
        let expected = c.correlation.ok_or(ReaderRunnerFailure::Funding)?;
        if expected != *actual.correlation() || c.evidence.is_some() || c.evidence_taken {
            return Err(ReaderRunnerFailure::Funding);
        }
        let observation = actual.observation();
        if c.phase.is_some() {
            let arm = c.arm.ok_or(ReaderRunnerFailure::Funding)?;
            if arm.bootstrap_digest != actual.bootstrap_digest()
                || observation.is_some_and(|o| {
                    o.bootstrap_digest != arm.bootstrap_digest
                        || o.supply_nonce != arm.supply_nonce
                        || o.barrier_nonce != arm.barrier_nonce
                })
            {
                return Err(ReaderRunnerFailure::Funding);
            }
        } else if !c.withhold_dispatch_ack || c.arm.is_some() || observation.is_some() {
            // Native withheld-ACK mode has no Reader Arm/probe. Its report is
            // still an actual opaque Host Reap with exact immutable correlation.
            return Err(ReaderRunnerFailure::Funding);
        }
        let report = actual.report();
        let plan = actual.attempt_plan();
        c.evidence = Some(ReaderTestEvidenceData {
            value: HdfsReaderTestEvidence {
                phase: c.phase,
                availability: Availability::Reported,
                correlation: Some(correlation(expected)),
                connection_revision: Some(expected.connection_revision.to_be_bytes()),
                bootstrap_digest: Some(actual.bootstrap_digest()),
                outcome: Some(match report.outcome {
                    ReaderOutcome::Done => HdfsReaderTestOutcome::Done,
                    ReaderOutcome::Failed => HdfsReaderTestOutcome::Failed,
                    ReaderOutcome::Closed => HdfsReaderTestOutcome::Closed,
                }),
                failure_code: report.failure.map(|f| f as u16),
                attempt_plan: Some(HdfsReaderTestAttemptPlan {
                    original_physical_cap: plan.original_physical_cap,
                    grant_namenode: plan.grant_namenode,
                    grant_datanode: plan.grant_datanode,
                    grant_final: plan.grant_final,
                }),
                counters: Some(counters(report.counters)),
                observation: observation.map(observed),
                host_reap_observed: true,
                withheld_ack_cut: None,
            },
        });
        let wake = c.wake.as_ref().cloned();
        drop(state);
        if let Some(wake) = wake {
            wake.notify_one();
        }
        Ok(())
    }
    /// Missing/failed startup is not a report, a fake Job or a zero/reap fact.
    /// A known closed native source discards this POD instead of blocking drain.
    pub(crate) fn finish_test_evidence_if_missing(&self) {
        let mut state = self.control.state();
        let Some(c) = state.test_controller.as_mut() else {
            return;
        };
        if !finish_missing(c) {
            return;
        }
        let wake = c.wake.as_ref().cloned();
        drop(state);
        if let Some(wake) = wake {
            wake.notify_one();
        }
    }
}
impl HdfsReaderRunners {
    /// Read-only metadata lookup remains valid after admission cancellation or
    /// deadline. It matches the actual original Task, never a renderer Job ID.
    pub fn take_test_evidence_for_original(
        &self,
        original: &ledger::NativeReaderTestChannelOriginal,
    ) -> Result<Option<ReaderTestEvidenceData>> {
        let control = {
            let registry = self.0.state();
            registry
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
        };
        let Some(control) = control else {
            return Ok(None);
        };
        let mut state = control.state();
        let Some(c) = state.test_controller.as_mut() else {
            return Ok(None);
        };
        if !c.channel_adopted || c.evidence_taken || c.evidence_discarded {
            return Ok(None);
        }
        let Some(mut value) = c.evidence.take() else {
            return Ok(None);
        };
        // The source cut may happen after an earlier actual Report. Merge only
        // this bounded historical trace at delivery; never alter Done/counters.
        value.value.withheld_ack_cut = c.withheld_ack_cut_metadata();
        c.evidence_taken = true;
        let wake = state.drain_waker.take();
        drop(state);
        if let Some(wake) = wake {
            wake.wake();
        }
        Ok(Some(value))
    }
    /// No accepted recipient/closed Window cancels only unused descriptive POD.
    /// Native aliases retain their independently prepaid original loans.
    pub fn discard_test_evidence_for_original(
        &self,
        original: &ledger::NativeReaderTestChannelOriginal,
    ) {
        let control = {
            let registry = self.0.state();
            registry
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
        };
        let Some(control) = control else {
            return;
        };
        let mut state = control.state();
        if let Some(c) = state.test_controller.as_mut() {
            c.evidence_discarded = true;
            c.evidence.take();
        }
        let wake = state.drain_waker.take();
        drop(state);
        if let Some(wake) = wake {
            wake.wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_actual_report_preserves_unavailable_without_zero_counters_or_reap() {
        let c = Controller::selected(HdfsReaderTestPhase::AfterInitial);
        let actual = unavailable(&c).value;
        assert_eq!(actual.availability, Availability::Unavailable);
        assert!(
            actual.correlation.is_none() && actual.counters.is_none() && actual.outcome.is_none()
        );
        assert!(actual.observation.is_none() && !actual.host_reap_observed);
    }
    #[test]
    fn accepted_job_survives_native_ack_delivery_failure_and_released_admission_until_real_close() {
        // State-machine fixture only: actual production mark is private and is
        // called immediately after Host/Worker Job acceptance, before UI ACK.
        let mut c = Controller::selected_with_channel(HdfsReaderTestPhase::AfterInitial, true);
        assert!(!finish_missing(&mut c));
        assert!(!c.evidence_pending());
        c.evidence_job_submitted = true; // immutable accepted history in this finite fixture
        c.released = true; // no active admission/writer remains after failed UI delivery
        assert!(finish_missing(&mut c));
        assert!(c.evidence_pending());
        assert_eq!(
            c.evidence.unwrap().metadata().availability,
            Availability::Unavailable
        );
        assert!(c.evidence_job_submitted); // cancellation/delivery failure never un-accepts
        c.evidence_discarded = true;
        c.evidence.take();
        assert!(!c.evidence_pending());
        assert!(c.evidence_job_submitted);
    }
    #[test]
    fn all_actual_counter_values_keep_source_order_and_exact_u64_bits() {
        let c = ReaderCounters {
            legacy_nn_connections_assigned: 1,
            ipc_received: u64::MAX,
            ..ReaderCounters::default()
        };
        let values = counters(c);
        assert_eq!(values[0], 1_u64.to_be_bytes());
        assert_eq!(values[24], u64::MAX.to_be_bytes());
        assert_eq!(values[1], [0; 8]);
    }
}
