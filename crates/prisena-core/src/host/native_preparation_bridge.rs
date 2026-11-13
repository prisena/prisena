//! Actual owned-preparation erasure only. Pure funding stays under its
//! forbid(unsafe_code); this narrow adapter checks the real same-operation
//! permits and physically consumes the actual Box before their credit.
use crate::hdfs_account::{OperationAccount, Permit};
use bytes::native_funding::{AllocationOwner, AllocationRequest, Charge};
use prisena_format_plugin_host::WorkerConnectionError as E;
use std::alloc::Layout;
struct NativePreparationLease {
    wire: Option<Permit>,
    control: Option<Permit>,
}
pub(super) fn controller_layout() -> Layout {
    Layout::new::<NativePreparationLease>()
}
pub(super) fn from_prepaid(
    original: &OperationAccount,
    request: AllocationRequest<'_>,
    wire: Permit,
    control: Permit,
) -> Result<Charge, E> {
    let ipc = request.total_ipc_bytes().map_err(|_| E::InvalidRequest)?;
    let actual = request
        .actual
        .iter()
        .try_fold(0usize, |total, item| total.checked_add(item.layout.size()))
        .ok_or(E::CapacityExceeded)?;
    let control_bytes = actual
        .checked_sub(ipc)
        .and_then(|bytes| bytes.checked_add(controller_layout().size()))
        .ok_or(E::CapacityExceeded)?;
    let permit = std::mem::size_of::<Permit>();
    if !wire.belongs_to(original)
        || !control.belongs_to(original)
        || wire.claim().ipc_bytes != ipc
        || control.claim().ipc_bytes != 0
        || wire.claim().bytes != ipc.checked_add(permit).ok_or(E::CapacityExceeded)?
        || control.claim().bytes
            != control_bytes
                .checked_add(permit)
                .ok_or(E::CapacityExceeded)?
    {
        return Err(E::PermissionDenied);
    }
    // SAFETY: this checks the SAME real first-Open permits, complete actual
    // layouts, IPC subshares and this precise Box before its constructor.
    Ok(unsafe {
        Charge::from_prepaid_owner(Box::new(NativePreparationLease {
            wire: Some(wire),
            control: Some(control),
        }))
    })
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
// SAFETY: exact original permits are validated before construction above.
// Host holds the charge through all actual wire/controller destruction; this
// finalizer physically unboxes first. Panic retains the ENTIRE original Box.
unsafe impl AllocationOwner for NativePreparationLease {
    fn destroy(self: Box<Self>) {
        if std::thread::panicking() {
            std::mem::forget(self);
            return;
        }
        let mut owner = unbox(self);
        let wire = owner.wire.take();
        let control = owner.control.take();
        drop(owner);
        drop(wire);
        drop(control);
    }
}

/// Named private source boundary. A sealed quote from the real Reply<T> source
/// and a genuine same-task permit precede this inline native constructor. It
/// grants neither persistent base classification nor a safe unpaid factory.
#[cfg(test)]
pub(super) fn prepaid_reader_reply_notify(
    task: &crate::hdfs_account::reading::OriginalReaderHostTask,
    payment: &Permit,
    quote: &super::hdfs_open_funding::NativeReplyQuote,
) -> Result<tokio::sync::Notify, super::SelectedHostError> {
    use super::{SelectedHostError, SelectedHostErrorCode};
    let fail = || {
        SelectedHostError::new(
            SelectedHostErrorCode::InvalidAuthority,
            "native-reply-notification-payment",
        )
    };
    task.original().checkpoint().map_err(|_| fail())?;
    let expected = quote
        .bytes()
        .checked_add(std::mem::size_of::<Permit>())
        .ok_or_else(fail)?;
    if !payment.belongs_to(task.original())
        || payment.claim().bytes != expected
        || payment.claim().ipc_bytes != 0
        || quote.bytes() < quote.arc().size()
        || quote.arc().size() < std::mem::size_of::<tokio::sync::Notify>()
    {
        return Err(fail());
    }
    // SAFETY: only actual Reply<T> can mint this exact complete containing-Arc
    // quote. Its same original owns the matching permit before this point;
    // ReplyInner retains that permit, and private ControlArc frees its backing
    // before dropping inline Notify and payment. NativeGate allocates no heap.
    Ok(unsafe { tokio::sync::Notify::from_prepaid_native_control() })
}

/// Narrow actual ACK observer erasure. Pure funding descendants keep unsafe
/// forbidden; this adapter proves SAME real Task/source original before the
/// Host callee checks its actual canonical Job/connection/OpenImport Node.
#[cfg(target_os = "macos")]
pub(super) fn install_native_metadata_observer(
    job: &super::job_hold::HostJobHold,
    task: &crate::hdfs_account::reading::OriginalReaderHostTask,
    original: &crate::hdfs_account::NativeReaderTestChannelOriginal,
    observer: &mut Option<Box<dyn prisena_format_plugin_host::NativeJobSnapshotObserver>>,
) -> Result<(), E> {
    if !original.matches_actual_task(task) {
        return Err(E::PermissionDenied);
    }
    let owner = observer.take().ok_or(E::FailedPrecondition)?;
    // SAFETY: only actual recorded ACK creates this call's borrowed Core view.
    // Its source owner paid the concrete Box/graph/dispatch work BEFORE UI birth;
    // original equality above prevents a copied JobRef/echo choosing another payer.
    match unsafe { job.install_native_snapshot_observer(owner) } {
        Ok(()) => Ok(()),
        Err(refused) => {
            *observer = Some(refused.observer);
            Err(refused.error)
        }
    }
}
