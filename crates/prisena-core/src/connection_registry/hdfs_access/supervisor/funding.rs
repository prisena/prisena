//! Source-selected requested layouts for the fixed controller, not a Tokio
//! TaskCell/JoinHandle/runtime or physical/RSS/stack bound. No engine dependency.
use super::{
    HdfsAccessFailure, Mailbox, PersistentDriverFunding, PersistentDriverLayout,
    PersistentDriverLease,
};
use crate::hdfs_account::{HdfsAggregate, PersistentReservation};
use std::alloc::Layout;
use std::mem::{align_of, size_of};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::{Notify, Semaphore};

/// Current selected Rust-controller constructor. It never grants TaskCell
/// activation, IO, credential or source authority. All dynamic Job payloads
/// retain their independent original OperationAccount payments.
pub struct AggregatePersistentDriverFunding {
    _private: (),
}
impl AggregatePersistentDriverFunding {
    pub fn selected() -> Result<Self, HdfsAccessFailure> {
        native_backing()?;
        Ok(Self { _private: () })
    }
}
/// Original aggregate-only controller payment. Last private payment alias is
/// dropped after mailbox/driver backing. A lost live driver latches this owner;
/// refund is then refused even if the process later destroys some Rust fields.
pub struct AggregateDriverPayment {
    abandoned: AtomicBool,
    reservation: PersistentReservation,
}
impl PersistentDriverLease for AggregateDriverPayment {
    fn checkpoint(&self) -> Result<(), HdfsAccessFailure> {
        if self.abandoned.load(Ordering::Acquire) {
            return Err(HdfsAccessFailure::Funding);
        }
        self.reservation
            .checkpoint()
            .map_err(|_| HdfsAccessFailure::Funding)
    }
    fn abandon(&self) {
        self.abandoned.store(true, Ordering::Release);
        self.reservation.abandon();
    }
}
impl Drop for AggregateDriverPayment {
    fn drop(&mut self) {
        // Source field order and private strong aliases guarantee all selected
        // Rust controller backing has gone before this value is dropped.
        if !self.abandoned.load(Ordering::Acquire) {
            self.reservation.retired_after_owned_drop();
        }
    }
}
impl PersistentDriverFunding for AggregatePersistentDriverFunding {
    type Permit = AggregateDriverPayment;
    fn reserve(&self, layout: PersistentDriverLayout) -> Result<Self::Permit, HdfsAccessFailure> {
        let expected = PersistentDriverLayout {
            driver_value_bytes: size_of::<super::DriverState>(),
            command_value_bytes: size_of::<super::Command>(),
            queue_capacity: 32,
            active_capacity: 32,
            mailbox_arc_bytes: super::super::control_arc_layout::<Mailbox>()?,
            payment_arc_bytes: super::super::control_arc_layout::<Self::Permit>()?,
        };
        if layout != expected || align_of::<Mailbox>() > 8 || align_of::<super::DriverState>() > 8 {
            return Err(HdfsAccessFailure::Funding);
        }
        let bytes = layout
            .mailbox_arc_bytes
            .checked_add(layout.payment_arc_bytes)
            .and_then(|bytes| bytes.checked_add(layout.driver_value_bytes))
            .and_then(|bytes| bytes.checked_add(native_backing().ok()?))
            .ok_or(HdfsAccessFailure::Funding)?;
        let selected = Layout::from_size_align(bytes, 8).map_err(|_| HdfsAccessFailure::Funding)?;
        let reservation = HdfsAggregate::global()
            .reserve_persistent_owned(selected)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(AggregateDriverPayment {
            abandoned: AtomicBool::new(false),
            reservation,
        })
    }
}

fn native_backing() -> Result<usize, HdfsAccessFailure> {
    if !cfg!(all(
        target_os = "macos",
        target_arch = "aarch64",
        target_pointer_width = "64"
    )) || size_of::<usize>() != 8
    {
        return Err(HdfsAccessFailure::Funding);
    }
    // The explicit std mailbox Mutex uses Rust1.98.1 Darwin's 64-byte,
    // alignment-8 OnceBox native backing. This source term is independently
    // identified, not a spare margin. The selected Notify backend can differ
    // under Tokio's exact parking_lot feature unification.
    let mailbox_mutex = 64usize + 8 - 1;
    let notify_mutex = match (size_of::<Notify>(), size_of::<Semaphore>()) {
        (40, 48) => 64 + 8 - 1, // std OnceBox native Mutex
        (32, 40) => 0,          // parking_lot RawMutex is inline
        _ => return Err(HdfsAccessFailure::Funding),
    };
    mailbox_mutex
        .checked_add(notify_mutex)
        .ok_or(HdfsAccessFailure::Funding)
}
