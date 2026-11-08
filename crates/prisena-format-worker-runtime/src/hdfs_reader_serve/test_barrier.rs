//! Explicit default-off same-FD204 barrier on the real Reader execution path.
//! No task, descriptor, timer, filesystem polling or final-control funding.
use super::*;
use prisena_format_plugin_contract::{
    hdfs_reader_startup_shape::ReaderPendingBarrier, reader_test_barrier as wire,
};
// The NN/DN Control interfaces require Sync. Only the real Reader execution
// path accesses this slot; accidental concurrent/reentrant hooks refuse. The
// exact inline slot is working-paid BEFORE construction, with no lazy mutex.
pub(super) struct ReaderBarrierSlot {
    held: std::sync::atomic::AtomicBool,
    value: std::cell::UnsafeCell<Option<ReaderBarrier>>,
}
// SAFETY: only Guard::value accesses the cell, behind the exclusive atomic CAS.
unsafe impl Sync for ReaderBarrierSlot {}
impl ReaderBarrierSlot {
    pub(super) fn new(value: Option<ReaderBarrier>) -> Self {
        Self {
            held: std::sync::atomic::AtomicBool::new(false),
            value: std::cell::UnsafeCell::new(value),
        }
    }
    fn enter(&self) -> Result<SlotGuard<'_>> {
        self.held
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map_err(|_| Failure::Internal)?;
        Ok(SlotGuard(self))
    }
}
struct SlotGuard<'a>(&'a ReaderBarrierSlot);
impl SlotGuard<'_> {
    fn value(&mut self) -> &mut Option<ReaderBarrier> {
        // SAFETY: this non-clone guard holds the unique CAS until Drop. A mutable
        // borrow cannot survive the guard or escape the private synchronous hook.
        unsafe { &mut *self.0.value.get() }
    }
}
impl Drop for SlotGuard<'_> {
    fn drop(&mut self) {
        self.0.held.store(false, Ordering::Release);
    }
}
pub(super) struct ReaderBarrier {
    sequence: wire::Sequence,
    phase: wire::Phase,
    active: bool,
    bytes: [u8; wire::FRAME_BYTES],
}
pub(super) fn temporary_source_layouts() -> [(&'static str, std::alloc::Layout, usize); 3] {
    [
        (
            "barrier-frame-working",
            std::alloc::Layout::new::<wire::Frame>(),
            2,
        ),
        (
            "barrier-pending-working",
            std::alloc::Layout::new::<Option<ReaderPendingBarrier>>(),
            1,
        ),
        (
            "barrier-slot-guard",
            std::alloc::Layout::new::<SlotGuard<'static>>(),
            1,
        ),
    ]
}
#[cfg(test)]
pub(super) fn temporary_bytes(armed: bool) -> usize {
    if armed {
        temporary_source_layouts()
            .iter()
            .map(|(_, layout, copies)| layout.size() * copies)
            .sum()
    } else {
        0
    }
}
pub(super) fn activate(
    pending: Option<ReaderPendingBarrier>,
    bootstrap: &Bootstrap,
    grant: Grant,
    partition: &Partition,
) -> Result<Option<ReaderBarrier>> {
    let Some(pending) = pending else {
        return Ok(None);
    };
    let arm = pending.arm;
    if arm.bootstrap_digest != bootstrap.digest() || arm.supply_nonce != grant.supply_nonce {
        return Err(Failure::Protocol);
    }
    let earlier = bootstrap
        .operation_deadline_ns()
        .min(bootstrap.generation_deadline_ns())
        .min(grant.local_deadline_ns);
    let sequence = wire::Sequence::received_arm(arm, earlier, pending.received_at_ns)
        .map_err(|_| Failure::Protocol)?;
    if monotonic_ns()? >= arm.hold_deadline_ns {
        return Err(Failure::Expired);
    }
    // Reserve BOTH actual control transfers while still in the payload phase;
    // payload=true preserves the complete terminal/report headroom untouched.
    partition.admit_ipc(2 * wire::FRAME_BYTES, true)?;
    Ok(Some(ReaderBarrier {
        sequence,
        phase: arm.phase,
        active: true,
        bytes: [0; wire::FRAME_BYTES],
    }))
}
impl Control<'_> {
    pub(super) fn test_barrier(
        &self,
        phase: wire::Phase,
        actual_range_sequence: u64,
    ) -> Result<()> {
        let mut guard = self.barrier.enter()?;
        let slot = guard.value();
        let Some(barrier) = slot.as_mut().filter(|b| b.active && b.phase == phase) else {
            return Ok(());
        };
        self.check()?;
        let reached = barrier
            .sequence
            .reached(actual_range_sequence, monotonic_ns()?)
            .map_err(|_| Failure::Protocol)?;
        reached
            .encode(&mut barrier.bytes)
            .map_err(|_| Failure::Protocol)?;
        // Early queued bytes remain cancellation: no Release is accepted before
        // this real point emits Reached. Afterwards ONLY this bounded full echo
        // can be consumed; ordinary pending-byte semantics resume immediately.
        control_io(self, &mut barrier.bytes, reached.hold_deadline_ns, true)?;
        control_io(self, &mut barrier.bytes, reached.hold_deadline_ns, false)?;
        let release = wire::Frame::decode(&barrier.bytes).map_err(|_| Failure::Protocol)?;
        let abort = barrier
            .sequence
            .observe_release(release, monotonic_ns()?)
            .map_err(|_| Failure::Protocol)?;
        barrier.active = false;
        if abort {
            self.partition.cancel();
            return Err(Failure::Canceled);
        }
        self.check()?;
        Ok(())
    }
}
fn control_io(
    control: &Control<'_>,
    mut bytes: &mut [u8],
    until: u64,
    writing: bool,
) -> Result<()> {
    if control.host_fd < 0 {
        return Err(Failure::Canceled);
    }
    while !bytes.is_empty() {
        control.partition.checkpoint()?;
        let remaining = until
            .checked_sub(monotonic_ns()?)
            .filter(|n| *n != 0)
            .ok_or(Failure::Expired)?;
        // SAFETY: the unique inherited UnixStream owner remains in run() for
        // this entire synchronous same-path borrow; no second owner/FD exists.
        let result = unsafe {
            if writing {
                libc::send(
                    control.host_fd,
                    bytes.as_ptr().cast(),
                    bytes.len(),
                    libc::MSG_NOSIGNAL,
                )
            } else {
                libc::recv(control.host_fd, bytes.as_mut_ptr().cast(), bytes.len(), 0)
            }
        };
        if result > 0 {
            let count = usize::try_from(result).map_err(|_| Failure::Protocol)?;
            control.partition.record_ipc_actual(count, writing);
            bytes = &mut bytes[count..];
            continue;
        }
        if result == 0 {
            return Err(Failure::Canceled);
        }
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::Interrupted {
            continue;
        }
        if error.kind() != std::io::ErrorKind::WouldBlock {
            return Err(Failure::Canceled);
        }
        let mut item = libc::pollfd {
            fd: control.host_fd,
            events: if writing { libc::POLLOUT } else { libc::POLLIN },
            revents: 0,
        };
        // SAFETY: one initialized pollfd borrows the same live control owner.
        let n = unsafe { libc::poll(&mut item, 1, remaining.div_ceil(1_000_000).min(20) as i32) };
        if n < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return Err(Failure::Canceled);
        }
    }
    Ok(())
}
