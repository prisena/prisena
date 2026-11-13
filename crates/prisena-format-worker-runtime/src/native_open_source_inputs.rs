//! Raw inputs of the actual native Open payer graph. No table, Scope, account,
//! constructor, FD, reserve, IO, source qualification or arbitrary F/T is used.
//! SourceRoot/OpenImport are separately invoiced; only Bootstrap rows sum into
//! this plan. Persistent connection/RunJobs/Runtime/pool are process-paid.
use crate::{HdfsExecutionError as E, NativeOpenExecutionSourceLayouts};
use bytes::native_funding::RequestedLayout;
use prisena_format_plugin_contract::{
    native_source_layouts::NativeHdfsOpenSourceRequirements,
    reader_open_requirements::BootstrapRequirements,
};
use sha2::{Digest, Sha256};
use std::alloc::Layout;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeOpenSourceDomain {
    SourceRoot,
    OpenImport,
    Bootstrap,
    FormatControl,
}
#[derive(Clone, Copy, Debug)]
pub struct NativeOpenSourceRow {
    pub domain: NativeOpenSourceDomain,
    pub role: &'static str,
    pub layout: Layout,
    pub ipc_bytes: usize,
    /// Existing simultaneous owners, not a new queue/count/allowance.
    pub max_simultaneous: usize,
}
pub struct NativeHdfsOpenSourceRawInputs {
    pub import: [Layout; 7],
    pub execution: NativeOpenExecutionSourceLayouts,
    pub admission: [Layout; 5],
    pub event: [Layout; 8],
    pub bootstrap_scope: Layout,
    pub ping_control: [Layout; 2],
    pub ping_owner: Layout,
    pub ping: [[RequestedLayout; 1]; 3],
    pub metadata_ready: Layout,
    pub request_heap_upper: Layout,
    pub request_body_working: Layout,
    pub input_backing: [RequestedLayout; 3],
    pub receive_cell: [RequestedLayout; 1],
    pub send_cell: [RequestedLayout; 1],
    pub encoder: [RequestedLayout; 2],
    pub control_scope: Layout,
    pub control_request_working: Layout,
    pub initial_cancellation_bytes: usize,
    pub control_ipc_bytes: usize,
    pub event_slots: usize,
    pub h2_slots: usize,
    pub max_request_body_bytes: usize,
    pub max_event_body_bytes: usize,
}
pub fn native_hdfs_open_source_raw_inputs() -> Result<NativeHdfsOpenSourceRawInputs, E> {
    use prisena_format_plugin_contract::{
        native_job_event_prelude as event, native_job_request_decode as decode,
        native_job_request_prefix as request,
    };
    use tonic::transport::server::{
        NativeConnectionOrigin as Origin, native_raw_body_encoder_requested_layouts,
        native_raw_body_send_frame_requested_layouts,
    };
    let raw = request::MAX_BODY_BYTES
        .checked_add(request::PREFIX_BYTES + 5)
        .ok_or(E::Capacity)?;
    Ok(NativeHdfsOpenSourceRawInputs {
        import: crate::native_hdfs_import_source_layouts()?,
        execution: crate::native_open_execution_source_layouts()?,
        admission: crate::job::native_execution::native_open_admission_source_layouts()?,
        event: crate::native_job_events::native_event_source_layouts()?,
        bootstrap_scope: crate::HdfsBootstrapScope::requested_layout()?,
        ping_control:
            crate::source_metadata::ping_scope::CanonicalBootstrapPingScope::source_control_layouts(
            )?,
        ping_owner:
            crate::source_metadata::ping_scope::CanonicalBootstrapPingScope::charge_owner_layout(),
        ping: Origin::native_ping_source_requested_layouts(),
        metadata_ready:
            Layout::new::<prisena_format_plugin_contract::reader_pregrant::PregrantFrame>()
                .extend(Layout::new::<
                    prisena_format_plugin_contract::reader_preaccount::PregrantWireStorage,
                >())
                .map_err(|_| E::Capacity)?
                .0
                .pad_to_align(),
        request_heap_upper: decode::owned_heap_source_upper_layout().map_err(|_| E::Capacity)?,
        request_body_working: crate::grpc::raw_request::native_input_body_source_layout(),
        input_backing: bytes::BytesMut::native_capacity_requested_layouts(raw)
            .map_err(|_| E::Capacity)?,
        receive_cell: Origin::recv_event_current_requested_layouts(),
        send_cell: native_raw_body_send_frame_requested_layouts(),
        encoder: native_raw_body_encoder_requested_layouts(),
        control_scope: crate::hdfs_control::ScopeOwner::layout()?,
        control_request_working:
            crate::job::native_execution::native_open_control_source_working_layout()?,
        initial_cancellation_bytes:
            crate::hdfs_execution::InitialCancellationCustody::requested_bytes()?,
        control_ipc_bytes: prisena_format_plugin_contract::reader_range::HEADER_BYTES,
        event_slots: crate::grpc::raw_control::native_raw_process_source_layouts()?.event_slots,
        // Exact closed source supports initial4/grown8 transport arrays. These
        // are process-owned; only their contained per-message Cells enter here.
        h2_slots: 8,
        max_request_body_bytes: request::MAX_BODY_BYTES,
        max_event_body_bytes: event::MAX_BODY_BYTES,
    })
}
impl NativeHdfsOpenSourceRawInputs {
    pub fn visit(&self, mut emit: impl FnMut(NativeOpenSourceRow)) -> Result<(), E> {
        use NativeOpenSourceDomain::{
            Bootstrap as B, FormatControl as C, OpenImport as I, SourceRoot as S,
        };
        let mut row = |domain, role, layout, ipc_bytes, max_simultaneous| {
            emit(NativeOpenSourceRow {
                domain,
                role,
                layout,
                ipc_bytes,
                max_simultaneous,
            })
        };
        for (role, l) in [
            "account",
            "source",
            "gate",
            "readiness",
            "source-retirement",
            "import-retirement",
            "format-retirement",
        ]
        .into_iter()
        .zip(self.import)
        {
            row(
                if matches!(role, "account" | "source" | "source-retirement") {
                    S
                } else {
                    I
                },
                role,
                l,
                0,
                1,
            );
        }
        let byte = |n| Layout::array::<u8>(n).map_err(|_| E::Capacity);
        row(
            I,
            "initial-cancellation",
            byte(self.initial_cancellation_bytes)?,
            0,
            1,
        );
        row(C, "same-driver-control-scope", self.control_scope, 0, 1);
        row(B, "bootstrap-scope", self.bootstrap_scope, 0, 1);
        row(B, "prejob-node", self.execution.prejob_node, 16, 1);
        for (role, l) in ["ping-scope", "ping-bridge"]
            .into_iter()
            .zip(self.ping_control)
        {
            row(B, role, l, 0, 1);
        }
        // All three actual source operations may retain their own Cells/owners
        // independently. Two observed PINGs can overlap before real free.
        for (index, family) in self.ping.into_iter().enumerate() {
            row(
                B,
                ["ping-wake", "ping-payload", "ping-ack-stage"][index],
                family[0].layout,
                [17, 8, 8][index],
                2,
            );
            row(
                B,
                ["ping-wake-owner", "ping-payload-owner", "ping-stage-owner"][index],
                self.ping_owner,
                0,
                2,
            );
        }
        row(
            B,
            "metadata-ready-working",
            self.metadata_ready,
            prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES,
            1,
        );
        for (role, l) in [
            "event-canonical-arc",
            "event-charge-owner",
            "snapshot-working",
            "ack-working",
            "event-frame-working",
            "server-frame-owner",
            "event-prelude-working",
            "event-initial-working",
        ]
        .into_iter()
        .zip(self.event)
        {
            let count = match role {
                "event-charge-owner" => (self.h2_slots + 2) * 2 + self.h2_slots + 1 + 2,
                "event-frame-working" | "server-frame-owner" => {
                    self.event_slots + self.h2_slots + 3
                }
                "snapshot-working" => 2,
                _ => 1,
            };
            row(
                B,
                role,
                l,
                if role == "event-prelude-working" || role == "event-initial-working" {
                    144
                } else {
                    0
                },
                count,
            );
        }
        // Submit's DTO moves into the record/adapter; the serial raw driver
        // can additionally own ONE current control DTO. No max-outstanding64
        // multiplier is applied to this SAME operation's input owners.
        for (role, l) in [
            ("request-invoice-arc", self.execution.request_invoice_arc),
            (
                "request-validation",
                self.execution.request_validation_working,
            ),
            (
                "request-construction",
                self.execution.request_construction_working,
            ),
            ("request-owned-heap-upper", self.request_heap_upper),
        ] {
            row(B, role, l, 0, 2);
        }
        row(
            B,
            "control-request-working",
            self.control_request_working,
            0,
            1,
        );
        row(B, "input-body-working", self.request_body_working, 0, 1);
        row(
            B,
            "input-body-bytes",
            byte(self.max_request_body_bytes)?,
            self.max_request_body_bytes,
            1,
        );
        for (role, l) in [
            "ended-body-bytes",
            "ended-body-box",
            "ended-body-validation",
        ]
        .into_iter()
        .zip(self.execution.ended_body)
        {
            row(
                B,
                role,
                l,
                if role == "ended-body-bytes" {
                    self.max_request_body_bytes
                } else {
                    0
                },
                1,
            );
        }
        for (role, l) in [
            "submit-working",
            "policy-working",
            "record-id-working",
            "record-plus-owned-children",
            "adapter-plus-owned-children",
        ]
        .into_iter()
        .zip(self.admission)
        {
            row(B, role, l, 0, 1);
        }
        for (role, l) in [
            ("execution-scope-arc", self.execution.scope_arc),
            ("monitor-working", self.execution.monitor_working),
            ("callback-working", self.execution.callback_working),
            ("timing-arc", self.execution.timing_arc),
            ("progress-arc", self.execution.progress_arc),
            ("digest-working", self.execution.digest_working),
            (
                "execution-record-working",
                self.execution.execution_record_working,
            ),
            ("context-working", self.execution.context_working),
            ("result-data-working", self.execution.result_data_working),
            (
                "alias-drop-working",
                crate::hdfs_session_alias_drop_working_layout()?,
            ),
        ] {
            row(B, role, l, 0, 1);
        }
        row(
            B,
            "execution-id-children",
            byte(
                4 * self.execution.max_actual_job_id_bytes
                    + 7
                    + 8
                    + self.execution.actual_result_sha256_bytes,
            )?,
            0,
            1,
        );
        let task = self.execution.unit_multi;
        row(B, "monitor-task-cell", task.cell.layout, 0, 1);
        row(B, "monitor-task-invoice", task.invoice.layout, 0, 1);
        if let Some(p) = task.future_box {
            row(B, "monitor-task-future-box", p.layout, 0, 1);
        }
        let block = self.execution.blocking;
        row(B, "callback-task-cell", block.cell.layout, 0, 1);
        row(B, "callback-task-invoice", block.invoice.layout, 0, 1);
        if let Some(p) = block.closure_box {
            row(B, "callback-task-closure-box", p.layout, 0, 1);
        }
        row(
            B,
            "execution-task-charge-owner",
            self.execution.task_charge_owner,
            0,
            2,
        );
        let input_count = self.h2_slots + 2;
        for (role, p) in [
            "message-bytes",
            "message-bytes-shared",
            "message-bytes-invoice",
        ]
        .into_iter()
        .zip(self.input_backing)
        {
            row(
                B,
                role,
                p.layout,
                if role == "message-bytes" {
                    p.layout.size()
                } else {
                    0
                },
                input_count,
            );
        }
        row(
            B,
            "input-recv-cell",
            self.receive_cell[0].layout,
            0,
            input_count,
        );
        row(
            B,
            "output-send-cell",
            self.send_cell[0].layout,
            0,
            self.h2_slots + 1,
        );
        for (role, p) in ["output-encoder-data", "output-encoder-continuation"]
            .into_iter()
            .zip(self.encoder)
        {
            row(B, role, p.layout, 0, 1);
        }
        let frame = self
            .max_event_body_bytes
            .checked_add(
                prisena_format_plugin_contract::native_job_event_prelude::RAW_PREFIX_BYTES + 5,
            )
            .ok_or(E::Capacity)?;
        // Existing queue8 + transport8 + producer/dequeue/encoder3. Frames
        // retain exact original debts through all aliases; ACK is not free.
        row(
            B,
            "output-frame-bytes",
            byte(frame)?,
            frame,
            self.event_slots + self.h2_slots + 3,
        );
        let snapshot_heap = self
            .max_event_body_bytes
            .checked_add(prisena_format_plugin_contract::MAX_OPERATION_DIAGNOSTIC_BYTES)
            .ok_or(E::Capacity)?;
        row(B, "snapshot-owned-children", byte(snapshot_heap)?, 0, 2);
        row(
            B,
            "ack-owned-children",
            byte(self.max_event_body_bytes)?,
            0,
            1,
        );
        row(
            B,
            "snapshot-box",
            Layout::new::<prisena_format_plugin_contract::grpc_wire::JobSnapshot>(),
            0,
            2,
        );
        row(B, "output-encoding-sha", Layout::new::<Sha256>(), 0, 1);
        row(
            B,
            "snapshot-event-working",
            Layout::new::<prisena_format_plugin_contract::grpc_wire::JobEvent>(),
            0,
            3,
        );
        Ok(())
    }
    /// The actual format supplies P+W from its own fixed source getter. This
    /// scalar is DATA, not caller-selected money or a qualification constructor.
    /// For this path encodedVec + journalVec + actual response ArcInner AND
    /// lazy base-adoption backing each reserve SAME Values before construction.
    /// Their simultaneous actual owned heap therefore cannot exceed that SAME
    /// Values capacity. Its independent IPC subshare uses this conservation
    /// bound; it is not an allocator price. A future domain change must derive
    /// this again, rather than reusing this proof by a format label.
    pub fn requirements_with_format_values_limit(
        &self,
        format_values: usize,
    ) -> Result<NativeHdfsOpenSourceRequirements, E> {
        if format_values == 0 || format_values > 64 * 1024 * 1024 {
            return Err(E::Capacity);
        }
        let mut live = 0usize;
        let mut ipc = 0usize;
        let mut control = 0usize;
        let mut failed = false;
        let mut d = Sha256::new();
        d.update(b"prisena/native-open-actual-source-inputs/v1\0");
        for text in [
            std::env::consts::OS,
            std::env::consts::ARCH,
            "parquet.open.v1",
        ] {
            d.update((text.len() as u64).to_be_bytes());
            d.update(text.as_bytes());
        }
        self.visit(|r| {
            d.update([match r.domain {
                NativeOpenSourceDomain::SourceRoot => 1,
                NativeOpenSourceDomain::OpenImport => 2,
                NativeOpenSourceDomain::Bootstrap => 3,
                NativeOpenSourceDomain::FormatControl => 4,
            }]);
            d.update((r.role.len() as u64).to_be_bytes());
            d.update(r.role.as_bytes());
            for n in [
                r.layout.size(),
                r.layout.align(),
                r.ipc_bytes,
                r.max_simultaneous,
            ] {
                d.update((n as u64).to_be_bytes());
            }
            let sum = |n: &mut usize, v: usize| {
                if let Some(next) = v
                    .checked_mul(r.max_simultaneous)
                    .and_then(|v| n.checked_add(v))
                {
                    *n = next;
                    true
                } else {
                    false
                }
            };
            if r.domain == NativeOpenSourceDomain::Bootstrap {
                failed |= !sum(&mut live, r.layout.size());
                failed |= !sum(&mut ipc, r.ipc_bytes);
            }
            if r.domain == NativeOpenSourceDomain::FormatControl {
                failed |= !sum(&mut control, r.layout.size());
            }
        })?;
        for n in [
            format_values,
            self.control_ipc_bytes,
            self.event_slots,
            self.h2_slots,
            self.max_request_body_bytes,
            self.max_event_body_bytes,
        ] {
            d.update((n as u64).to_be_bytes());
        }
        if failed || live > 64 * 1024 * 1024 || ipc > 64 * 1024 * 1024 {
            return Err(E::Capacity);
        }
        let bootstrap = BootstrapRequirements {
            live_bytes: live,
            ipc_bytes: ipc,
        };
        bootstrap.validate().map_err(|_| E::Capacity)?;
        Ok(NativeHdfsOpenSourceRequirements {
            bootstrap,
            control_bytes: control,
            control_ipc_bytes: self.control_ipc_bytes,
            output_ipc_bytes: format_values,
            digest: d.finalize().into(),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pure_raw_open_source_is_positive_and_separates_original_and_process_banks() {
        let raw = native_hdfs_open_source_raw_inputs().unwrap();
        let one = raw
            .requirements_with_format_values_limit(24 * 1024 * 1024)
            .unwrap();
        let two = native_hdfs_open_source_raw_inputs()
            .unwrap()
            .requirements_with_format_values_limit(24 * 1024 * 1024)
            .unwrap();
        assert_eq!(one, two);
        assert_ne!(one.digest, [0; 32]);
        assert!(one.bootstrap.live_bytes > raw.request_heap_upper.size());
        assert!(one.bootstrap.live_bytes + one.control_bytes + 28 * 1024 * 1024 < 64 * 1024 * 1024);
        assert_eq!(one.output_ipc_bytes, 24 * 1024 * 1024);
        assert_eq!(one.control_bytes, raw.control_scope.size());
        assert_eq!(
            one.control_ipc_bytes,
            prisena_format_plugin_contract::reader_range::HEADER_BYTES
        );
        let mut rows = 0;
        raw.visit(|row| {
            assert!(row.max_simultaneous > 0);
            assert!(row.ipc_bytes <= row.layout.size());
            assert!(!row.role.contains("process"));
            rows += 1;
        })
        .unwrap();
        assert!(rows > 50);
        assert!(raw.requirements_with_format_values_limit(0).is_err());
        assert_ne!(
            one.digest,
            raw.requirements_with_format_values_limit(16 * 1024 * 1024)
                .unwrap()
                .digest
        );
    }
}
