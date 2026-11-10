//! Checked native backing ownership; no source, account, or profile authority.
//!
//! The unsafe constructors require real payment from the caller's original
//! operation. A test payer or an amount alone does not satisfy that contract.
use alloc::{boxed::Box, sync::Arc};
use core::{alloc::Layout, fmt};

/// Actual selected allocation purpose.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    /// Full requested byte capacity, never visible length.
    Backing,
    /// The actual bytes shared ownership header.
    Shared,
    /// The actual invoice node owned by that header.
    Invoice,
}
/// One actual allocation requested before its constructor.
#[derive(Clone, Copy, Debug)]
pub struct RequestedLayout {
    /// Source-enumerated purpose.
    pub role: Role,
    /// Exact requested allocator layout.
    pub layout: Layout,
}
/// Match this source's complete actual byte backing, Shared and invoice family.
/// This reconstructs its exact private control layouts without allocation. It
/// neither classifies IPC nor proves origin, payment, ownership or authority.
/// Selected callers must still supply their explicit original IPC subshares.
pub fn matches_bytes_layouts(actual: &[RequestedLayout]) -> bool {
    crate::bytes_mut::matches_native_layouts(actual)
}
/// Checked refusal, with the original backing unchanged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// The original operation refused the complete request.
    Refused,
    /// Capacity/layout arithmetic exceeded the platform limit.
    Capacity,
    /// The allocator refused a prepaid allocation.
    Allocation,
    /// Existing aliases or origin cannot be proven safe for adoption.
    UnknownOwnership,
    /// The caller must retain the funded owner instead of extracting raw memory.
    FundedEscape,
    /// This operation requires a scope already attached to the backing.
    ScopeMismatch,
    /// Explicit IPC subshares do not match the actual requested layouts.
    InvalidRequest,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Refused => "original native allocation payment refused",
            Self::Capacity => "native allocation capacity/layout overflow",
            Self::Allocation => "prepaid native allocation failed",
            Self::UnknownOwnership => "native adoption requires proven non-HDFS origin and unique ownership; use a prepaid copy",
            Self::FundedEscape => "funded backing cannot escape as a raw Vec; retain Bytes/BytesMut",
            Self::ScopeMismatch => "native allocation scope is not attached to this backing",
            Self::InvalidRequest => "native IPC subshare is invalid for the actual source layouts",
        })
    }
}
#[cfg(feature = "std")]
impl std::error::Error for Error {}

/// Explicit IPC portion of one actual source-owned allocator layout.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IpcSubshare {
    /// Index into this request's exact actual layouts; no role-based inference.
    pub layout_index: usize,
    /// Actual covered IPC storage bytes, at most this layout's requested size.
    pub bytes: usize,
}
/// Source-selected IPC classification; no unspecified or implicit-zero variant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IpcCharge<'a> {
    /// The actual source storage contains control only, with no IPC byte share.
    Control,
    /// Exact IPC portions named by the actual source constructor/call site.
    Subshares(&'a [IpcSubshare]),
}
/// Borrowed source request. An amount is neither payment nor Source authority.
#[derive(Clone, Copy, Debug)]
pub struct AllocationRequest<'a> {
    /// Complete actual backing and owning-control layouts before construction.
    pub actual: &'a [RequestedLayout],
    /// Explicit classification of the actual covered IPC byte storage.
    pub ipc: IpcCharge<'a>,
}
/// Actual pinned-source constructor operation, never a wire/Role/amount tag,
/// payer, Source authority or permission to choose an original scope.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SourceOperation {
    /// Actual one-use raw response metadata role: issued Stream/RawRequired,
    /// semantic preflight and fixed map/field/event constructors, never DATA.
    H2RawResponseMetadata(H2RawResponseMetadataPart),
    /// Actual source-owned WakeCell containing its exact17-byte PING wire control.
    H2PingWake,
    /// Actual source-owned native PING opaque payload Cell with IPC8.
    H2PingPayload,
    /// Actual source-owned ACK selector staging Cell with IPC8.
    H2PingAckStage,
    /// Actual receive-event Cell, whose child payloads retain independent originals.
    H2RecvEvent,
    /// Actual fixed send-frame Cell; this does not qualify generic body type B.
    H2SendFrame,
    /// Actual codec Prioritized<Data> Cell, distinct from coincident PING layouts.
    H2EncoderData,
    /// Actual codec continuation Cell retaining its original headers and fee.
    H2EncoderContinuation,
    /// Actual source-owned decoder Partial Box retained across CONTINUATION polls.
    H2DecoderPartial,
    /// Exact fixed native mpsc shared channel constructor, independent of T.
    TokioMpscChannel,
    /// Actual native mpsc block, including its own complete backing.
    TokioMpscBlock,
    /// Actual independently owned native one-shot answer channel.
    TokioOneshot,
    /// Exact source-owned native blocking Parker, including escaped Wakers.
    TokioNativeParker,
    /// Actual runtime seed generator backend/invoice until its real last free.
    TokioRuntimeSeed,
    /// Exact source-owned stable current-thread unit Task constructor.
    TokioUnitTask,
    /// SAME source-owned blocking-pool control/FIFO/registry/shutdown backing.
    TokioBlockingPool,
    /// SAME fixed blocking-worker source packet/platform/TLV startup.
    TokioBlockingWorker,
    /// Actual sealed native H2Stream constructor before its service future.
    HyperServerStream,
    /// Actual fixed inherited-IO server connection future from its epoch source.
    TonicServerConnection,
    /// SAME fixed Format operation-thread source-owned pthread packet.
    NativeWorkerProcessThread,
    /// Exact Host metadata lifecycle test wait/Released-fact working. This
    /// source operation creates no lifecycle receipt, payer or generic F scope.
    HostMetadataLifecycleCleanup,
}
/// Closed actual constructor stages of the affine fixed metadata role.
/// A stage tag alone grants no original, role or Source eligibility.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum H2RawResponseMetadataPart {
    /// Actual one complete fixed metadata HEADERS wire allocation.
    Wire,
    /// Actual native-owned application/grpc value backing.
    ContentTypeValue,
    /// Actual native-owned private source-mode header name.
    ModeName,
    /// Actual native-owned raw-v1 value backing.
    ModeValue,
    /// Actual preflighted two-key metadata map and its invoice.
    Map,
    /// Actual fixed Headers receive-event Cell, never DATA or trailers.
    RecvHeaders,
}
/// Opaque source context over the same allocation request. Fields are private;
/// untrusted wire data cannot construct a typed source request through safe API.
#[derive(Clone, Copy, Debug)]
pub struct SourceAllocationRequest<'a> {
    operation: SourceOperation,
    request: AllocationRequest<'a>,
}
impl<'a> SourceAllocationRequest<'a> {
    /// Bind the real constructor's fixed source operation to its exact request.
    ///
    /// # Safety
    /// The actual audited pinned-source constructor selects this constant from
    /// its own operation, never T/F, a role, size, amount or received label.
    /// Its SAME genuine original scope and source eligibility are already
    /// established independently. This witness cannot create money/authority.
    pub unsafe fn from_source(operation: SourceOperation, request: AllocationRequest<'a>) -> Self {
        Self { operation, request }
    }
    /// Read the constructor operation; this grants no original or source right.
    pub fn operation(&self) -> SourceOperation {
        self.operation
    }
    /// Borrow the SAME complete exact request; no copy of payload is created.
    pub fn request(&self) -> AllocationRequest<'a> {
        self.request
    }
}
impl AllocationRequest<'_> {
    /// Check every explicit layout index, uniqueness, size and total arithmetic.
    /// This validates syntax only; actual source/caller qualification owns the
    /// classification and may never substitute role/size coincidence for proof.
    pub fn total_ipc_bytes(&self) -> Result<usize, Error> {
        let shares = match self.ipc {
            IpcCharge::Control => return Ok(0),
            IpcCharge::Subshares(shares) => shares,
        };
        let mut total = 0usize;
        for (position, share) in shares.iter().enumerate() {
            let actual = self
                .actual
                .get(share.layout_index)
                .ok_or(Error::InvalidRequest)?;
            if share.bytes > actual.layout.size()
                || shares[..position]
                    .iter()
                    .any(|old| old.layout_index == share.layout_index)
            {
                return Err(Error::InvalidRequest);
            }
            total = total.checked_add(share.bytes).ok_or(Error::Capacity)?;
        }
        Ok(total)
    }
}

/// A real original-operation allocation scope.
///
/// # Safety
/// The implementation must debit the same original live ownership and disjoint
/// IPC share before returning a charge, including its own actual charge-control
/// storage. It must preserve debt on unknown/panic/poison and enforce all original
/// limits. It must not mint a local allowance or qualify a source from amounts.
pub unsafe trait AllocationScope: Send + Sync {
    /// Poison only this SAME already-owned actual original on source failure.
    /// No reserve, allowance, source grant or physical retirement is made.
    /// Default refuses; callers retain whole debt on either result and cannot
    /// report Err as evidence that the actual original was poisoned.
    fn mark_source_fault(&self) -> Result<(), Error> {
        Err(Error::ScopeMismatch)
    }
    /// Reserve these complete actual layouts before any associated constructor.
    fn reserve(&self, actual: &[RequestedLayout]) -> Result<Charge, Error>;
    /// Spend the SAME original/future escrow for an explicitly classified source
    /// request. Legacy implementations fail closed; current implementations must
    /// reject unclassified legacy reserve rather than guess IPC attribution.
    fn reserve_request(self: Arc<Self>, _request: AllocationRequest<'_>) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    /// Typed source dispatch. Old implementations fail closed rather than
    /// treating an unverified operation label or a matching size as authority.
    fn reserve_source_request(
        self: Arc<Self>,
        _request: SourceAllocationRequest<'_>,
    ) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
}
/// A move-only paid owner whose consuming finalizer observes physical release.
///
/// # Safety
/// Its concrete Box/control must already be paid. `destroy` must physically free
/// that Box and every owning controller shell before returning its original loan
/// (use a separate unboxing function boundary). Unknown release retains debt.
/// A `Drop` callback while its surrounding Box is live is insufficient.
pub unsafe trait AllocationOwner: Send + Sync {
    /// Destroy the actual owning shell before returning its original loan.
    fn destroy(self: Box<Self>);
}
/// Opaque move-only payment. No original loan or Arc can be extracted.
pub struct Charge(Option<Box<dyn AllocationOwner>>);
impl Charge {
    /// Observe the exact currently held owner Box for source/System tests.
    /// This borrows only its address/Layout and grants no Scope, ownership,
    /// payment, physical-free fact or permission to select a payer.
    pub fn allocation_observation(&self) -> Option<(usize, Layout)> {
        let owner = self.0.as_deref()?;
        Some((
            owner as *const dyn AllocationOwner as *const () as usize,
            Layout::for_value(owner),
        ))
    }
    /// Wrap a genuinely prepaid concrete allocation owner.
    ///
    /// # Safety
    /// The owner's actual allocation/control was paid before construction and
    /// satisfies `AllocationOwner`'s physical-finalization requirements.
    pub unsafe fn from_prepaid_owner(owner: Box<dyn AllocationOwner>) -> Self {
        Self(Some(owner))
    }
}
impl fmt::Debug for Charge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Charge").finish_non_exhaustive()
    }
}
impl Drop for Charge {
    fn drop(&mut self) {
        if let Some(owner) = self.0.take() {
            owner.destroy();
        }
    }
}
/// Strong-only reference to a scope that was already paid before construction.
#[derive(Clone)]
pub struct ScopeRef(Arc<dyn AllocationScope>);
impl fmt::Debug for ScopeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScopeRef").finish_non_exhaustive()
    }
}
impl ScopeRef {
    /// Record failure of this SAME source owner, without selecting a new payer.
    pub fn mark_source_fault(&self) -> Result<(), Error> {
        self.0.mark_source_fault()
    }
    /// Import an already original-prepaid scope; does not create any credit.
    ///
    /// # Safety
    /// The concrete scope, its Arc backing and controls were fully paid before
    /// construction; only sealed original/current/future escrow may implement
    /// production callers. No raw Arc/Weak extraction may bypass that lifetime.
    pub unsafe fn from_prepaid_scope(scope: Arc<dyn AllocationScope>) -> Self {
        Self(scope)
    }
    /// Spend this already attached original scope for exact source-owned layouts.
    ///
    /// Only a qualified source caller may use this before its actual constructors.
    /// The caller retains the returned charge until the covered backing and outer
    /// control shells have physically freed. Public visibility supplies no Source,
    /// account, allowance, adoption or physical-retirement authority.
    pub fn reserve(&self, actual: &[RequestedLayout]) -> Result<Charge, Error> {
        self.0.reserve(actual)
    }
    /// Forward a validated explicit IPC request to this SAME actual scope.
    /// No scope Arc, account, allowance, original loan or retirement fact is made.
    pub fn reserve_request(&self, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        request.total_ipc_bytes()?;
        // Clone the SAME canonical control only; no new allocation or scope.
        self.0.clone().reserve_request(request)
    }
    /// Forward only a constructor-bound typed request to this SAME original.
    /// The scope independently validates operation, exact source layouts and
    /// explicit IPC; no kind/shape coincidence can choose another bank.
    pub fn reserve_source_request(
        &self,
        request: SourceAllocationRequest<'_>,
    ) -> Result<Charge, Error> {
        request.request().total_ipc_bytes()?;
        self.0.clone().reserve_source_request(request)
    }
    pub(crate) fn reserve_optional(
        &self,
        actual: &[RequestedLayout],
        ipc: Option<IpcCharge<'_>>,
    ) -> Result<Charge, Error> {
        match ipc {
            Some(ipc) => self.reserve_request(AllocationRequest { actual, ipc }),
            None => self.reserve(actual),
        }
    }
    /// Compare only opaque scope identity for checked ownership transitions.
    /// Equal accounts or budgets do not imply equal scopes; identity grants no
    /// account, allowance, source, or profile authority.
    pub fn is_same_scope(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    pub(crate) fn same(&self, other: &Self) -> bool {
        self.is_same_scope(other)
    }
}

/// Affine-lease structural control capability over the SAME canonical ScopeRef.
/// Clones retain that one existing scope; this creates no Arc, issuer, account,
/// pool, source authority or extra allowance. Current payload never uses it.
#[derive(Clone)]
pub struct ConnectionControlScopeRef(ScopeRef);
impl fmt::Debug for ConnectionControlScopeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectionControlScopeRef")
            .finish_non_exhaustive()
    }
}
impl ConnectionControlScopeRef {
    /// Wrap a genuine predebited connection-structural scope without allocation.
    ///
    /// # Safety
    /// The same existing aggregate/ledger base lease has paid this canonical
    /// scope and keeper before construction and is bound to its actual affine
    /// connection/epoch and genuine physical generations. Its implementation
    /// independently accepts only qualified source-enumerated structural
    /// families. Generic F/T, Control, role, layout or amount coincidence cannot
    /// select the base. No current/native payload, IPC or old debt may use it.
    pub unsafe fn from_prepaid_scope(scope: ScopeRef) -> Self {
        Self(scope)
    }
    /// Borrow only inside a selected structural source constructor.
    ///
    /// # Safety
    /// The actual source/caller/artifact cohort must prove this exact concrete
    /// allocation is eligible structural control. Mixed state must retain its
    /// original-prepaid per-call envelope/affine handle or checked exact split.
    /// Do not extract/clone this raw reference for bytes, generic captures,
    /// header/status/URI/codec/IO/output storage or another current. Retain every
    /// actual charge through complete backing and controller physical free.
    pub unsafe fn as_source_scope(&self) -> &ScopeRef {
        &self.0
    }
    /// Compare the same canonical scope only; equality grants no base authority.
    pub fn is_same_scope(&self, other: &Self) -> bool {
        self.0.is_same_scope(&other.0)
    }
}
