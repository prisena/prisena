//! Same actual connection/stream original lookup BEFORE payload/HPACK allocation.
//! No callback, scope link or raw header creates current/Source/Ready authority.
pub use crate::native_message_stage::{
    NativeRawMessageStage, NativeRawPrefixKind, NativeRawPrefixScope,
};
use bytes::native_funding::ScopeRef;
use std::{
    fmt,
    sync::{Arc, Weak},
};

/// Fixed refusal before native frame payload or HPACK constructors.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeCurrentReadError;

/// Actual server builder's inherited IO lane, selected only at its two concrete
/// source call sites. It is correlation, not a payer, Role, budget or wire label.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeServerLane {
    /// The actual existing Control server builder/IO.
    Control,
    /// The actual existing Bulk server builder/IO.
    Bulk,
}

/// ACTUAL fixed PING8 selector staging and partial-read position. It creates no
/// Scope/owner/nonce/account/permission. Each genuine receiver owns ONE complete
/// instance (planned as an original-paid Box pointer in the outer controller).
/// This phase declares the type; actual receiver wiring/funding is separate.
/// Its entire actual Layout +IPC8 are charged before native use, independently
/// from structural9B prefix and highwater. Partial polls never require a new
/// payload array or an arbitrary first-pending payer.
#[repr(C)]
pub struct NativePingSelectorStorage {
    bytes: [u8; 8],
    read_position: usize,
}
impl NativePingSelectorStorage {
    /// Create empty staging only; caller must independently prepay/adopt its
    /// actual outer storage before native use. This does not supply an owner.
    pub const fn new() -> Self {
        Self {
            bytes: [0; 8],
            read_position: 0,
        }
    }
    /// Observe this exact storage and position Layout, without paying it or
    /// claiming that a real receiver currently owns/uses it.
    pub fn requested_layout() -> std::alloc::Layout {
        std::alloc::Layout::new::<Self>()
    }
    /// Borrow only the not-yet-filled suffix of this same staging instance.
    pub fn remaining_mut(&mut self) -> &mut [u8] {
        &mut self.bytes[self.read_position..]
    }
    /// Record actual read bytes, refusing overflow without resetting identity.
    pub fn advance(&mut self, amount: usize) -> Result<(), NativeCurrentReadError> {
        self.read_position = self
            .read_position
            .checked_add(amount)
            .filter(|position| *position <= self.bytes.len())
            .ok_or(NativeCurrentReadError)?;
        Ok(())
    }
    /// Borrow all8 bytes only when complete; no copy, payer or owner is made.
    pub fn selector(&self) -> Option<&[u8; 8]> {
        if self.read_position == self.bytes.len() {
            Some(&self.bytes)
        } else {
            None
        }
    }
    /// Reuse physical storage only AFTER a bound/discarded actual frame ends.
    /// This clears no registry tuple/consumed/replay state and creates no new
    /// selector/attempt. Unknown/fatal ownership retains the original state.
    pub fn clear_after_frame(&mut self) {
        self.bytes.fill(0);
        self.read_position = 0;
    }
}
impl Default for NativePingSelectorStorage {
    fn default() -> Self {
        Self::new()
    }
}
impl fmt::Debug for NativePingSelectorStorage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativePingSelectorStorage")
            .field("read_position", &self.read_position)
            .finish_non_exhaustive()
    }
}
/// Opaque proof produced only for an actually existing ordinary-setup EMPTY
/// stage Box. It grants no credit/source/payer; the selected Runtime must join
/// its real first prior-original claim and full validated incoming descriptor.
#[derive(Debug)]
pub struct NativePingOrdinaryStageProof {
    origin: crate::native_connection_origin::NativeConnectionOrigin,
}
impl NativePingOrdinaryStageProof {
    pub(crate) fn from_actual_setup(
        origin: crate::native_connection_origin::NativeConnectionOrigin,
    ) -> Self {
        Self { origin }
    }
    /// Compare the real retained source object, not PID/epoch/hash/amount.
    pub fn is_same_connection(
        &self,
        actual: &crate::native_connection_origin::NativeConnectionOrigin,
    ) -> bool {
        self.origin.is_same_connection(actual)
    }
    /// Complete actual epoch Stage Box layout, including its non-credit custody
    /// and physical-slot bookkeeping. No guessed8/16 or base-payload exemption.
    pub fn requested_layout(&self) -> std::alloc::Layout {
        NativePingEpochStage::requested_layout()
    }
}
/// Non-credit attribution/lifetime record for the already actually paid first
/// original epoch stage. No Scope/account/bank/amount/reap authority is held.
#[derive(Debug)]
enum NativePingStageOriginal {
    Metadata144 { _sha256: [u8; 32] },
    ProcessEpoch,
}
#[derive(Debug)]
/// Original-paid PING selector-stage custody for the selected metadata or process epoch.
pub struct NativePingStagePriorCustody {
    _original: NativePingStageOriginal,
    _actor_connection_epoch: u64,
}
impl NativePingStagePriorCustody {
    /// Attribute this actual remote Control OR Bulk stage to the independently
    /// beforeSpawn-paid process original, without a provisional144 or zeroSHA.
    /// This marker grants no ACK/current/body/Source or local refund rights.
    /// # Safety
    /// The actual inherited process source already imported the genuine SAME
    /// epoch original's fixed PingStages obligation: BOTH complete stage Boxes
    /// plus the existing EndedPingStorage shell, IPC8each. Caller joins this
    /// proof's real lane/origin and epoch with its actual startup source. The
    /// outside Host original holds the one whole token until true remote epoch
    /// physical reap. This marker never redebits Shared or an Open/current, and
    /// a peer value/amount/hash/firstpending record cannot establish payment.
    pub unsafe fn from_process_epoch_original(
        proof: &NativePingOrdinaryStageProof,
        actor_connection_epoch: u64,
    ) -> Result<Self, NativeCurrentReadError> {
        let _actual = proof.requested_layout();
        if actor_connection_epoch == 0 {
            return Err(NativeCurrentReadError);
        }
        Ok(Self {
            _original: NativePingStageOriginal::ProcessEpoch,
            _actor_connection_epoch: actor_connection_epoch,
        })
    }

    /// Preserve ONLY a source-checked actual prior sponsor, not a wire claim.
    ///
    /// # Safety
    /// The actual same-origin/lane Runtime receiver has validated full frozen
    ///144/header/original IDs/profile/immutabledeadline and first-epoch binding
    /// to the genuine Host prior-stage loan already committed before144. This
    /// exact ordinary-setup stage Box was previously never HDFS-owned. Caller
    /// checked proof.is_same_connection(actualOrigin) AND complete requested
    /// Layout against independent compiled source, not a frame amount/bool or
    /// first-pending entry. Expired may sponsor only fixed discard/no ACK/no
    /// Account/Scope, never a fresh constructor. No Bootstrap re-debit occurs.
    pub unsafe fn from_source_checked_original(
        proof: &NativePingOrdinaryStageProof,
        frozen_metadata_sha256: [u8; 32],
        actor_connection_epoch: u64,
    ) -> Result<Self, NativeCurrentReadError> {
        let _actual_complete_layout = proof.requested_layout();
        if frozen_metadata_sha256 == [0; 32] || actor_connection_epoch == 0 {
            return Err(NativeCurrentReadError);
        }
        Ok(Self {
            _original: NativePingStageOriginal::Metadata144 {
                _sha256: frozen_metadata_sha256,
            },
            _actor_connection_epoch: actor_connection_epoch,
        })
    }
}
/// The ACTUAL separately boxed Worker receive stage. Its pointer may be stored
/// structurally outside; payload8 + position + complete custody fields are one
/// distinct first-original epoch obligation, never inlined into base payload.
#[derive(Debug)]
pub struct NativePingEpochStage {
    pub(crate) storage: NativePingSelectorStorage,
    prior: Option<NativePingStagePriorCustody>,
}
impl NativePingEpochStage {
    pub(crate) fn ordinary_setup_empty() -> Box<Self> {
        Box::new(Self {
            storage: NativePingSelectorStorage::new(),
            prior: None,
        })
    }
    /// Exact actual complete owner shell, not just selector8/readposition.
    pub fn requested_layout() -> std::alloc::Layout {
        std::alloc::Layout::new::<Self>()
    }
    pub(crate) fn is_adopted(&self) -> bool {
        self.prior.is_some()
    }
    pub(crate) fn adopt(
        &mut self,
        prior: NativePingStagePriorCustody,
    ) -> Result<(), NativeCurrentReadError> {
        if self.prior.is_some() || self.storage.read_position != 0 {
            return Err(NativeCurrentReadError);
        }
        self.prior = Some(prior);
        Ok(())
    }
}

/// A source original lookup result. Each non-ordinary result carries the SAME
/// exact selector; the actual existing registry retains its full admitted tuple.
/// No result may reconstruct or fund an owner from selector/hash/Role/amount.
#[derive(Debug)]
pub enum NativePingReadScope {
    /// Ordinary pre-native/non-selected mode only. NEVER unknown-current fallback.
    None,
    /// Known expired/cancelled original retained/quarantined in the registry;
    /// consume fixed staged bytes with no ACK/native payload constructor.
    Discard {
        /// Exact staged selector whose original tuple remains quarantined.
        selector: [u8; 8],
    },
    /// Unique actual-origin/lane/fulltuple/deadline-checked genuine original.
    /// ACK must use this SAME scope and selector, never a different current.
    Bound {
        /// Exact staged selector checked against the existing original tuple.
        selector: [u8; 8],
        /// Already genuine original scope; never reconstructed from this hash.
        scope: ScopeRef,
    },
}

/// Actual existing same-connection registry, installed before reader polling.
///
/// # Safety
/// Implementation must bind the genuine original current by this actual
/// connection and literal nine-byte frame header, never first-pending/body echo.
/// Returned scope is already genuine, prepaid and closed-source-qualified. The
/// existing actual registry/control backing needs its own original adoption and
/// physical outer-owner/reap policy. Unknown/replayed/unbound streams refuse.
pub unsafe trait NativeCurrentReadResolver: Send + Sync + 'static {
    /// The actual immutable raw source profile, independently of its payer.
    /// None is permitted only for an actual non-raw stream.
    fn raw_message_kind_on_server(
        &self,
        _lane: NativeServerLane,
        _stream: u32,
    ) -> Result<Option<NativeRawPrefixKind>, NativeCurrentReadError> {
        Ok(None)
    }
    /// Adopt the complete ordinary-born frame9/raw stage against the actual
    /// first prior original. Neither the proof nor raw prefix creates money.
    fn adopt_raw_staging_on_server(
        &self,
        _lane: NativeServerLane,
        _proof: &NativeRawReadStageProof,
    ) -> Result<Option<NativeRawStagePriorCustody>, NativeCurrentReadError> {
        Ok(None)
    }
    /// Phase B: independently check committed actual full144SHA/ordinal/Origin,
    /// then prepare without consuming the actual record's one-use reader claim.
    fn prepare_raw_prefix_on_server(
        &self,
        _lane: NativeServerLane,
        _stream: u32,
        _kind: NativeRawPrefixKind,
        _prefix: &[u8],
    ) -> Result<NativeRawPrefixScope, NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }
    /// Recheck the same prepared/claimed source message before each body poll.
    /// Request checks real active input current; Response checks the separately
    /// prepaid frozen delivery future/sequence/recipient fence, including owed
    /// terminal output after admission closes. Neither path re-prepares,
    /// consumes a claim, grants a scope or treats unknown None as ordinary.
    fn check_raw_message_current_on_server(
        &self,
        _lane: NativeServerLane,
        _stream: u32,
        _kind: NativeRawPrefixKind,
        _prefix: &[u8],
        _expected: Option<&ScopeRef>,
    ) -> Result<(), NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }
    /// Known ended only: observe the actual bounded chunks and full fixed identity.
    fn raw_discard_chunk_on_server(
        &self,
        _lane: NativeServerLane,
        _stream: u32,
        _prefix: &[u8],
        _chunk: &[u8],
    ) -> Result<(), NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }
    /// Publish drained_verified only after complete actual-body validation.
    fn finish_raw_discard_on_server(
        &self,
        _lane: NativeServerLane,
        _stream: u32,
        _prefix: &[u8],
    ) -> Result<(), NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }

    /// Adopt only an actually source-proven ordinary-setup EMPTY stage through
    /// the genuine first Host prior original (no Scope/account/money minted).
    /// Before receipt/validation this stays Err, never first-pending fallback.
    fn adopt_ping_staging_on_server(
        &self,
        _lane: NativeServerLane,
        _proof: &NativePingOrdinaryStageProof,
    ) -> Result<Option<NativePingStagePriorCustody>, NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }

    /// Called only after actual paid fixed staging holds all8 selector bytes,
    /// BEFORE allocating/copying a native PING/PONG payload or queued ACK. The
    /// actual same-origin registry proves lane/fulltuple/deadline uniqueness,
    /// independent phase/one-shot state. Unknown/collision/forged is fatal Err;
    /// known expired/cancelled is Discard with full original debt retained.
    fn before_ping_on_server(
        &self,
        _lane: NativeServerLane,
        _selector: &[u8; 8],
        _acknowledgement: bool,
    ) -> Result<NativePingReadScope, NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }
    /// Source-bound client ACK/ordinary lookup. No hook may choose a current
    /// from an opaque hash/first-pending entry; matching actual pending PING
    /// owns the SAME original until ACK/real cleanup. Default remains closed.
    fn before_ping(
        &self,
        _selector: &[u8; 8],
        _acknowledgement: bool,
    ) -> Result<NativePingReadScope, NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }

    /// Called once after the actual HTTP/2 preface succeeds and this server's
    /// real Streams.inner Arc exists, BEFORE the first frame read/payload/HPACK.
    /// Bind this origin to the SAME inherited builder IO, validated lane/epoch
    /// and original Runtime registry. Arrival order/labels cannot create a bind.
    fn server_connection_origin(
        &self,
        _lane: NativeServerLane,
        _origin: crate::native_connection_origin::NativeConnectionOrigin,
    ) -> Result<(), NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }
    /// Real server lane dispatch. A shared registry cannot infer which lane a
    /// colliding literal stream ID came from. Default remains unavailable.
    fn before_frame_on_server(
        &self,
        _lane: NativeServerLane,
        _header: &[u8; 9],
    ) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }
    /// SAME actual lane and already-bound response stream's original payer.
    fn expected_write_scope_on_server(
        &self,
        _lane: NativeServerLane,
        _stream: u32,
    ) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }
    /// Independent HTTP response-header expectation. A process metadata
    /// original returned here never becomes a DATA/body write original.
    fn expected_header_write_scope_on_server(
        &self, lane: NativeServerLane, stream: u32,
    ) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
        self.expected_write_scope_on_server(lane, stream)
    }
    /// SAME real server lane/stream and literal protobuf before construction.
    fn before_raw_message_on_server(
        &self,
        _lane: NativeServerLane,
        _stream: u32,
        _raw: &[u8],
    ) -> Result<(), NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }

    /// No payload copy, HPACK or header object has occurred for this frame.
    fn before_frame(&self, header: &[u8; 9]) -> Result<Option<ScopeRef>, NativeCurrentReadError>;
    /// Independently expected server response payer from the SAME actual
    /// already-bound stream. Header metadata cannot select its own payer.
    fn expected_write_scope(
        &self,
        _actual_stream_id: u32,
    ) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }
    /// Literal full protobuf message, still before decoder-owned construction.
    /// A resolver without the actual raw-body binding must remain unavailable.
    fn before_raw_message(
        &self,
        _actual_stream_id: u32,
        _raw: &[u8],
    ) -> Result<(), NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }
}
/// Opaque clone of an EXISTING actual registry Arc; construction allocates no
/// carrier Arc. Its real outer lifetime remains independently accounted.
#[derive(Clone)]
pub struct NativeCurrentReadHook(Arc<dyn NativeCurrentReadResolver>, Option<NativeServerLane>);
impl NativeCurrentReadHook {
    /// Read the independently bound inherited server lane. This grants no
    /// original, source, process, constructor or allocation permission.
    pub fn actual_server_lane(&self) -> Option<NativeServerLane> {
        self.1
    }

    /// # Safety
    /// The same actual registry/control Arc is original-paid/adopted before
    /// native use. No new account or raw/Weak ownership may escape this wrapper.
    pub unsafe fn from_existing_registry(registry: Arc<dyn NativeCurrentReadResolver>) -> Self {
        Self(registry, None)
    }
    /// Bind this SAME existing registry Arc to the actual Control server IO.
    ///
    /// # Safety
    /// Same original payment/outer-custody requirements as from_existing_registry;
    /// caller uses this only at the genuine Control inherited-IO builder, never
    /// by arrival order, peer labels, Role or a chosen amount. Capture alone is
    /// not a structural installer, generation minter or source qualification.
    pub unsafe fn from_existing_control_registry(
        registry: Arc<dyn NativeCurrentReadResolver>,
    ) -> Self {
        Self(registry, Some(NativeServerLane::Control))
    }
    /// Bind this SAME existing registry Arc to the actual Bulk server IO.
    ///
    /// # Safety
    /// Same requirements as from_existing_control_registry, for the genuine
    /// existing Bulk builder/IO. No new Arc allocation or carrier is created.
    pub unsafe fn from_existing_bulk_registry(
        registry: Arc<dyn NativeCurrentReadResolver>,
    ) -> Self {
        Self(registry, Some(NativeServerLane::Bulk))
    }
    pub(crate) fn is_server(&self) -> bool {
        self.1.is_some()
    }
    pub(crate) fn raw_kind(
        &self,
        stream: u32,
    ) -> Result<Option<NativeRawPrefixKind>, NativeCurrentReadError> {
        self.0
            .raw_message_kind_on_server(self.1.ok_or(NativeCurrentReadError)?, stream)
    }
    pub(crate) fn adopt_raw_staging(
        &self,
        proof: &NativeRawReadStageProof,
    ) -> Result<Option<NativeRawStagePriorCustody>, NativeCurrentReadError> {
        self.0
            .adopt_raw_staging_on_server(self.1.ok_or(NativeCurrentReadError)?, proof)
    }
    pub(crate) fn prepare_raw_prefix(
        &self,
        stream: u32,
        kind: NativeRawPrefixKind,
        prefix: &[u8],
    ) -> Result<NativeRawPrefixScope, NativeCurrentReadError> {
        self.0.prepare_raw_prefix_on_server(
            self.1.ok_or(NativeCurrentReadError)?,
            stream,
            kind,
            prefix,
        )
    }
    pub(crate) fn check_raw_current(
        &self,
        stream: u32,
        kind: NativeRawPrefixKind,
        prefix: &[u8],
        expected: Option<&ScopeRef>,
    ) -> Result<(), NativeCurrentReadError> {
        self.0.check_raw_message_current_on_server(
            self.1.ok_or(NativeCurrentReadError)?,
            stream,
            kind,
            prefix,
            expected,
        )
    }
    pub(crate) fn discard_chunk(
        &self,
        stream: u32,
        prefix: &[u8],
        chunk: &[u8],
    ) -> Result<(), NativeCurrentReadError> {
        self.0.raw_discard_chunk_on_server(
            self.1.ok_or(NativeCurrentReadError)?,
            stream,
            prefix,
            chunk,
        )
    }
    pub(crate) fn finish_discard(
        &self,
        stream: u32,
        prefix: &[u8],
    ) -> Result<(), NativeCurrentReadError> {
        self.0
            .finish_raw_discard_on_server(self.1.ok_or(NativeCurrentReadError)?, stream, prefix)
    }
    pub(crate) fn adopt_ping_staging(
        &self,
        origin: crate::native_connection_origin::NativeConnectionOrigin,
    ) -> Result<Option<NativePingStagePriorCustody>, NativeCurrentReadError> {
        let proof = NativePingOrdinaryStageProof::from_actual_setup(origin);
        self.0
            .adopt_ping_staging_on_server(self.1.ok_or(NativeCurrentReadError)?, &proof)
    }
    pub(crate) fn before_ping(
        &self,
        selector: &[u8; 8],
        ack: bool,
    ) -> Result<NativePingReadScope, NativeCurrentReadError> {
        match self.1 {
            Some(lane) => self.0.before_ping_on_server(lane, selector, ack),
            None => self.0.before_ping(selector, ack),
        }
    }
    pub(crate) fn server_connection_origin(
        &self,
        origin: crate::native_connection_origin::NativeConnectionOrigin,
    ) -> Result<(), NativeCurrentReadError> {
        self.0
            .server_connection_origin(self.1.ok_or(NativeCurrentReadError)?, origin)
    }
    fn before_raw_message(&self, stream: u32, raw: &[u8]) -> Result<(), NativeCurrentReadError> {
        match self.1 {
            Some(lane) => self.0.before_raw_message_on_server(lane, stream, raw),
            None => self.0.before_raw_message(stream, raw),
        }
    }
    pub(crate) fn expected_header_write_scope(
        &self, stream_id: u32,
    ) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
        match self.1 {
            Some(lane) => self.0.expected_header_write_scope_on_server(lane, stream_id),
            None => self.0.expected_write_scope(stream_id),
        }
    }
    pub(crate) fn expected_write_scope(
        &self,
        stream_id: u32,
    ) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
        match self.1 {
            Some(lane) => self.0.expected_write_scope_on_server(lane, stream_id),
            None => self.0.expected_write_scope(stream_id),
        }
    }
    pub(crate) fn before_frame(
        &self,
        header: &[u8; 9],
    ) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
        match self.1 {
            Some(lane) => self.0.before_frame_on_server(lane, header),
            None => self.0.before_frame(header),
        }
    }
}
impl fmt::Debug for NativeCurrentReadHook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeCurrentReadHook")
            .finish_non_exhaustive()
    }
}

/// Read-only correlation from the actual live HTTP/2 receive stream. This
/// aliases its existing source Arc; it creates no issuer, scope or allocation.
/// A router must independently match its inherited lane, immutable raw mode,
/// actual registered channel and source epoch before installing any binding.
#[derive(Clone, Debug)]
pub struct NativeRawJobStreamBinding {
    origin: crate::native_connection_origin::NativeConnectionOrigin,
    stream_id: u32,
}
impl NativeRawJobStreamBinding {
    pub(crate) fn from_actual_stream(
        origin: crate::native_connection_origin::NativeConnectionOrigin,
        stream_id: u32,
    ) -> Self {
        Self { origin, stream_id }
    }
    /// Borrow the same actual connection identity. No monetary authority.
    pub fn origin(&self) -> &crate::native_connection_origin::NativeConnectionOrigin {
        &self.origin
    }
    /// This stream's real nonzero identifier, never supplied by a request DTO.
    pub fn stream_id(&self) -> u32 {
        self.stream_id
    }
    /// Wake only the actual existing driver after its real Router binds source.
    /// This creates no queue, scope, phase, source or caller authority.
    pub fn notify_raw_read_ready(&self) -> Result<(), NativeCurrentReadError> {
        self.origin.notify_raw_read_ready()
    }
    /// Bind only the fixed RunJobs response HTTP header owner. DATA and Job
    /// current/read bindings are unchanged; a HeaderMap cannot issue this role.
    /// # Safety
    /// The fixed Runtime Router has independently checked this genuine incoming
    /// request binding against its registered Control origin/stream/channel and
    /// its existing process original, before this single installation. The
    /// independently registered writer hook must return the SAME scope.
    pub unsafe fn install_process_response_header_scope(
        &self,
        expected_origin: &crate::native_connection_origin::NativeConnectionOrigin,
        scope: &bytes::native_funding::ScopeRef,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), NativeCurrentReadError> {
        self.origin.install_raw_response_header_scope(expected_origin, self.stream_id, scope, base)
    }

    /// Install only the ordinary lookup route on this actual stream. Returned
    /// source scopes remain strong. No Runtime/Origin strong cycle is formed.
    /// # Safety
    /// The actual fixed Router/Host has independently matched literal raw-v1,
    /// same inherited connection, channel and immutable direction; this route
    /// is the existing canonical registry, not a caller-created funding proxy.
    pub unsafe fn install_raw_read_resolver(
        &self,
        kind: NativeRawPrefixKind,
        resolver: Weak<dyn NativeRawReadResolver>,
    ) -> Result<(), NativeCurrentReadError> {
        self.origin
            .install_raw_read_resolver(self.stream_id, kind, resolver)
    }
}

/// Source-private ordinary routing only. A Weak upgrade creates no principal;
/// implementations must return the strong scope of the actual admitted record.
/// # Safety
/// Implementations check actual stream, full identity, sequence, original and
/// independent fixed stage sponsorship; unknown/foreign/refused never ordinary.
pub unsafe trait NativeRawReadResolver: Send + Sync + 'static {
    /// Phase B checks committed actual full144SHA/ordinal/Origin, independently
    /// of header-only stage sponsorship, then leaves its one-use prepared phase
    /// in the actual original record for RawReader.
    fn prepare_raw_prefix(
        &self,
        stream: u32,
        kind: NativeRawPrefixKind,
        prefix: &[u8],
    ) -> Result<NativeRawPrefixScope, NativeCurrentReadError>;
    /// Same prepared/claimed source current before each body poll. Requests
    /// use active-input authority; already prepaid responses use their frozen
    /// delivery/terminal/recipient fence even after admission/current closes.
    /// None must remain an actual registered ordinary record, never fallback.
    fn check_raw_message_current(
        &self,
        _stream: u32,
        _kind: NativeRawPrefixKind,
        _prefix: &[u8],
        _expected: Option<&ScopeRef>,
    ) -> Result<(), NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }
    /// Independent prior-original adoption of the complete source stage.
    fn adopt_raw_staging(
        &self,
        proof: &NativeRawReadStageProof,
    ) -> Result<Option<NativeRawStagePriorCustody>, NativeCurrentReadError>;
    /// Default is closed: ended data cannot silently become ordinary payload.
    fn raw_discard_chunk(
        &self,
        _stream: u32,
        _prefix: &[u8],
        _chunk: &[u8],
    ) -> Result<(), NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }
    /// Full actual-body and identity validation precedes the application receipt.
    fn finish_raw_discard(
        &self,
        _stream: u32,
        _prefix: &[u8],
    ) -> Result<(), NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }
}

/// Trusted outgoing factory marker, consumed before the real stream's HEADERS
/// enters the send queue. Peer headers cannot construct this Rust extension.
#[derive(Clone)]
pub struct NativeRawResponseRequired {
    pub(crate) resolver: Weak<dyn NativeRawReadResolver>,
}
impl fmt::Debug for NativeRawResponseRequired {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NativeRawResponseRequired")
    }
}
impl NativeRawResponseRequired {
    /// # Safety
    /// Only the fixed genuine raw RunJobs request producer uses this marker.
    /// It selects framing only; it grants neither ordinary nor native currency.
    pub unsafe fn from_actual_raw_job_request(resolver: Weak<dyn NativeRawReadResolver>) -> Self {
        Self { resolver }
    }
}

#[derive(Clone)]
pub(crate) struct NativeRawReadRoute {
    pub kind: NativeRawPrefixKind,
    pub valid_profile: bool,
    pub resolver: Option<Weak<dyn NativeRawReadResolver>>,
}
impl fmt::Debug for NativeRawReadRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeRawReadRoute")
            .field("kind", &self.kind)
            .field("valid_profile", &self.valid_profile)
            .field("bound", &self.resolver.is_some())
            .finish()
    }
}
/// Temporary callback owner, always used and destroyed outside Streams.Inner.
pub(crate) enum NativeRawReadSource {
    Server(NativeCurrentReadHook),
    Client(Arc<dyn NativeRawReadResolver>),
}
impl fmt::Debug for NativeRawReadSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NativeRawReadSource")
    }
}
impl NativeRawReadSource {
    pub(crate) fn adopt(
        &self,
        proof: &NativeRawReadStageProof,
    ) -> Result<Option<NativeRawStagePriorCustody>, NativeCurrentReadError> {
        match self {
            Self::Server(hook) => hook.adopt_raw_staging(proof),
            Self::Client(route) => route.adopt_raw_staging(proof),
        }
    }
    pub(crate) fn prepare(
        &self,
        id: u32,
        kind: NativeRawPrefixKind,
        prefix: &[u8],
    ) -> Result<NativeRawPrefixScope, NativeCurrentReadError> {
        match self {
            Self::Server(hook) => hook.prepare_raw_prefix(id, kind, prefix),
            Self::Client(route) => route.prepare_raw_prefix(id, kind, prefix),
        }
    }
    pub(crate) fn check(
        &self,
        id: u32,
        kind: NativeRawPrefixKind,
        prefix: &[u8],
        expected: Option<&ScopeRef>,
    ) -> Result<(), NativeCurrentReadError> {
        match self {
            Self::Server(hook) => hook.check_raw_current(id, kind, prefix, expected),
            Self::Client(route) => route.check_raw_message_current(id, kind, prefix, expected),
        }
    }
    pub(crate) fn discard(
        &self,
        id: u32,
        prefix: &[u8],
        chunk: &[u8],
    ) -> Result<(), NativeCurrentReadError> {
        match self {
            Self::Server(hook) => hook.discard_chunk(id, prefix, chunk),
            Self::Client(route) => route.raw_discard_chunk(id, prefix, chunk),
        }
    }
    pub(crate) fn finish_discard(
        &self,
        id: u32,
        prefix: &[u8],
    ) -> Result<(), NativeCurrentReadError> {
        match self {
            Self::Server(hook) => hook.finish_discard(id, prefix),
            Self::Client(route) => route.finish_raw_discard(id, prefix),
        }
    }
}

/// Proof of the actual ordinary-born stage, never a user-provided layout.
#[derive(Debug)]
pub struct NativeRawReadStageProof {
    origin: crate::native_connection_origin::NativeConnectionOrigin,
}
impl NativeRawReadStageProof {
    pub(crate) fn from_actual_setup(
        origin: crate::native_connection_origin::NativeConnectionOrigin,
    ) -> Self {
        Self { origin }
    }
    /// Same existing source, without a new allocation or any payer authority.
    pub fn is_same_connection(
        &self,
        actual: &crate::native_connection_origin::NativeConnectionOrigin,
    ) -> bool {
        self.origin.is_same_connection(actual)
    }
    /// Complete actual boxed controller, including frame9 and partial positions.
    pub fn requested_layout(&self) -> std::alloc::Layout {
        crate::codec::native_raw_read_stage_requested_layout()
    }
    /// Exact fixed stage storage, separately from native body fragment IPC.
    pub const fn fixed_ipc_bytes(&self) -> usize {
        crate::native_connection_origin::NativeConnectionOrigin::raw_read_stage_fixed_ipc_bytes()
    }
}
/// Source-checked distinct local-charge and remote-metadata custody. Neither
/// domain mints money, Source, Ready or full144/body admission authority.
#[derive(Debug)]
enum NativeRawStageOriginal {
    MetadataHeader { _sha256: [u8; 32] },
    ProcessEpoch,
}
/// Original-paid fixed-stage custody from a metadata or process-epoch domain.
#[derive(Debug)]
pub struct NativeRawStagePriorCustody {
    _original: NativeRawStageOriginal,
    _connection_epoch: u64,
    // Only local source can hold an actual affine Charge. Automatic Drop is
    // deliberately inert; only source-private complete physical teardown below
    // may consume it. Remote metadata never has local Host credit authority.
    local_charge: Option<std::mem::ManuallyDrop<bytes::native_funding::Charge>>,
}
impl NativeRawStagePriorCustody {
    /// Attribute the remote stage to the actual beforeSpawn epoch original.
    /// This creates no local credit or metadata/144/body admission authority.
    /// # Safety
    /// The actual startup source imported the SAME independently Host-prepaid
    /// Shared fixedstage obligation before any stage constructor/IO, validated
    /// its compiled source/target and genuine inherited process/epoch, and
    /// joined this exact proof origin. Its outside Host principal survives
    /// until genuine remote physical epoch reap. Peer amounts/labels/empty
    /// metadata or a chosen epoch number are not an original or source proof.
    pub unsafe fn from_remote_source_checked_process_epoch_original(
        proof: &NativeRawReadStageProof,
        epoch: u64,
    ) -> Result<Self, NativeCurrentReadError> {
        let _actual = (proof.requested_layout(), proof.fixed_ipc_bytes());
        if epoch == 0 {
            return Err(NativeCurrentReadError);
        }
        Ok(Self {
            _original: NativeRawStageOriginal::ProcessEpoch,
            _connection_epoch: epoch,
            local_charge: None,
        })
    }
    /// Move the independently actual-paid local fixedstage token. An ordinary
    /// first RunJobs needs no invented metadata HeaderSHA or provisional144.
    /// # Safety
    /// Actual same beforeSpawn process original, inherited origin and epoch
    /// independently cover proof.requested_layout and fixed270 BEFORE the real
    /// constructor. This MOVE creates no account, new reserve, body/current,
    /// source qualification or Ready. The token contains no source/Root/Node
    /// backedge; only the complete physical stage unbox/childfree consumes it.
    /// Refusal retains whole debt; the actual source must poison/quarantine.
    pub unsafe fn from_local_source_checked_process_epoch_original(
        proof: &NativeRawReadStageProof,
        epoch: u64,
        charge: bytes::native_funding::Charge,
    ) -> Result<Self, NativeCurrentReadError> {
        let retained = std::mem::ManuallyDrop::new(charge);
        let _actual = (proof.requested_layout(), proof.fixed_ipc_bytes());
        if epoch == 0 {
            return Err(NativeCurrentReadError);
        }
        Ok(Self {
            _original: NativeRawStageOriginal::ProcessEpoch,
            _connection_epoch: epoch,
            local_charge: Some(retained),
        })
    }

    /// Remote receiver phase A attribution only; no local charge or free fact.
    /// # Safety
    /// Actual same-origin first MetadataHeader/immutabletuple/epoch/deadline and
    /// genuine Host-beforeHTTP reservation cover the complete source getter and
    /// fixed270. The remote original's outside keeper holds principal through
    /// actual remote epoch physical reap. Local Box Drop cannot release it.
    pub unsafe fn from_remote_source_checked_metadata_header_original(
        proof: &NativeRawReadStageProof,
        sha: [u8; 32],
        epoch: u64,
    ) -> Result<Self, NativeCurrentReadError> {
        let _actual = (proof.requested_layout(), proof.fixed_ipc_bytes());
        if sha == [0; 32] || epoch == 0 {
            return Err(NativeCurrentReadError);
        }
        Ok(Self {
            _original: NativeRawStageOriginal::MetadataHeader { _sha256: sha },
            _connection_epoch: epoch,
            local_charge: None,
        })
    }
    /// Move the already actual original-paid local charge; this creates no
    /// account, scope, allowance, carrier owner or principal reservation.
    /// # Safety
    /// The actual fixed source validates SAME original/verified MetadataHeader
    /// SHA/immutabletuple/epoch/deadline and independently reserved complete
    /// proof.requested_layout()+fixed270 BEFORE the actual controller constructor
    /// or genuine ordinary adoption. Charge was already created/paid and has no
    /// Node/Origin backedge; it is exactly this complete stage obligation.
    /// This phase A does not prove full144/ordinal/body permission/SourceReady.
    /// Refusal deliberately retains the whole charge/debt; caller must poison
    /// its genuine original, never recover credit from a failed proof.
    pub unsafe fn from_local_source_checked_metadata_header_original(
        proof: &NativeRawReadStageProof,
        sha: [u8; 32],
        epoch: u64,
        charge: bytes::native_funding::Charge,
    ) -> Result<Self, NativeCurrentReadError> {
        let retained = std::mem::ManuallyDrop::new(charge);
        let _actual = (proof.requested_layout(), proof.fixed_ipc_bytes());
        if sha == [0; 32] || epoch == 0 {
            return Err(NativeCurrentReadError);
        }
        Ok(Self {
            _original: NativeRawStageOriginal::MetadataHeader { _sha256: sha },
            _connection_epoch: epoch,
            local_charge: Some(retained),
        })
    }
    /// Called ONLY after consuming-unbox System-freed the actual epoch Box,
    /// then complete children/Scope/drop helpers finished without panic. The
    /// outer FramedRead/task/driver are independent obligations, not this fee.
    pub(crate) fn after_physical_controller_free(mut self) {
        if let Some(charge) = self.local_charge.take() {
            drop(std::mem::ManuallyDrop::into_inner(charge));
        }
    }
}

/// Actual same-connection/stream binding retained into the raw message decoder.
/// Fields are private; only this source constructs it from a selected frame.
#[derive(Clone, Debug)]
pub struct NativeCurrentReadBinding {
    hook: NativeCurrentReadHook,
    scope: ScopeRef,
    stream_id: u32,
}
impl NativeCurrentReadBinding {
    pub(crate) fn from_frame(hook: NativeCurrentReadHook, scope: ScopeRef, stream_id: u32) -> Self {
        Self {
            hook,
            scope,
            stream_id,
        }
    }
    /// The SAME original source scope, with no new issuer/carrier allocation.
    pub fn physical_scope(&self) -> ScopeRef {
        self.scope.clone()
    }
    /// Validate original raw bytes exactly once before Prost-owned fields.
    pub fn before_raw_message(&self, raw: &[u8]) -> Result<(), NativeCurrentReadError> {
        self.hook.before_raw_message(self.stream_id, raw)
    }
}

#[cfg(test)]
mod native_ping_staging_tests {
    use super::*;
    #[test]
    fn actual_selector_storage_preserves_fragments_and_never_exposes_partial_payload() {
        let mut storage = NativePingSelectorStorage::new();
        assert!(storage.selector().is_none());
        storage.remaining_mut()[..3].copy_from_slice(b"abc");
        storage.advance(3).unwrap();
        assert!(storage.selector().is_none());
        storage.remaining_mut().copy_from_slice(b"defgh");
        storage.advance(5).unwrap();
        assert_eq!(storage.selector(), Some(b"abcdefgh"));
        assert!(storage.advance(1).is_err());
        assert_eq!(
            storage.selector(),
            Some(b"abcdefgh"),
            "bad extent must not reset/reassign staged identity"
        );
        assert_eq!(
            NativePingSelectorStorage::requested_layout(),
            std::alloc::Layout::new::<NativePingSelectorStorage>()
        );
        storage.clear_after_frame();
        assert!(storage.selector().is_none());
        assert_eq!(storage.remaining_mut().len(), 8);
    }
}
