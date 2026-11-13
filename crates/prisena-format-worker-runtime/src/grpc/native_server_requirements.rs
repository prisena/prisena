//! Exact fixed Worker service/IO source quantities for the immutable common
//! table and real process payer. These getters create no task, source or Some.
use super::*;
use std::alloc::Layout;
use tonic::transport::server::{NativeConnectionTaskRequest, NativeServerLane};
/// Complete actual fixed connection/stream Task shapes for one inherited lane.
#[derive(Clone, Copy, Debug)]
pub struct NativeWorkerServerTaskRequirements {
    pub connection: NativeConnectionTaskRequest,
    pub stream_constructor: Layout,
    pub stream_tasks: [tokio::native_current_funding::NativeUnitTaskLayouts; 2],
}
/// The actual Control source uses RunJobsRouter/WorkerBody/ObservedUnixStream,
/// never a dummy service/Future or a received layout/Role as expected source.
pub fn native_control_server_task_requirements() -> NativeWorkerServerTaskRequirements {
    NativeWorkerServerTaskRequirements {
        connection: tonic::transport::server::native_server_connection_task_request::<
            raw_router::RunJobsRouter,
            ObservedUnixStream,
            raw_router::WorkerBody,
        >(NativeServerLane::Control)
        .expect("Worker runtime selects the locked multi-thread source"),
        stream_constructor: tonic::transport::server::native_server_stream_constructor_layout::<
            raw_router::RunJobsRouter,
            raw_router::WorkerBody,
        >(),
        stream_tasks: tonic::transport::server::native_server_stream_task_layouts::<
            raw_router::RunJobsRouter,
            raw_router::WorkerBody,
        >()
        .expect("Worker runtime selects the locked multi-thread source"),
    }
}
/// The actual Bulk source uses NativeBulkRouter/NativeBody/ObservedUnixStream.
pub fn native_bulk_server_task_requirements() -> NativeWorkerServerTaskRequirements {
    NativeWorkerServerTaskRequirements {
        connection: tonic::transport::server::native_server_connection_task_request::<
            native_retained::NativeBulkRouter,
            ObservedUnixStream,
            native_retained::NativeBody,
        >(NativeServerLane::Bulk)
        .expect("Worker runtime selects the locked multi-thread source"),
        stream_constructor: tonic::transport::server::native_server_stream_constructor_layout::<
            native_retained::NativeBulkRouter,
            native_retained::NativeBody,
        >(),
        stream_tasks: tonic::transport::server::native_server_stream_task_layouts::<
            native_retained::NativeBulkRouter,
            native_retained::NativeBody,
        >()
        .expect("Worker runtime selects the locked multi-thread source"),
    }
}

/// Source-fixed ordinary-born epoch staging/lookup shapes. This is not a payer
/// or a fresh current grant; process startup must independently prepay it once.
#[derive(Clone, Copy, Debug)]
pub struct NativeWorkerFixedEpochStageRequirements {
    pub raw_stage: Layout,
    pub raw_stage_ipc: usize,
    pub ping_stage: Layout,
    pub ping_stage_ipc: usize,
    pub highwater: Layout,
}
pub fn native_worker_fixed_epoch_stage_requirements() -> NativeWorkerFixedEpochStageRequirements {
    NativeWorkerFixedEpochStageRequirements {
        raw_stage:
            tonic::transport::server::NativeConnectionOrigin::raw_read_stage_requested_layout(),
        raw_stage_ipc:
            tonic::transport::server::NativeConnectionOrigin::raw_read_stage_fixed_ipc_bytes(),
        ping_stage: tonic::transport::server::NativePingEpochStage::requested_layout(),
        ping_stage_ipc: 8,
        highwater: Layout::new::<prisena_format_plugin_contract::reader_pregrant::DispatchHighWater>(
        ),
    }
}
