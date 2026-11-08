//! SAME existing Format operation-thread role, source-owned in qualified mode.
//! No new Task/thread/pool role, account or allowance is introduced.
use crate::grpc::{PreparedGrpcRuntime, ProcessServeExit};
use bytes::native_funding::{Error, RequestedLayout};
#[cfg(target_os = "macos")]
mod thread;
#[cfg(target_os = "macos")]
mod tls;
pub(crate) enum OperationThread {
    Ordinary(std::thread::JoinHandle<Result<ProcessServeExit, crate::GrpcRuntimeError>>),
    #[cfg(target_os = "macos")]
    Native(thread::ThreadHandle),
}
impl OperationThread {
    pub(crate) fn spawn(
        work: PreparedGrpcRuntime,
    ) -> Result<Self, crate::NativeWorkerProcessError> {
        if let Some(scope) = work.source_scope() {
            #[cfg(target_os = "macos")]
            {
                let prepaid = thread::prepay(&scope).map_err(|_| {
                    crate::NativeWorkerProcessError::new("operationSource", "payment")
                })?;
                return thread::spawn(work, prepaid).map(Self::Native).map_err(|_| {
                    crate::NativeWorkerProcessError::new("operationSource", "thread")
                });
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = scope;
                return Err(crate::NativeWorkerProcessError::new(
                    "operationSource",
                    "platform",
                ));
            }
        }
        std::thread::Builder::new()
            .name("prisena-format-worker-runtime".into())
            .spawn(move || work.run_deferred())
            .map(Self::Ordinary)
            .map_err(|_| crate::NativeWorkerProcessError::new("operationRuntime", "thread"))
    }
    pub(crate) fn join(self) -> Result<(), crate::GrpcRuntimeError> {
        let exit = match self {
            Self::Ordinary(handle) => handle
                .join()
                .map_err(|_| crate::GrpcRuntimeError::TransportFailure)??,
            #[cfg(target_os = "macos")]
            Self::Native(handle) => {
                let (result, fee) = handle
                    .join()
                    .map_err(|_| crate::GrpcRuntimeError::TransportFailure)?;
                // Actual pthread/TLS/platform/packet/Handle free helper ended.
                // Same source fee credits ONLY now, before final base settlement.
                drop(fee);
                result?
            }
        };
        exit.finish_after_operation_thread()
    }
}
/// Exact fixed operation role; quantities only, no source/permission/price.
pub fn native_operation_thread_requested_layouts() -> Result<[RequestedLayout; 8], Error> {
    #[cfg(target_os = "macos")]
    {
        thread::requested_layouts()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(Error::ScopeMismatch)
    }
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) fn financial_worker_regions_unmapped(
    observation: tokio::native_current_funding::NativeBlockingWorkerObservation,
) -> bool {
    thread::financial_worker_regions_unmapped(observation)
}
