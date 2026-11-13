//! The same existing Jobs thread and raw reader, with concrete named captures.
//! Working Layouts are source facts, not complete platform/native qualification.
use super::{
    ConnectionInner, WorkerConnection, WorkerConnectionError as E, job_channel::JobChannel,
    native_job_response::RawResponse,
};
use bytes::native_funding::{RequestedLayout, Role, ScopeRef};
use prisena_format_plugin_contract::grpc_wire::CallContext;
use std::{
    alloc::Layout,
    sync::{Arc, Weak},
    time::Duration,
};
use tokio::{runtime::Runtime, sync::Notify};
use tokio_util::sync::CancellationToken;
pub(super) struct RawJobReaderWork {
    stream: RawResponse,
    reader: Arc<JobChannel>,
    runtime: Arc<Runtime>,
    context: CallContext,
    stop: CancellationToken,
    changes: Arc<super::native_job_changes::Sender>,
    connection: Weak<ConnectionInner>,
    structural_scope: ScopeRef,
}
/// Getter builds only an empty Option at the SAME actual monomorphic future
/// site. The retired std closure is not part of the pthread source plan. It creates no stream/task/IO/Source/payer or scope.
pub fn native_raw_job_reader_working_requested_layouts() -> [RequestedLayout; 3] {
    let future = run(None);
    [
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<RawJobReaderWork>(),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::for_value(&future),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::array::<u8>(128).expect("closed Worker epoch bound"),
        },
    ]
}
pub fn native_raw_job_reader_parker_requested_layouts() -> Result<([RequestedLayout; 4], usize), E>
{
    fn selected_box<F: std::future::Future>(_: &F) -> Option<RequestedLayout> {
        tokio::native_current_funding::native_block_on_future_box_requested_layout::<F>()
    }
    let fixed = tokio::native_current_funding::native_parker_requested_layouts()
        .map_err(|_| E::CapacityExceeded)?;
    let future = run(None);
    let optional = selected_box(&future);
    Ok((
        [fixed[0], fixed[1], fixed[2], optional.unwrap_or(fixed[2])],
        if optional.is_some() { 4 } else { 3 },
    ))
}
pub(super) fn run_thread_work(work: Option<RawJobReaderWork>) {
    let Some(work) = work else {
        return;
    };
    let runtime = Arc::clone(&work.runtime);
    let scope = work.structural_scope.clone();
    let Some(connection) = work.connection.upgrade() else {
        let _ = scope.mark_source_fault();
        return;
    };
    let proof = match super::host_native_base::host_native_seed_proof(&connection, runtime.handle())
    {
        Ok(proof) => proof,
        Err(error) => {
            let _ = scope.mark_source_fault();
            work.reader.end(error);
            return;
        }
    };
    drop(connection);
    // Same exact named future and thread. Seed is separately persistent;
    // only actual Parker/optional F Box comes from this raw structural original.
    if unsafe {
        runtime
            .handle()
            .block_on_native(run(Some(work)), &scope, &proof)
    }
    .is_err()
    {
        let _ = scope.mark_source_fault();
    }
}
async fn run(work: Option<RawJobReaderWork>) {
    let Some(mut work) = work else {
        return;
    };
    let ended = loop {
        let event = read_with_retirements(
            async {
                work.stream
                    .message(&work.reader)
                    .await
                    .map_err(|_| E::WorkerLost)
            },
            &work.reader.retirement_changed,
            &work.stop,
            || work.reader.drain_retirements(&work.connection),
        )
        .await;
        match event {
            Ok(Some(event)) => match work.reader.deliver_incoming(event, &work.context) {
                Ok(true) => {
                    let identity = Arc::as_ptr(&work.changes) as usize;
                    super::source_thread::financial_observe(12, identity, 0, 0, 0);
                    work.changes.send_modify(|count| *count += 1);
                    super::source_thread::financial_observe(13, identity, 0, 0, 0);
                }
                Ok(false) => {}
                Err(error) => break Some(error),
            },
            Ok(None) => break None,
            Err(error) => break Some(error),
        }
    };
    if ended.is_some()
        && let Some(connection) = work.connection.upgrade()
    {
        connection
            .live
            .store(false, std::sync::atomic::Ordering::Release);
        connection.retire_lanes();
    }
    work.reader.end(ended.unwrap_or(E::WorkerLost));
    let identity = Arc::as_ptr(&work.changes) as usize;
    super::source_thread::financial_observe(12, identity, 0, 0, 0);
    work.changes.send_modify(|count| *count += 1);
    super::source_thread::financial_observe(13, identity, 0, 0, 0);
}
/// A raw read may already have consumed part of a frame when retirement
/// wakes this thread. Preserve that read while servicing the descriptor lane.
async fn read_with_retirements<T>(
    read: impl std::future::Future<Output = Result<T, E>>,
    retirements: &Notify,
    stop: &CancellationToken,
    mut drain: impl FnMut() -> Result<bool, E>,
) -> Result<Option<T>, E> {
    tokio::pin!(read);
    loop {
        let changed = retirements.notified();
        tokio::pin!(changed);
        let identity = (retirements as *const Notify) as usize;
        super::source_thread::financial_observe(10, identity, 0, 0, 0);
        changed.as_mut().enable();
        super::source_thread::financial_observe(11, identity, 0, 0, 0);
        let control_wait = drain()?;
        let recheck = async {
            if control_wait {
                tokio::time::sleep(Duration::from_millis(25)).await;
            } else {
                std::future::pending::<()>().await;
            }
        };
        tokio::select! {
            () = stop.cancelled() => return Ok(None),
            () = changed => {},
            () = recheck => {},
            value = &mut read => return value.map(Some),
        }
    }
}

pub(super) fn start(
    channel: &Arc<JobChannel>,
    actual: &WorkerConnection,
    stream: RawResponse,
    scope: &ScopeRef,
) -> Result<(), E> {
    actual.inner.job_changes.require_paid()?;
    let epoch = actual
        .inner
        .call_context
        .worker_epoch
        .as_deref()
        .filter(|epoch| prisena_format_plugin_contract::grpc::valid_wire_id(epoch, 128))
        .ok_or(E::PermissionDenied)?;
    // Full named captures/future/epoch capacity are paid BEFORE any
    // constructor or clone with a deep epoch String. No generic-F funding claim.
    let fee = super::native_job_queue::reserve(
        scope,
        &native_raw_job_reader_working_requested_layouts(),
    )?;
    let mut owned_epoch = String::with_capacity(128);
    owned_epoch.push_str(epoch);
    let work = RawJobReaderWork {
        stream,
        reader: Arc::clone(channel),
        runtime: Arc::clone(&actual.inner.runtime),
        context: CallContext {
            worker_epoch: Some(owned_epoch),
            connection_epoch: actual.inner.call_context.connection_epoch,
        },
        stop: actual.inner.monitor_stop.clone(),
        changes: actual.inner.job_changes.clone(),
        connection: Arc::downgrade(&actual.inner),
        structural_scope: scope.clone(),
    };
    actual
        .inner
        .native_host_threads
        .start_source_jobs(work, scope, fee)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, future::poll_fn, task::Poll};

    #[tokio::test]
    async fn retirement_wake_preserves_a_partially_read_event() {
        let retirements = Notify::new();
        let stop = CancellationToken::new();
        let bytes_consumed = Cell::new(0);
        let descriptor_drained = Cell::new(false);
        let read = async {
            // The parser has consumed a prefix. The reverse descriptor has
            // to be serviced before the next fragment can arrive.
            bytes_consumed.set(bytes_consumed.get() + 1);
            retirements.notify_one();
            poll_fn(|_| {
                if descriptor_drained.get() {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            })
            .await;
            bytes_consumed.set(bytes_consumed.get() + 1);
            Ok(())
        };

        let result = read_with_retirements(read, &retirements, &stop, || {
            if bytes_consumed.get() != 0 {
                descriptor_drained.set(true);
            }
            Ok(false)
        })
        .await;

        assert_eq!(result, Ok(Some(())));
        assert!(descriptor_drained.get());
        assert_eq!(bytes_consumed.get(), 2);
    }
}
