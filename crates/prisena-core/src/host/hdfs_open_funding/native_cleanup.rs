//! Confirmed cleanup on the SAME already registered metadata intention task.
//! The lifecycle bank was issued before Submit; no post-cancel admission,
//! new task, Scope, account, descriptor or source read is introduced here.
use super::*;
use crate::connection_registry::hdfs_access::reader_runner::ReaderRunnerContext;
use crate::hdfs_account::reading::OriginalReaderHostTask;
use prisena_format_plugin_host::NativeMetadataLifecyclePhase as Phase;
use std::{mem::ManuallyDrop, time::Duration};

struct Working {
    deadline: Instant,
    remaining: Duration,
    ack_prepared: bool,
    original_snapshot: Option<crate::hdfs_account::OperationSnapshot>,
    original_observation: Option<crate::host_api::HdfsReaderTestOriginalAccountSnapshot>,
}
pub(super) struct NativeMetadataCleanupPlan {
    original: ManuallyDrop<Option<OriginalReaderHostTask>>,
    payment: ManuallyDrop<Option<Permit>>,
    deadline: Instant,
}
impl NativeMetadataCleanupPlan {
    /// Must run before Submit, while the genuine original still admits work.
    /// Later cleanup borrows only this issued ticket and the preinstalled Host
    /// native event bank; it does not mint a replacement after cancellation.
    pub(super) fn prepare(task: &OriginalReaderHostTask) -> Result<Self, SelectedHostError> {
        let bytes = selected_layouts()
            .into_iter()
            .try_fold(0usize, |n, layout| n.checked_add(layout.size()))
            .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let payment = task
            .original()
            .reserve_owned(bytes)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let deadline = task
            .deadline()
            .checked_add(Duration::from_secs(5))
            .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        Ok(Self {
            original: ManuallyDrop::new(Some(task.retain())),
            payment: ManuallyDrop::new(Some(payment)),
            deadline,
        })
    }
    pub(super) fn original_account(&self) -> &OperationAccount {
        self.original
            .as_ref()
            .expect("issued same cleanup task")
            .original()
    }
    pub(super) fn finish(
        &self,
        owner: &Workbench,
        job: &HostJobHold,
        context: &ReaderRunnerContext<'_>,
        ack_prepared: bool,
    ) -> Result<(), SelectedHostError> {
        let task = self
            .original
            .as_ref()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        if !context.withheld_ack_requested() {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        let mut work = Working {
            deadline: self.deadline,
            remaining: Duration::ZERO,
            ack_prepared,
            original_snapshot: None,
            original_observation: None,
        };
        // This original's actual work may already be canceled or terminal.
        // Finish the descriptive evidence before waiting for its real native
        // generation; otherwise waiting here would hide the missing report.
        context.finish_test_evidence_if_missing();
        let _ = owner.signal_native_hdfs_reader_test_reached(task.original());
        if work.ack_prepared {
            for phase in [Phase::Cut, Phase::TerminalOrClosed] {
                work.remaining = work
                    .deadline
                    .checked_duration_since(Instant::now())
                    .ok_or_else(|| funding_error(SelectedHostErrorCode::OperationInFlight))?;
                job.native_wait_metadata_lifecycle(
                    context.withheld_ack_signal(),
                    context.withheld_ack_changed(),
                    phase,
                    work.remaining,
                )
                .map_err(native_worker_error)?;
            }
        }
        work.remaining = work
            .deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OperationInFlight))?;
        let proof = job
            .native_release_confirmed(work.remaining)
            .map_err(native_worker_error)?;
        if !proof.is_for_job(job) {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        // Only the actual opaque same-Job response, never a queued Release,
        // terminal snapshot or cancellation boolean, reaches this setter.
        if work.ack_prepared {
            // Genuine production original, outside the RunnerControl state lock.
            // Confirmation/Source/End still own real debt at this exact cut.
            work.original_snapshot = Some(task.original().snapshot());
            work.original_observation = Some(
                crate::host_api::HdfsReaderTestOriginalAccountSnapshot::from_original(
                    work.original_snapshot
                        .as_ref()
                        .expect("actual original sample"),
                ),
            );
            context
                .withheld_ack_cleanup_confirmed(
                    proof.succeeded_observed_before_release(),
                    proof.request_ordinal().to_be_bytes(),
                    work.original_observation
                        .take()
                        .expect("same original sample"),
                )
                .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
            let _ = owner.signal_native_hdfs_reader_test_reached(task.original());
        }
        drop(proof); // its actual POD/Weak/Scope end before its original loan
        Ok(())
    }
}
impl Drop for NativeMetadataCleanupPlan {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        } // unknown whole issued debt held
        // Safe MD consumption does not require an unsafe-code exception in
        // the pure Host funding module.
        drop(ManuallyDrop::into_inner(std::mem::replace(
            &mut self.original,
            ManuallyDrop::new(None),
        )));
        drop(ManuallyDrop::into_inner(std::mem::replace(
            &mut self.payment,
            ManuallyDrop::new(None),
        )));
    }
}
pub(crate) fn selected_layouts() -> [Layout; 4] {
    [
        Layout::new::<NativeMetadataCleanupPlan>(),
        Layout::new::<Working>(),
        Layout::new::<Result<(), SelectedHostError>>(),
        Layout::new::<crate::host_api::HdfsReaderTestOriginalAccountSnapshot>(),
    ]
}
