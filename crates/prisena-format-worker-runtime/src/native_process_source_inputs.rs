//! Pure original inputs of the ACTUAL process source/matcher. Unlike expected
//! table lookup this can run before generation. No bank/Scope/constructor,
//! payment/Source/NativeAccepted or arbitrary F/Role authority is created.
use crate::{
    HdfsExecutionError as E, NativeWorkerFixedEpochStageRequirements,
    NativeWorkerServerTaskRequirements,
};
use bytes::native_funding::{RequestedLayout, Role};
use prisena_format_plugin_contract::{
    NativeWorkerProcessSourceRequirements,
    connection_control_base::{
        StructuralChargeStorage, StructuralRecordStorage, StructuralScopeStorage,
    },
};
use sha2::{Digest, Sha256};
use std::alloc::Layout;
use tokio::native_current_funding::{
    NativeBlockingPoolSourceLayouts, NativeBlockingTaskLayouts, NativeUnitTaskLayouts,
};
use tonic::transport::server::NativeConnectionOrigin as Origin;
/// Separate actual roles stay separate even when their allocator layouts equal.
pub struct NativeWorkerProcessSourceRawInputs {
    pub structural_scope_arc: Layout,
    pub structural_record: Layout,
    pub structural_charge: Layout,
    pub h2_inner: [RequestedLayout; 3],
    pub h2_store_4_8: [[RequestedLayout; 2]; 2],
    pub h2_receive_4_8: [[RequestedLayout; 2]; 2],
    pub h2_send_4_8: [[RequestedLayout; 2]; 2],
    pub process_scope: [Layout; 2],
    pub memory: [Layout; 8],
    pub runtime_builder_working: [Layout; 2],
    pub binding_root: [Layout; 2],
    pub shared_state_and_bulk: [Layout; 2],
    pub metadata_epilogue: [Layout; 3],
    pub metadata_epilogue_ipc: usize,
    pub raw_control: crate::grpc::raw_control::NativeRawProcessSourceLayouts,
    pub operation_thread: [RequestedLayout; 8],
    pub pool: NativeBlockingPoolSourceLayouts,
    pub scheduler_launch: NativeBlockingTaskLayouts,
    pub parker: [RequestedLayout; 3],
    pub runtime_seed: [RequestedLayout; 2],
    pub serve_working: Layout,
    pub serve_future_box: Option<RequestedLayout>,
    pub query_watch_working: Layout,
    pub query_watch_tasks: [NativeUnitTaskLayouts; 2],
    pub abort_lanes_working: Layout,
    pub abort_lanes_tasks: [NativeUnitTaskLayouts; 2],
    pub connections: [NativeWorkerServerTaskRequirements; 2],
    pub fixed_epoch_stages: NativeWorkerFixedEpochStageRequirements,
    /// Explicit existing third-domain choice, not an allocator source price.
    pub shared_domain_bytes: usize,
    pub scheduler_workers: usize,
    pub original_blocking_cap: usize,
    pub original_fifo_bound: usize,
    pub original_active: usize,
    pub original_outstanding: usize,
}
/// Worker-only raw export. It reads no common table and needs no Host/Core
/// dependency or placeholder layouts. The independent source generator merges
/// the genuine Core exporter inputs later; no source/payment is granted.
pub fn native_worker_process_source_raw_inputs() -> Result<NativeWorkerProcessSourceRawInputs, E> {
    let error = |_| E::Authority;
    let scope = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<StructuralScopeStorage>())
        .map_err(|_| E::Capacity)?
        .0
        .pad_to_align();
    let query = crate::job::native_query_watcher_source_layouts();
    let abort = crate::grpc::native_abort_lanes_source_layouts();
    let serve = crate::native_grpc_serve_source_layouts();
    let shared = crate::native_shared_state_source_layouts();
    let source=SelfInputs {
        structural_scope_arc:scope,structural_record:Layout::new::<StructuralRecordStorage>(),structural_charge:Layout::new::<StructuralChargeStorage>(),
        h2_inner:Origin::inner_control_requested_layouts().map_err(error)?,
        h2_store_4_8:[Origin::stream_store_requested_layouts(4).map_err(error)?,Origin::stream_store_requested_layouts(8).map_err(error)?],
        h2_receive_4_8:[Origin::frame_buffer_requested_layouts(4).map_err(error)?,Origin::frame_buffer_requested_layouts(8).map_err(error)?],
        // SAME concrete non-generic Slot-array source, two DISTINCT owning
        // allocations/invoices (send versus receive) and independent lifetimes.
        h2_send_4_8:[Origin::frame_buffer_requested_layouts(4).map_err(error)?,Origin::frame_buffer_requested_layouts(8).map_err(error)?],
        process_scope:crate::native_process_source_scope_layouts()?,memory:crate::projection_memory::native_process_memory_source_layouts()?,
        runtime_builder_working:tokio::native_current_funding::native_runtime_builder_working_layouts().map_err(error)?,
        binding_root:crate::projection_memory::known_structural_subset::shared_root_requested_layouts().map_err(|_|E::Authority)?,
        shared_state_and_bulk:[shared.0,shared.1],
        metadata_epilogue:prisena_format_plugin_contract::connection_control_base::metadata_epilogue_requested_layouts(),
        metadata_epilogue_ipc:prisena_format_plugin_contract::connection_control_base::metadata_epilogue_ipc_overlap_bytes(),
        raw_control:crate::grpc::raw_control::native_raw_process_source_layouts()?,
        operation_thread:crate::native_operation_thread_requested_layouts().map_err(error)?,pool:tokio::native_current_funding::native_blocking_pool_source_layouts(514).map_err(error)?,
        scheduler_launch:tokio::native_current_funding::native_source_scheduler_task_layouts(),parker:tokio::native_current_funding::native_parker_requested_layouts().map_err(error)?,
        runtime_seed:tokio::native_current_funding::native_runtime_seed_requested_layouts().map_err(error)?,
        serve_working:serve.0,serve_future_box:serve.1,query_watch_working:query.0,query_watch_tasks:query.1,abort_lanes_working:abort.0,abort_lanes_tasks:abort.1,
        connections:[crate::native_control_server_task_requirements(),crate::native_bulk_server_task_requirements()],fixed_epoch_stages:crate::native_worker_fixed_epoch_stage_requirements(),
        shared_domain_bytes:12*1024*1024,scheduler_workers:2,original_blocking_cap:512,original_fifo_bound:64,original_active:4,original_outstanding:64,
    };
    Ok(source)
}
type SelfInputs = NativeWorkerProcessSourceRawInputs;
fn item(d: &mut Sha256, l: Layout) {
    d.update((l.size() as u64).to_be_bytes());
    d.update((l.align() as u64).to_be_bytes());
}
fn request(d: &mut Sha256, r: RequestedLayout) {
    d.update([match r.role {
        Role::Backing => 1,
        Role::Shared => 2,
        Role::Invoice => 3,
    }]);
    item(d, r.layout);
}
fn unit(d: &mut Sha256, t: NativeUnitTaskLayouts) {
    request(d, t.cell);
    request(d, t.invoice);
    d.update([u8::from(t.future_box.is_some())]);
    if let Some(l) = t.future_box {
        request(d, l)
    }
}
fn block(d: &mut Sha256, t: NativeBlockingTaskLayouts) {
    request(d, t.cell);
    request(d, t.invoice);
    d.update([u8::from(t.closure_box.is_some())]);
    if let Some(l) = t.closure_box {
        request(d, l)
    }
}
impl NativeWorkerProcessSourceRawInputs {
    /// Two actual independent owning copies in this SAME Shared domain. The
    /// Host's remote raw270/Ping8 are already paid by their separate originals.
    pub fn shared_ipc_bytes(&self) -> Result<usize, E> {
        if self.raw_control.reader_ipc_bytes > self.raw_control.fixed[0].size() {
            return Err(E::Capacity);
        }
        self.metadata_epilogue_ipc
            .checked_add(self.raw_control.reader_ipc_bytes)
            .and_then(|n| n.checked_add(self.raw_control.response_ipc_bytes))
            .filter(|n| *n <= self.shared_domain_bytes)
            .ok_or(E::Capacity)
    }
    /// Independent canonical data, derived only from actual source getters and
    /// explicit existing-domain policy. BUILD_ID/SOURCE_DATA_SHA are deliberately
    /// excluded (separate artifact checks), preventing table self-hash cycles.
    pub fn requirements_with_host_source(
        &self,
        host_prior_root: [Layout; 10],
    ) -> Result<NativeWorkerProcessSourceRequirements, E> {
        let shared_ipc_bytes = self.shared_ipc_bytes()?;
        let mut d = Sha256::new();
        d.update(b"prisena/actual-process-source-inputs/v1");
        d.update(std::env::consts::OS.as_bytes());
        d.update(std::env::consts::ARCH.as_bytes());
        for l in [
            self.structural_scope_arc,
            self.structural_record,
            self.structural_charge,
        ] {
            item(&mut d, l)
        }
        for r in self.h2_inner {
            request(&mut d, r)
        }
        for (tag, families) in [
            (b"store".as_slice(), self.h2_store_4_8),
            (b"receive", self.h2_receive_4_8),
            (b"send", self.h2_send_4_8),
        ] {
            d.update(tag);
            for family in families {
                for r in family {
                    request(&mut d, r)
                }
            }
        }
        for l in self
            .process_scope
            .into_iter()
            .chain(self.memory)
            .chain(self.runtime_builder_working)
            .chain(self.binding_root)
            .chain(self.shared_state_and_bulk)
            .chain(self.metadata_epilogue)
            .chain(host_prior_root)
        {
            item(&mut d, l)
        }
        d.update(b"actual-worker-raw-process-control");
        for layout in self.raw_control.fixed {
            item(&mut d, layout);
        }
        for part in self
            .raw_control
            .response_header_map
            .into_iter()
            .chain(self.raw_control.response_header_name)
        {
            request(&mut d, part);
        }
        for family in self.raw_control.response_encoded {
            for part in family {
                request(&mut d, part);
            }
        }
        for part in self
            .raw_control
            .response_send_frame
            .into_iter()
            .chain(self.raw_control.response_continuation)
        {
            request(&mut d, part);
        }
        for family in self.raw_control.queue {
            for part in family {
                request(&mut d, part);
            }
        }
        for task in self.raw_control.tasks {
            unit(&mut d, task);
        }
        for r in self.operation_thread {
            request(&mut d, r)
        }
        for r in self.pool.inner {
            request(&mut d, r)
        }
        for r in [
            self.pool.fifo,
            self.pool.registry,
            self.pool.shutdown_sender,
            self.pool.shutdown_channel,
        ] {
            request(&mut d, r)
        }
        for r in self.pool.shutdown_working {
            request(&mut d, r)
        }
        for r in self.pool.worker {
            request(&mut d, r)
        }
        block(&mut d, self.scheduler_launch);
        for r in self.parker.into_iter().chain(self.runtime_seed) {
            request(&mut d, r)
        }
        item(&mut d, self.serve_working);
        d.update([u8::from(self.serve_future_box.is_some())]);
        if let Some(r) = self.serve_future_box {
            request(&mut d, r)
        }
        item(&mut d, self.query_watch_working);
        for t in self.query_watch_tasks {
            unit(&mut d, t)
        }
        item(&mut d, self.abort_lanes_working);
        for t in self.abort_lanes_tasks {
            unit(&mut d, t)
        }
        for (index, family) in self.connections.iter().enumerate() {
            d.update((index as u64).to_be_bytes());
            request(&mut d, family.connection.constructor());
            for t in family.connection.tasks() {
                unit(&mut d, t)
            }
            item(&mut d, family.stream_constructor);
            for t in family.stream_tasks {
                unit(&mut d, t)
            }
        }
        for l in [
            self.fixed_epoch_stages.raw_stage,
            self.fixed_epoch_stages.ping_stage,
            self.fixed_epoch_stages.highwater,
        ] {
            item(&mut d, l)
        }
        for n in [
            self.fixed_epoch_stages.raw_stage_ipc,
            self.fixed_epoch_stages.ping_stage_ipc,
            self.metadata_epilogue_ipc,
            self.raw_control.reader_ipc_bytes,
            self.raw_control.response_ipc_bytes,
            self.raw_control.event_slots,
            shared_ipc_bytes,
            self.shared_domain_bytes,
            self.scheduler_workers,
            self.original_blocking_cap,
            self.original_fifo_bound,
            self.original_active,
            self.original_outstanding,
        ] {
            d.update((n as u64).to_be_bytes())
        }
        // Exactly the SAME per-lane structural scope and all independently
        // quoted old4/new8 overlapping source arrays/owner Boxes. No peer subtotal.
        let mut lane = self.structural_scope_arc.size();
        lane = lane
            .checked_add(self.structural_charge.size())
            .ok_or(E::Capacity)?;
        for r in self.h2_inner {
            lane = lane.checked_add(r.layout.size()).ok_or(E::Capacity)?
        }
        for family in self
            .h2_store_4_8
            .into_iter()
            .chain(self.h2_receive_4_8)
            .chain(self.h2_send_4_8)
        {
            lane = lane
                .checked_add(self.structural_charge.size())
                .ok_or(E::Capacity)?;
            for r in family {
                lane = lane.checked_add(r.layout.size()).ok_or(E::Capacity)?
            }
        }
        let result = NativeWorkerProcessSourceRequirements {
            digest: d.finalize().into(),
            parts: [lane, lane, self.shared_domain_bytes],
            shared_ipc_bytes,
        };
        result.validate().map_err(|_| E::Capacity)?;
        Ok(result)
    }
}
