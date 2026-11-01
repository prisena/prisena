//! Closed Host runtime constructor for the qualified HDFS process driver.
//! No caller-supplied Builder or callback is accepted. The current-thread
//! scheduler adds no worker-thread policy or application entry; the native Host
//! must drive block_on continuously and stop/join its driver before releasing it.
use super::super::{HdfsAccessFailure, ledger};
use std::alloc::Layout;
use std::future::Future;
use tokio::runtime::{Builder, Handle, Runtime};

pub struct HdfsHostRuntime {
    runtime: Option<Runtime>,
    payment: ledger::PersistentReservation,
}
impl HdfsHostRuntime {
    pub fn new() -> Result<Self, HdfsAccessFailure> {
        // Pay the actual Rust owner before construction. Tokio scheduler/I/O
        // internals retain the explicit D-H2 residual; this is no RSS quote.
        let mut payment = ledger::HdfsAggregate::global()
            .reserve_persistent_owned(Layout::new::<Self>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let runtime = Builder::new_current_thread().enable_all().build();
        match runtime {
            Ok(runtime) => Ok(Self {
                runtime: Some(runtime),
                payment,
            }),
            Err(_) => {
                payment.retired_after_owned_drop();
                Err(HdfsAccessFailure::Funding)
            }
        }
    }
    pub fn handle(&self) -> &Handle {
        self.runtime
            .as_ref()
            .expect("runtime owner is live")
            .handle()
    }
    /// A native Host drives this on a synchronous owning thread. Refuse nested
    /// runtime entry rather than letting Tokio panic on a caller-controlled use.
    pub fn block_on<F: Future>(&self, future: F) -> Result<F::Output, HdfsAccessFailure> {
        if Handle::try_current().is_ok() {
            return Err(HdfsAccessFailure::Authority);
        }
        Ok(self
            .runtime
            .as_ref()
            .ok_or(HdfsAccessFailure::Authority)?
            .block_on(future))
    }
}
impl Drop for HdfsHostRuntime {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
        self.payment.retired_after_owned_drop();
    }
}
