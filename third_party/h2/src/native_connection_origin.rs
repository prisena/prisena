//! Source-private actual existing transport affinity, not a generation minter.
//! This proves only local object identity. Actual inherited IO, validated lane
//! binding, full epoch and trusted peer PID must be joined by the real caller.
use std::{fmt, sync::Arc};
pub(crate) trait SourceOrigin: Send + Sync + 'static {
    fn enable_raw_request_profile(&self) -> Result<(), crate::native_read::NativeCurrentReadError>;
    fn notify_raw_read_ready(&self) -> Result<(), crate::native_read::NativeCurrentReadError>;
    fn install_raw_read_resolver(
        &self,
        stream: u32,
        kind: crate::native_read::NativeRawPrefixKind,
        resolver: std::sync::Weak<dyn crate::native_read::NativeRawReadResolver>,
    ) -> Result<(), crate::native_read::NativeCurrentReadError>;
    fn raw_read_route(
        &self,
        stream: u32,
        waker: &std::task::Waker,
    ) -> Result<
        Option<crate::native_read::NativeRawReadRoute>,
        crate::native_read::NativeCurrentReadError,
    >;

    fn adopt_inner_control(
        self: Arc<Self>,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<crate::native_inner::NativeInnerRetirement, bytes::native_funding::Error>;
    fn retire_inner_control(
        self: Arc<Self>,
        owner: crate::native_inner::Marker,
    ) -> crate::native_inner::Attempt;

    fn request_prepared_bootstrap_wake(
        &self,
        wake: crate::native_bootstrap::PreparedBootstrapWake,
    ) -> Result<(), crate::native_bootstrap::PreparedBootstrapWake>;
    fn retire_known_rejected_written_bootstrap(
        &self,
        selector: &[u8; 8],
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<crate::native_bootstrap::BootstrapWake, crate::native_read::NativeCurrentReadError>;
    fn request_bootstrap_wake(
        &self,
        wake: crate::native_bootstrap::BootstrapWake,
    ) -> Result<(), crate::native_bootstrap::BootstrapWake>;

    fn install_raw_response_header_scope(
        &self, stream: u32, scope: &bytes::native_funding::ScopeRef,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), crate::native_read::NativeCurrentReadError>;

    fn before_client_frame(
        &self,
        header: &[u8; 9],
    ) -> Result<
        crate::native_raw_response_metadata::ClientFramePlan,
        crate::native_read::NativeCurrentReadError,
    >;
    fn finish_client_metadata(
        &self,
        frame: &crate::native_raw_response_metadata::PreflightedMetadataFrame,
    ) -> Result<(), crate::native_read::NativeCurrentReadError>;
    fn native_ping_staging_scope(
        &self,
    ) -> Result<Option<bytes::native_funding::ScopeRef>, crate::native_read::NativeCurrentReadError>;
    fn check_native_ping_ack(
        &self,
        selector: &[u8; 8],
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<(), crate::native_read::NativeCurrentReadError>;
    fn finish_native_ping_ack(
        &self,
        selector: &[u8; 8],
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<crate::native_bootstrap::BootstrapWake, crate::native_read::NativeCurrentReadError>;
    fn native_ping_pending(&self) -> Result<bool, crate::native_read::NativeCurrentReadError>;
    fn stream_store_capacity(&self) -> Result<usize, bytes::native_funding::Error>;
    fn known_stream_and_frame_source_fee_owners_4_8(
        &self,
    ) -> Result<[usize; 2], bytes::native_funding::Error>;
    fn known_stream_and_frame_source_allocations_4_8(
        &self,
    ) -> Result<([usize; 2], [(usize, std::alloc::Layout); 4]), bytes::native_funding::Error>;
    fn known_stream_and_frame_capacities_4_8(
        &self,
    ) -> Result<(usize, usize), bytes::native_funding::Error>;
    fn install_known_stream_and_frame_base_4_8(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(usize, usize), bytes::native_funding::Error>;
    fn install_known_stream_store_base_4_8(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<usize, bytes::native_funding::Error>;

    fn install_stream_store_base(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), bytes::native_funding::Error>;
}
/// Clone of the ACTUAL existing h2 Streams inner Arc, not a new carrier Arc.
/// No pointer/Weak/raw Arc or arbitrary-number constructor is exposed.
#[derive(Clone)]
pub struct NativeConnectionOrigin {
    source: Arc<dyn SourceOrigin>,
}
/// Outside physical owner of the same actual Inner Arc, never peer Ready.
pub use crate::native_inner::NativeInnerRetirement;
impl NativeConnectionOrigin {
    /// Actual DATA-prefix (vectored/scalar), HEADERS, CONTINUATION and fixed
    /// PING wire storage source bounds. Header input is the selected source
    /// profile, never a peer amount or a grant to allocate outside an original.
    pub fn native_write_source_capacities(
        header_list_bytes: usize,
    ) -> Result<[usize; 5], bytes::native_funding::Error> {
        crate::codec::native_write_source_capacities(header_list_bytes)
    }

    /// Actual private native stream-state family; quantities only.
    pub fn native_stream_state_requested_layouts() -> [bytes::native_funding::RequestedLayout; 1] {
        crate::native_current::native_stream_state_requested_layouts()
    }
    /// Match only the actual pinned native stream-state constructor layouts.
    pub fn matches_native_stream_state_layouts(
        actual: &[bytes::native_funding::RequestedLayout],
    ) -> bool {
        crate::native_current::matches_native_stream_state_layouts(actual)
    }
    pub(crate) fn enable_raw_request_profile(
        &self,
    ) -> Result<(), crate::native_read::NativeCurrentReadError> {
        self.source.enable_raw_request_profile()
    }
    /// Wake the existing same-origin raw reader after an actual source record
    /// becomes ready. This grants no scope, currency or source authority.
    pub fn notify_raw_read_ready(&self) -> Result<(), crate::native_read::NativeCurrentReadError> {
        self.source.notify_raw_read_ready()
    }
    pub(crate) fn install_raw_response_header_scope(
        &self, expected: &Self, stream: u32, scope: &bytes::native_funding::ScopeRef,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), crate::native_read::NativeCurrentReadError> {
        if !self.is_same_connection(expected) {
            return Err(crate::native_read::NativeCurrentReadError);
        }
        self.source.install_raw_response_header_scope(stream, scope, base)
    }

    pub(crate) fn install_raw_read_resolver(
        &self,
        stream: u32,
        kind: crate::native_read::NativeRawPrefixKind,
        resolver: std::sync::Weak<dyn crate::native_read::NativeRawReadResolver>,
    ) -> Result<(), crate::native_read::NativeCurrentReadError> {
        self.source
            .install_raw_read_resolver(stream, kind, resolver)
    }
    pub(crate) fn raw_read_route(
        &self,
        stream: u32,
        waker: &std::task::Waker,
    ) -> Result<
        Option<crate::native_read::NativeRawReadRoute>,
        crate::native_read::NativeCurrentReadError,
    > {
        self.source.raw_read_route(stream, waker)
    }
    /// Actual complete ordinary-born frame9/raw selector controller layout.
    pub fn raw_read_stage_requested_layout() -> std::alloc::Layout {
        crate::codec::native_raw_read_stage_requested_layout()
    }
    /// Fixed frame header, WINDOW_UPDATE increment and maximum raw prefix storage.
    pub const fn raw_read_stage_fixed_ipc_bytes() -> usize {
        crate::frame::HEADER_LEN
            + crate::frame::WindowUpdate::PAYLOAD_LEN
            + crate::native_message_stage::NativeRawMessageStage::fixed_ipc_bytes(
                crate::native_message_stage::NativeRawPrefixKind::Request,
            )
    }

    /// Exact nongeneric current header-block Partial controller, independent
    /// of its original-paid byte/HeaderMap children and persistent decoder.
    pub fn decoder_partial_current_requested_layouts() -> [bytes::native_funding::RequestedLayout; 1]
    {
        crate::codec::native_decoder_partial_requested_layouts()
    }

    /// Exact nongeneric actual Inner Arc, selected native Mutex backend and
    /// outside original Owner Box. Child payloads/controllers remain separate.
    pub fn inner_control_requested_layouts(
    ) -> Result<[bytes::native_funding::RequestedLayout; 3], bytes::native_funding::Error> {
        crate::proto::native_inner_control_requested_layouts()
    }
    /// Cold-adopt only the SAME ordinary-born actual Inner. No generic C/B,
    /// quantity, Role or remote identity selects a base or proves qualification.
    /// # Safety
    /// Caller proves actual inherited IO/source/epoch and genuine canonical
    /// base, serializes native cold adoption through its existing gate, prepays
    /// the complete outside fixed keeper slot before construction, and keeps
    /// that slot outside every source owning root through physical retirement.
    /// Scope/ledger must contain NO reference back to this Inner/Origin.
    pub unsafe fn try_adopt_inner_control(
        &self,
        expected: &Self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<NativeInnerRetirement, bytes::native_funding::Error> {
        if !self.is_same_connection(expected) {
            return Err(bytes::native_funding::Error::ScopeMismatch);
        }
        self.source.clone().adopt_inner_control(base)
    }

    /// Actual mapped DATA and CONTINUATION current storage, independently of
    /// queue Cells and byte backings. Fixed caller must select B; quantity only.
    pub fn encoder_current_requested_layouts<B>() -> [bytes::native_funding::RequestedLayout; 2] {
        crate::proto::native_encoder_current_requested_layouts::<B>()
    }

    /// Exact current SEND queue Cell of the actual selected source B. Pure
    /// quantity only; the independent fixed caller/source must select B, same
    /// stream original and explicit IPC0. No generic type grants base funds.
    pub fn send_frame_current_requested_layouts<B>() -> [bytes::native_funding::RequestedLayout; 1]
    {
        crate::proto::native_send_frame_current_requested_layouts::<B>()
    }

    /// Exact nongeneric pointer-only Frame/Event slot array and real Invoice.
    /// This pure quantity supplies no base, Scope, current or reader authority.
    pub fn frame_buffer_requested_layouts(
        capacity: usize,
    ) -> Result<[bytes::native_funding::RequestedLayout; 2], bytes::native_funding::Error> {
        crate::proto::native_frame_buffer_requested_layouts(capacity)
    }
    /// Actual current RecvEvent Cell for the fixed source type, not generic
    /// payload assigned to base. Raw byte children retain independent IPC.
    pub fn recv_event_current_requested_layouts() -> [bytes::native_funding::RequestedLayout; 1] {
        crate::proto::native_recv_event_cell_requested_layouts()
    }
    /// Read-only SAME Inner preflight: both actual Store/Recv capacities must
    /// be0/4/8. No reserve, adoption or constructor. Caller preflights BOTH
    /// actual lanes before either lane's cold adoption; install rechecks races.
    pub fn known_stream_and_frame_capacities_4_8(
        &self,
    ) -> Result<(usize, usize), bytes::native_funding::Error> {
        self.source.known_stream_and_frame_capacities_4_8()
    }
    /// Read only the SAME actual paid Store/Recv arrays and invoices.
    /// Returned addresses/Layout are transient source observations, never owners,
    /// Scope, current, qualification or physical-free evidence. Caller retains
    /// this origin and independently excludes growth while binding an observer.
    pub fn known_stream_and_frame_source_allocations_4_8(
        &self,
    ) -> Result<([usize; 2], [(usize, std::alloc::Layout); 4]), bytes::native_funding::Error> {
        self.source.known_stream_and_frame_source_allocations_4_8()
    }

    /// Read only each actual typed Store/Recv Invoice's held fee-owner Box
    /// identity. This supplies no owner, Scope, grant or physical-free fact.
    pub fn known_stream_and_frame_source_fee_owners_4_8(
        &self,
    ) -> Result<[usize; 2], bytes::native_funding::Error> {
        self.source.known_stream_and_frame_source_fee_owners_4_8()
    }

    /// SAME actual Inner transaction prevalidates BOTH real ordinary source
    /// capacities0/4/8 before paying/adopting either; >=16 refuses up front.
    /// Only financial structural subset, never Source/reading Ready.
    pub fn try_install_known_stream_and_frame_base_4_8(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(usize, usize), bytes::native_funding::Error> {
        self.source.install_known_stream_and_frame_base_4_8(base)
    }

    // Actual same Inner/stream source lookup BEFORE any client payload buffer,
    // HPACK/header/Frame constructors. No first pending or caller-supplied scope.
    pub(crate) fn finish_client_metadata(
        &self,
        frame: &crate::native_raw_response_metadata::PreflightedMetadataFrame,
    ) -> Result<(), crate::native_read::NativeCurrentReadError> {
        if !frame.same_issuer(self) {
            return Err(crate::native_read::NativeCurrentReadError);
        }
        self.source.finish_client_metadata(frame)
    }
    pub(crate) fn before_client_frame(
        &self,
        header: &[u8; 9],
    ) -> Result<
        crate::native_raw_response_metadata::ClientFramePlan, crate::native_read::NativeCurrentReadError,
    >
    {
        let mut plan = self.source.before_client_frame(header)?;
        if let crate::native_raw_response_metadata::ClientFramePlan::Metadata(frame) = &mut plan {
            frame
                .bind_issuer(self)
                .map_err(|_| crate::native_read::NativeCurrentReadError)?;
        }
        Ok(plan)
    }
    /// Exact source current families ONLY: wake Cell contains full17B envelope;
    /// NativePing/PONG current Cell contains opaque8B and SAME scope/fee. These
    /// are NEVER structural-base families, independent of Role or equal size.
    pub fn native_ping_source_requested_layouts() -> [[bytes::native_funding::RequestedLayout; 1]; 3]
    {
        [
            crate::native_bootstrap::requested_cell_layouts(),
            crate::native_ping::requested_layouts(),
            crate::native_ping::stage_requested_layouts(),
        ]
    }
    /// Source-owned explicit IPC by its actual private type family. Unknown
    /// requests refuse; caller separately checks full original/source binding.
    pub fn native_ping_ipc_bytes(
        actual: &[bytes::native_funding::RequestedLayout],
    ) -> Option<usize> {
        if crate::native_bootstrap::matches_cell_layouts(actual) {
            Some(17)
        } else if crate::native_ping::matches(actual) || crate::native_ping::matches_stage(actual) {
            Some(8)
        } else {
            None
        }
    }

    /// Enqueue one already original-paid selector wake on THIS SAME source's
    /// existing single Actions slot/driver. No Hyper/Tonic generic service or
    /// response Future, queue, FD/task/connection/captured clone is constructed.
    /// Exact independently retained expected origin must match; scopeNone,
    /// unselected/zero/foreignScope, duplicate/busy/failed sources refuse with
    /// the SAME unused wake owner. Completion here is only local enqueue,
    /// NEVER ACK, peer Ready, Source/profile or physical retirement evidence.
    pub fn request_bootstrap_wake(
        &self,
        expected: &Self,
        wake: crate::native_bootstrap::BootstrapWake,
    ) -> Result<(), crate::native_bootstrap::BootstrapWake> {
        if !self.is_same_connection(expected) || !wake.has_bound_native_selector() {
            return Err(wake);
        }
        self.source.request_bootstrap_wake(wake)
    }

    /// Queue the actual alreadyconstructed/prepaidCell on the SAME writer.
    /// No newfee/Box/Scope grant after descriptor sent or current closes.
    pub fn request_prepared_bootstrap_wake(
        &self,
        expected: &Self,
        wake: crate::native_bootstrap::PreparedBootstrapWake,
    ) -> Result<(), crate::native_bootstrap::PreparedBootstrapWake> {
        if !self.is_same_connection(expected) || !wake.is_bound() {
            return Err(wake);
        }
        self.source.request_prepared_bootstrap_wake(wake)
    }
    /// Consume one real written17 Cell after actual samefulltuple Worker
    /// Rejected+ValuesRetired+ControlRetired and selector Discard consumption.
    /// Not an ACK/Ready/current revival or generic missing-cell success.
    /// # Safety
    /// Caller owns the actualsource verified threephase rejection proof and
    /// same frozen selector/origin/scope, not wiremagic/cancel/absence/timeout.
    pub unsafe fn retire_known_rejected_written_bootstrap(
        &self,
        expected: &Self,
        selector: &[u8; 8],
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<(), crate::native_read::NativeCurrentReadError> {
        if !self.is_same_connection(expected) {
            return Err(crate::native_read::NativeCurrentReadError);
        }
        let wake = self
            .source
            .retire_known_rejected_written_bootstrap(selector, scope)?;
        drop(wake);
        Ok(())
    }
    /// Whether this same source's single selected wake awaits a real ACK.
    /// Local enqueue/write completion never releases this phase gate.
    pub fn bootstrap_wake_is_pending(
        &self,
        expected: &Self,
    ) -> Result<bool, bytes::native_funding::Error> {
        if !self.is_same_connection(expected) {
            return Err(bytes::native_funding::Error::ScopeMismatch);
        }
        self.source
            .native_ping_pending()
            .map_err(|_| bytes::native_funding::Error::UnknownOwnership)
    }
    pub(crate) fn native_ping_staging_scope(
        &self,
    ) -> Result<Option<bytes::native_funding::ScopeRef>, crate::native_read::NativeCurrentReadError>
    {
        self.source.native_ping_staging_scope()
    }
    pub(crate) fn check_native_ping_ack(
        &self,
        selector: &[u8; 8],
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<(), crate::native_read::NativeCurrentReadError> {
        self.source.check_native_ping_ack(selector, scope)
    }
    pub(crate) fn finish_native_ping_ack(
        &self,
        selector: &[u8; 8],
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<(), crate::native_read::NativeCurrentReadError> {
        // The actual wake Cell is removed under its source lock, but consuming
        // original/loan callbacks run only after that lock guard has gone.
        drop(self.source.finish_native_ping_ack(selector, scope)?);
        Ok(())
    }
    /// Actual SAME source store capacity read under its original Inner Mutex.
    /// Pure quantity observation, not a payer, part amount or Ready witness.
    pub fn stream_store_capacity(&self) -> Result<usize, bytes::native_funding::Error> {
        self.source.stream_store_capacity()
    }
    /// Financial-only known subset: under ONE actual source Mutex validate
    /// capacity0/4/8 BEFORE adoption and return its real initial capacity. A
    /// Scope for this subset independently refuses future unknowncapacity16+.
    /// This is not full Source installation or a reading/Ready token.
    pub fn try_install_known_stream_store_base_4_8(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<usize, bytes::native_funding::Error> {
        self.source.install_known_stream_store_base_4_8(base)
    }

    /// Install ONLY actual source-owned structural pointer store backing on
    /// this SAME opaque connection. This is a PARTIAL source operation, not a
    /// full constructor/profile/three-part installer or peer Ready token.
    pub fn try_install_stream_store_base(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), bytes::native_funding::Error> {
        self.source.install_stream_store_base(base)
    }
    /// Exact private Slot-array + Invoice family for real source capacities.
    /// Slots hold affine current-owned pointers and indices, no inline IDs/data.
    pub fn stream_store_requested_layouts(
        capacity: usize,
    ) -> Result<[bytes::native_funding::RequestedLayout; 2], bytes::native_funding::Error> {
        crate::proto::native_store_requested_layouts(capacity)
    }
    /// Reconstruct source-private capacity/Slot/Invoice; Role/size coincidence
    /// cannot choose base. Caller independently proves genuine source origin.
    pub fn matches_stream_store_layouts(actual: &[bytes::native_funding::RequestedLayout]) -> bool {
        crate::proto::matches_native_store_layouts(actual)
    }

    pub(crate) fn from_existing<T: SourceOrigin>(source: Arc<T>) -> Self {
        Self { source }
    }
    /// Same actual source object, even if wire epochs/IDs happen to be equal.
    /// This alone grants no base debit, Ready, Source/profile or native authority.
    pub fn is_same_connection(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.source, &other.source)
    }
}
impl fmt::Debug for NativeConnectionOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeConnectionOrigin")
            .finish_non_exhaustive()
    }
}

impl NativeConnectionOrigin {
    /// Readonly fixed receiver wire/partial/minimum DATA frame source bounds.
    /// This creates no source original and changes no protocol configuration.
    pub fn native_read_source_capacities(
        header_list_bytes: usize,
    ) -> Result<[usize; 3], bytes::native_funding::Error> {
        crate::codec::native_read_source_capacities(header_list_bytes)
    }
}

impl NativeConnectionOrigin {
    /// Pure fixed producer schema/source quantities, never a metadata role.
    pub const fn raw_response_metadata_fields() -> [(&'static str, &'static str); 2] {
        crate::native_raw_response_metadata::NativeRunJobsResponseMetadata::FIELDS
    }
    /// Fixed metadata producer field name; a quantity helper grants no role.
    pub const fn raw_response_metadata_mode_name() -> &'static str {
        crate::native_raw_response_metadata::NativeRunJobsResponseMetadata::MODE_NAME
    }
    /// Source-derived maximum wire and HPACK capacities for the fixed metadata.
    pub fn raw_response_metadata_encoded_capacities()
    -> Result<[usize; 2], bytes::native_funding::Error> {
        crate::native_raw_response_metadata::NativeRunJobsResponseMetadata::encoded_capacities()
    }
    /// Complete source getter for each fixed metadata wire or field backing.
    pub fn raw_response_metadata_receive_bytes_layouts()
    -> Result<[[bytes::native_funding::RequestedLayout; 3]; 4], bytes::native_funding::Error> {
        crate::native_raw_response_metadata::NativeRunJobsResponseMetadata::receive_bytes_layouts()
    }
    /// Complete source getter for the one preflighted two-key metadata map.
    pub fn raw_response_metadata_receive_maps()
    -> Result<[[http::native_funding::RequestedLayout; 4]; 1], http::native_funding::Error> {
        crate::native_raw_response_metadata::NativeRunJobsResponseMetadata::receive_map_layouts()
    }
    /// Maximum overlapping wire and field byte IPC for the same original.
    pub fn raw_response_metadata_receive_ipc_bytes() -> Result<usize, bytes::native_funding::Error>
    {
        crate::native_raw_response_metadata::NativeRunJobsResponseMetadata::receive_ipc_bytes()
    }
}
