//! Every native Job alias carries the same original local backing invoice.
//! The final private invoice anchor destroys the actual Job Arc first.
use super::*;
use crate::connection_registry::hdfs_access::ControlArc;
use crate::hdfs_account::{OperationAccount, Permit};
use std::{alloc::Layout, ops::Deref};

struct NativeBacking {
    job: Option<Arc<HostChannelJob>>,
    payments: [Option<Permit>; 2],
}
impl Drop for NativeBacking {
    fn drop(&mut self) {
        // No naked Arc escapes HostJobHold. Other holds dropped their Job
        // fields before their invoice aliases; this is the final Job anchor.
        drop(self.job.take());
        for payment in &mut self.payments {
            drop(payment.take());
        }
    }
}
#[derive(Clone)]
pub(crate) struct HostJobHold {
    job: Arc<HostChannelJob>,
    _native: Option<ControlArc<NativeBacking>>,
}
impl HostJobHold {
    pub(super) fn ordinary(job: HostChannelJob) -> Self {
        Self {
            job: Arc::new(job),
            _native: None,
        }
    }
    pub(super) fn native_layouts() -> Result<[Layout; 2], std::alloc::LayoutError> {
        let arc = |layout: Layout| {
            Layout::new::<[usize; 2]>()
                .extend(layout)
                .map(|(value, _)| value.pad_to_align())
        };
        Ok([
            arc(Layout::new::<HostChannelJob>())?,
            arc(Layout::new::<NativeBacking>())?,
        ])
    }
    pub(super) fn prepay(original: &OperationAccount) -> Result<[Permit; 2], SelectedHostError> {
        let [job, anchor] = Self::native_layouts().map_err(|_| SelectedHostError {
            code: SelectedHostErrorCode::CapacityExceeded,
            subject: String::new(),
            operation_failure: None,
        })?;
        Ok([
            original
                .reserve_owned(job.size())
                .map_err(|_| SelectedHostError {
                    code: SelectedHostErrorCode::CapacityExceeded,
                    subject: String::new(),
                    operation_failure: None,
                })?,
            original
                .reserve_owned(anchor.size())
                .map_err(|_| SelectedHostError {
                    code: SelectedHostErrorCode::CapacityExceeded,
                    subject: String::new(),
                    operation_failure: None,
                })?,
        ])
    }
    pub(super) fn native(job: HostChannelJob, payments: [Permit; 2]) -> Self {
        let job = Arc::new(job);
        let anchor = ControlArc::new(NativeBacking {
            job: Some(job.clone()),
            payments: payments.map(Some),
        });
        Self {
            job,
            _native: Some(anchor),
        }
    }
    pub(crate) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.job, &other.job)
    }
}
impl Deref for HostJobHold {
    type Target = HostChannelJob;
    fn deref(&self) -> &Self::Target {
        &self.job
    }
}
