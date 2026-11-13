//! Exact named selected Worker shared data; no Runtime edge, generic-family
//! classifier, received amount, financial method or source qualification.
use crate::{WorkerConnection, WorkerConnectionError as E};
use std::alloc::Layout;
impl WorkerConnection {
    /// Actual SAME fixed descriptor-control slot, extracted driver tuple and
    /// direct1024 encoder working source. No RPC/current/Open budget selected.
    pub fn known_worker_metadata_epilogue_requested_layouts() -> [Layout; 3] {
        prisena_format_plugin_contract::connection_control_base::metadata_epilogue_requested_layouts(
        )
    }

    pub fn known_worker_shared_root_requested_layouts() -> Result<[Layout; 2], E> {
        let controller = Layout::new::<
            std::sync::Mutex<
                prisena_format_plugin_contract::connection_control_base::RuntimeBindingStorage,
            >,
        >();
        // SAME selected Rust1.98.1 Darwin stdMutex source/backend: the real
        // Box<pal::Mutex> requests64/align8 through System, without adding
        // alignment bytes. Keep this independent getter's actual Layout; the
        // old71/align1 was a funding upper bound, not a physical constructor.
        #[cfg(all(target_os = "macos", target_pointer_width = "64"))]
        {
            Ok([
                controller,
                Layout::from_size_align(64, 8).map_err(|_| E::CapacityExceeded)?,
            ])
        }
        #[cfg(not(all(target_os = "macos", target_pointer_width = "64")))]
        {
            let _ = controller;
            Err(E::FailedPrecondition)
        }
    }
}

impl WorkerConnection {
    /// Only the actual fixed private Channel command/NativeCommandFuture Cell.
    pub fn known_host_current_dispatch_requested_layouts()
    -> [bytes::native_funding::RequestedLayout; 1] {
        tonic::transport::Channel::native_dispatch_requested_layouts()
    }
    /// Source-owned exact private PING WakeCell17, nativePing8, ACKstage8.
    /// Complete family/IPC reconstruction, never Role/amount classification.
    pub fn known_host_current_ping_ipc_bytes(
        actual: &[bytes::native_funding::RequestedLayout],
    ) -> Option<usize> {
        tonic::transport::server::NativeConnectionOrigin::native_ping_ipc_bytes(actual)
    }
    pub fn known_host_current_ping_requested_layouts()
    -> [[bytes::native_funding::RequestedLayout; 1]; 3] {
        tonic::transport::server::NativeConnectionOrigin::native_ping_source_requested_layouts()
    }
}

#[cfg(all(test, target_os = "macos", target_pointer_width = "64"))]
#[test]
fn selected_worker_binding_mutex_getter_preserves_actual_source_size_and_alignment() {
    let actual = WorkerConnection::known_worker_shared_root_requested_layouts().unwrap();
    assert_eq!(
        actual[0],
        Layout::new::<
            std::sync::Mutex<
                prisena_format_plugin_contract::connection_control_base::RuntimeBindingStorage,
            >,
        >()
    );
    assert_eq!(actual[1], Layout::from_size_align(64, 8).unwrap());
}
