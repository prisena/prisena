//! Same actual pending/Open/Job close fact, never a new registry/queue/task.
use super::*;
use crate::hdfs_account::{
    NativeReaderTestChannelAdoptionPayer, NativeReaderTestChannelOriginal, NativeReaderTestLoan,
};
/// Source-native preowned signal. request_close MUST only set its atomic flag
/// and signal/wake the same actual CFSource: no locks, Root/payer access, IO or
/// deep Drop. It may be called while actual WB/funding state is fenced.
pub trait NativeHdfsMetadataCloseSignal: Send + Sync + 'static {
    fn original(&self) -> &NativeReaderTestChannelOriginal;
    fn as_any(&self) -> &dyn std::any::Any;
    /// Same original Controller recorded a genuine reached fact. Signal only;
    /// actual Source takes its affine guard after acquiring its existing slot.
    /// Keep this pure notification method stable across crate feature unification;
    /// its actual Controller caller and admission remain barrier-feature gated.
    fn request_reached(&self);
    fn request_close(&self);
    fn poison_original(&self);
    /// Actual Box free, then all captured aliases, finally its independent loan.
    fn destroy(self: Box<Self>);
}
struct Inner {
    signal: Option<Box<dyn NativeHdfsMetadataCloseSignal>>,
    fee: Option<NativeReaderTestLoan>,
}
impl Drop for Inner {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(fee) = &self.fee {
                fee.poison_original();
            }
            std::mem::forget(self.signal.take());
            std::mem::forget(self.fee.take());
            return;
        }
        if let Some(signal) = self.signal.take() {
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| signal.destroy()));
            if let Err(panic) = result {
                if let Some(fee) = &self.fee {
                    fee.poison_original();
                }
                std::mem::forget(self.fee.take());
                std::panic::resume_unwind(panic);
            }
        }
        drop(self.fee.take());
    }
}
/// Sharing only this one paid control/fact supports existing record value
/// clones; the last ControlArc frees its real shell BEFORE Inner/Box/loan.
#[derive(Clone)]
pub struct NativeHdfsMetadataCloseOwner(ControlArc<Inner>);
impl NativeHdfsMetadataCloseOwner {
    pub fn new(
        payer: &NativeReaderTestChannelAdoptionPayer,
        signal: Box<dyn NativeHdfsMetadataCloseSignal>,
    ) -> Result<
        Self,
        (
            crate::hdfs_account::BudgetFailure,
            Box<dyn NativeHdfsMetadataCloseSignal>,
        ),
    > {
        let matches = payer.matches_input_original(signal.original());
        if !matches.unwrap_or(false) {
            return Err((crate::hdfs_account::BudgetFailure::InvalidClaim, signal));
        }
        let layout = match Layout::new::<[usize; 2]>().extend(Layout::new::<Inner>()) {
            Ok((layout, _)) => layout.pad_to_align(),
            Err(_) => return Err((crate::hdfs_account::BudgetFailure::Limit, signal)),
        };
        let fee = match payer.reserve_live(layout, 0) {
            Ok(fee) => fee,
            Err(error) => return Err((error, signal)),
        };
        Ok(Self(ControlArc::new(Inner {
            signal: Some(signal),
            fee: Some(fee),
        })))
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn signal(&self) -> &dyn NativeHdfsMetadataCloseSignal {
        self.0.signal.as_deref().expect("actual same source signal")
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(crate) fn request_reached(&self) {
        self.0
            .signal
            .as_ref()
            .expect("one actual reached source")
            .request_reached();
    }
    pub(crate) fn request_close(&self) {
        self.0
            .signal
            .as_ref()
            .expect("one actual close source")
            .request_close();
    }
    pub(crate) fn matches(&self, original: &NativeReaderTestChannelOriginal) -> bool {
        self.0
            .signal
            .as_ref()
            .expect("one actual close source")
            .original()
            .is_same_task_source(original)
    }
}
/// Historical actual ACK binding persists independently of pending Open
/// projection/settlement; it is read-only output authority, never a payer.
#[derive(Clone)]
pub(crate) struct NativeMetadataRecord {
    pub(in crate::host) funding: HdfsOpenFundingOwner,
    pub(in crate::host) sequence: u64,
    pub(in crate::host) close: Option<NativeHdfsMetadataCloseOwner>,
}
impl Workbench {
    /// Actual Reader authority only. Clone the already-paid record control, then
    /// signal outside WB/funding locks. This mints no task/currency/event guard.
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn signal_native_hdfs_reader_test_reached(
        &self,
        original: &OperationAccount,
    ) -> Result<bool, SelectedHostError> {
        let signal = {
            let state = lock(&self.state)?;
            state.jobs().find_map(|job| {
                job.native_metadata()
                    .and_then(|native| native.close)
                    .filter(|close| {
                        close
                            .0
                            .signal
                            .as_ref()
                            .is_some_and(|signal| signal.original().belongs_to(original))
                    })
                    .cloned()
            })
        };
        let exists = signal.is_some();
        if let Some(signal) = signal {
            signal.request_reached();
        }
        Ok(exists)
    }

    /// Actual End takes the exact original's record fact, then destroys it only
    /// outside BOTH state locks. Absence is not a Task/Source retirement proof.
    pub fn retire_native_hdfs_metadata_close_signal(
        &self,
        original: &NativeReaderTestChannelOriginal,
    ) -> bool {
        let signal = {
            let Ok(mut state) = self.state.lock() else {
                return false;
            };
            let mut signal = None;
            for mut record in state.jobs_mut() {
                if let Some(actual) = record.take_native_close(original) {
                    signal = Some(actual);
                    break;
                }
            }
            if signal.is_none() {
                for opening in state.openings.values() {
                    if let Some(funding) = &opening.hdfs_funding
                        && let Ok(mut funding) = funding
                            .0
                            .state
                            .as_ref()
                            .expect("actual funding state")
                            .lock()
                        && let Some(early) = funding.early_reader_input.as_mut()
                        && early
                            .native_metadata_close
                            .as_ref()
                            .is_some_and(|signal| signal.matches(original))
                    {
                        // Positive End survives the pre-ACK pending
                        // opening and MOVES into later Job facts.
                        early.channel_ended = true;
                        signal = early.native_metadata_close.take();
                        break;
                    }
                }
            }
            signal
        };
        let existed = signal.is_some();
        drop(signal);
        if existed {
            let _ = self.forget_native_settled_jobs(None, Instant::now());
        }
        existed
    }
}
