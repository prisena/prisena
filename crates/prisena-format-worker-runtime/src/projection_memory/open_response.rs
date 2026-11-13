//! Actual canonical HDFS Open response ownership. This token observes only the
//! enclosed encoded owner and its real aliases; copied transport buffers have
//! separate original invoices and do not retire through this token.
use super::{OpenResultPermit, OpenResultReceiver, PayloadMemoryError};
use crate::{
    AdapterPayload, HdfsAllocationLoan, HdfsExecutionError, HdfsExecutionHandle,
    JobExecutionContext,
};
use std::alloc::Layout;
use std::sync::{Arc, atomic::AtomicUsize};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OpenResponseError {
    Receiver(PayloadMemoryError),
    Execution(HdfsExecutionError),
}

pub struct OpenResponseRefused<T> {
    pub error: OpenResponseError,
    pub owner: T,
}

/// No Arc, Weak, naked Vec or permit extraction exists. Retaining this canonical
/// anchor is distinct from Source/WORK completion and from transport cleanup.
pub struct OpenResponseRetirement<T> {
    owner: Option<Arc<T>>,
    backing: Option<HdfsAllocationLoan>,
    ipc: Option<HdfsAllocationLoan>,
    receiver: Option<OpenResultPermit>,
    poisoned: bool,
}
impl<T> OpenResponseRetirement<T> {
    pub fn try_retire(&mut self) -> bool {
        if self.poisoned {
            return false;
        }
        let Some(owner) = self.owner.as_mut() else {
            return true;
        };
        if Arc::get_mut(owner).is_none() {
            return false;
        }
        let original = self.owner.take().expect("private canonical owner");
        // No Weak or strong clone can be created after the uniqueness check:
        // all external aliases are immutable AdapterPayload, not exposed Arcs.
        let value = Arc::into_inner(original).expect("private sole response anchor");
        // Arc backing has physically gone before the enclosed bytes/journal,
        // then this original backing loan and actual receiver permit retire.
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(value))).is_err() {
            self.poisoned = true;
            if let Some(backing) = &self.backing {
                backing.poison_account();
            }
            return false;
        }
        drop(self.backing.take());
        drop(self.ipc.take());
        drop(self.receiver.take());
        true
    }
}
impl<T> Drop for OpenResponseRetirement<T> {
    fn drop(&mut self) {
        if !self.try_retire() {
            // A lost observer cannot refund actual aliases. Keep the real owner
            // and original fees rather than inventing a release on Drop.
            std::mem::forget(self.owner.take());
            std::mem::forget(self.backing.take());
            std::mem::forget(self.ipc.take());
            std::mem::forget(self.receiver.take());
        }
    }
}
impl OpenResultReceiver {
    /// The concrete producer passes its actual complete owned heap capacity. This is
    /// a receiver invoice only; it grants no original HDFS bytes. The encoded
    /// owner already retains its actual original journal through value Drop.
    pub fn retain_hdfs_owner<T>(
        &self,
        context: &JobExecutionContext,
        execution: &HdfsExecutionHandle,
        owner: T,
        allocated_capacity: usize,
    ) -> Result<(AdapterPayload, OpenResponseRetirement<T>), OpenResponseRefused<T>>
    where
        T: AsRef<[u8]> + Send + Sync + 'static,
    {
        let prepared = (|| {
            let current = context
                .open_result_receiver()
                .ok_or(OpenResponseError::Receiver(PayloadMemoryError::Foreign))?;
            if !Arc::ptr_eq(&self.operation.ledger, &current.operation.ledger)
                || self.operation.operation != current.operation.operation
                || !context.has_original_hdfs_execution(execution)
            {
                return Err(OpenResponseError::Receiver(PayloadMemoryError::Foreign));
            }
            execution
                .check_current()
                .map_err(OpenResponseError::Execution)?;
            if owner.as_ref().len() > allocated_capacity || allocated_capacity > isize::MAX as usize
            {
                return Err(OpenResponseError::Receiver(PayloadMemoryError::Capacity));
            }
            let layout = Layout::new::<[AtomicUsize; 2]>()
                .extend(Layout::new::<T>())
                .map_err(|_| OpenResponseError::Receiver(PayloadMemoryError::Invariant))?
                .0
                .pad_to_align();
            let quote = allocated_capacity
                .checked_add(layout.size())
                .and_then(|n| u64::try_from(n).ok())
                .ok_or(OpenResponseError::Receiver(PayloadMemoryError::Capacity))?;
            let receiver = self.reserve(quote).map_err(OpenResponseError::Receiver)?;
            let backing = execution
                .reserve_retained(layout)
                .map_err(OpenResponseError::Execution)?;
            let ipc = execution
                .reserve_output_alias_ipc(
                    usize::try_from(quote)
                        .map_err(|_| OpenResponseError::Receiver(PayloadMemoryError::Capacity))?,
                )
                .map_err(OpenResponseError::Execution)?;
            Ok((receiver, backing, ipc))
        })();
        let (receiver, backing, ipc) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return Err(OpenResponseRefused { error, owner }),
        };
        let original = Arc::new(owner);
        let payload = AdapterPayload::from_native_hdfs_open(
            original.clone(),
            crate::payload::OpenPayloadIdentity {
                original: execution.original_identity(),
                receiver: self.native_identity(),
            },
        );
        Ok((
            payload,
            OpenResponseRetirement {
                owner: Some(original),
                backing: Some(backing),
                ipc: Some(ipc),
                receiver: Some(receiver),
                poisoned: false,
            },
        ))
    }
}

#[cfg(test)]
pub(crate) fn test_original_response<T: AsRef<[u8]> + Send + Sync + 'static>(
    owner: T,
    backing: HdfsAllocationLoan,
    receiver: OpenResultPermit,
) -> (AdapterPayload, OpenResponseRetirement<T>, usize) {
    let owner = Arc::new(owner);
    let offset = Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .unwrap()
        .1;
    let address = (Arc::as_ptr(&owner) as usize).checked_sub(offset).unwrap();
    let payload = AdapterPayload::from_shared_owner(owner.clone());
    (
        payload,
        OpenResponseRetirement {
            owner: Some(owner),
            backing: Some(backing),
            ipc: None,
            receiver: Some(receiver),
            poisoned: false,
        },
        address,
    )
}
