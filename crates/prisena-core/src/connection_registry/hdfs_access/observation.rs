//! HD-10 token-free Host preparation. This is native metadata, not source/Open
//! authority. The existing sole process driver owns every producer and drain.
use super::*;
use prisena_hdfs_contract::{HdfsAbsolutePath, HdfsMountedRootV1, ServiceBinding};
use prisena_hdfs_file_observation as metadata;
use prisena_hdfs_nn::{DiscoveryScope, NameNodeBinding, NnClient, ScopeId};
use std::alloc::Layout;
#[cfg(test)]
#[path = "observation_tests.rs"]
pub(super) mod tests;

/// Exact requested Box slice storage, separately from the Reader's stronger
/// Storage contract. ADR-0248 retains the D-H2 allocator residual; there is no
/// mmap, filesystem operation, Vec capacity accounting or claim about RSS.
struct PaidSlice<T> {
    values: Box<[T]>,
    _payment: ledger::Permit,
}
struct DecodeBudget<'a> {
    account: &'a ledger::OperationAccount,
    admitted: usize,
}
impl<'a> DecodeBudget<'a> {
    fn new(account: &'a ledger::OperationAccount) -> Self {
        Self {
            account,
            admitted: 0,
        }
    }
    fn reserve(&mut self, bytes: usize) -> metadata::Result<ledger::Permit> {
        let next = self
            .admitted
            .checked_add(bytes)
            .filter(|n| *n <= metadata::MAX_DECODED_BYTES)
            .ok_or(metadata::Failure::Limit)?;
        let payment = self
            .account
            .reserve_owned(bytes)
            .map_err(|_| metadata::Failure::Funding)?;
        self.admitted = next;
        Ok(payment)
    }
    fn slice<T: Copy>(&mut self, elements: usize, initial: T) -> metadata::Result<PaidSlice<T>> {
        let layout = Layout::array::<T>(elements).map_err(|_| metadata::Failure::Limit)?;
        let bytes = layout
            .size()
            .checked_add(std::mem::size_of::<PaidSlice<T>>())
            .ok_or(metadata::Failure::Limit)?;
        let payment = self.reserve(bytes)?;
        let mut values = Box::<[T]>::new_uninit_slice(elements);
        for slot in &mut values {
            slot.write(initial);
        }
        // SAFETY: new_uninit_slice allocated the exact checked array Layout;
        // the loop initialized every element exactly once. T is Copy, and no
        // reference to uninitialized memory escaped. The original payment was
        // reserved before allocation and is dropped only after this Box frees.
        let values = unsafe { values.assume_init() };
        Ok(PaidSlice {
            values,
            _payment: payment,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ContentBlock {
    id: u64,
    generation: u64,
    offset: u64,
    length: u64,
}
const EMPTY_BLOCK: ContentBlock = ContentBlock {
    id: 0,
    generation: 0,
    offset: 0,
    length: 0,
};

/// Full immutable content evidence, independent of ephemeral access metadata.
/// Retaining it supplies no source/Connection/Job authority or atomic snapshot.
pub struct HdfsContentWitness {
    blocks: PaidSlice<ContentBlock>,
    pool: PaidSlice<u8>,
    file_id: u64,
    length: u64,
    modified: u64,
    _owner: ledger::Permit,
}
impl HdfsContentWitness {
    pub fn file_id(&self) -> u64 {
        self.file_id
    }
    pub fn length(&self) -> u64 {
        self.length
    }
    pub fn modification_time(&self) -> u64 {
        self.modified
    }
    pub fn block_count(&self) -> usize {
        self.blocks.values.len()
    }
    pub fn block(&self, ordinal: usize) -> Option<metadata::BlockContent<'_>> {
        let block = self.blocks.values.get(ordinal)?;
        Some(metadata::BlockContent {
            pool_id: std::str::from_utf8(&self.pool.values).ok()?,
            block_id: block.id,
            generation_stamp: block.generation,
            offset: block.offset,
            length: block.length,
        })
    }
    pub fn same_content(&self, fresh: &Self) -> bool {
        self.file_id == fresh.file_id
            && self.length == fresh.length
            && self.modified == fresh.modified
            && self.pool.values == fresh.pool.values
            && self.blocks.values == fresh.blocks.values
    }
    pub fn matches_reader<F: metadata::Funding>(
        &self,
        fresh: &metadata::ContentWitness<F>,
    ) -> bool {
        self.file_id == fresh.file_id()
            && self.length == fresh.length()
            && self.modified == fresh.modification_time()
            && self.block_count() == fresh.block_count()
            && (0..self.block_count()).all(|n| self.block(n) == fresh.block(n))
    }
}

pub(super) struct ObservationRequest {
    scope: ScopeId,
    root: HdfsMountedRootV1,
    path: HdfsAbsolutePath,
    _payment: ledger::Permit,
}
/// One fresh, current Binding preparation reserved under native registry lock.
/// Submit only to the existing process-owned HdfsCheckSubmitter::observe.
pub struct HdfsFileObservationOperation {
    pub(super) operation: HdfsCheckOperation,
    pub(super) request: ObservationRequest,
}
/// Borrowed native Root/path correlation. It is not source or Job authority;
/// HD-15 must obtain it from the current original Root/source owner.
#[derive(Clone, Copy)]
pub struct HdfsObservationTarget<'a> {
    pub scope: ScopeId,
    pub root: &'a HdfsMountedRootV1,
    pub path: &'a HdfsAbsolutePath,
}
impl HdfsFileObservationOperation {
    pub(super) fn bind_mount_scope(self, scope: super::HdfsMountScope) -> Result<Self> {
        self.operation
            .control
            .mount_scope
            .set(scope)
            .map_err(|_| HdfsAccessFailure::Authority)?;
        Ok(self)
    }
    pub fn cancel_handle(&self) -> HdfsCancelHandle {
        self.operation.cancel_handle()
    }
    pub fn account(&self) -> ledger::OperationAccount {
        self.operation.account()
    }
}
impl ConnectionAuthority {
    /// Reading preparation retains the original Job's account, spending and
    /// deadline. Draining this Host phase does not close admission for the
    /// original Reader/Format operation which follows it.
    pub fn begin_hdfs_preparation_observation(
        &mut self,
        original: &ledger::reading::ReadingOperationAccount,
        connection: &str,
        revision: &str,
        binding: &str,
        target: HdfsObservationTarget<'_>,
    ) -> Result<HdfsFileObservationOperation> {
        if target.scope.root_generation == 0
            || target.scope.authorization_nonce == [0; 16]
            || !target.root.absolute_path().contains(target.path)
        {
            return Err(HdfsAccessFailure::UnsupportedPath);
        }
        if let Some(refusal) = self
            .hdfs_kdc_budget(connection, revision, HdfsAcquisitionKind::ForegroundDirect)?
            .refusal
        {
            return Err(HdfsAccessFailure::KdcBudget(refusal));
        }
        let account = original.preparation_account().clone();
        let deadline = account
            .deadline()
            .min(Instant::now() + Duration::from_secs(15));
        let mut operation = self.reserve_hdfs_operation_until(
            connection,
            revision,
            HdfsAcquisitionKind::ForegroundDirect,
            account,
            deadline,
        )?;
        operation.close_account_on_drain = false;
        retain_request(operation, binding, target)
    }
    pub fn begin_hdfs_file_observation(
        &mut self,
        connection: &str,
        revision: &str,
        binding: &str,
        scope: ScopeId,
        root: &HdfsMountedRootV1,
        path: &HdfsAbsolutePath,
    ) -> Result<HdfsFileObservationOperation> {
        if scope.root_generation == 0
            || scope.authorization_nonce == [0; 16]
            || !root.absolute_path().contains(path)
        {
            return Err(HdfsAccessFailure::UnsupportedPath);
        }
        if let Some(refusal) = self
            .hdfs_kdc_budget(connection, revision, HdfsAcquisitionKind::ForegroundDirect)?
            .refusal
        {
            return Err(HdfsAccessFailure::KdcBudget(refusal));
        }
        let account = ledger::HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let operation = self.reserve_hdfs_operation(
            connection,
            revision,
            HdfsAcquisitionKind::ForegroundDirect,
            account,
        )?;
        retain_request(
            operation,
            binding,
            HdfsObservationTarget { scope, root, path },
        )
    }
}

fn retain_request(
    operation: HdfsCheckOperation,
    binding: &str,
    target: HdfsObservationTarget<'_>,
) -> Result<HdfsFileObservationOperation> {
    if operation.identity.credential_binding_id != binding {
        return Err(HdfsAccessFailure::Authority);
    }
    let payment = operation
        .account
        .reserve_owned(std::mem::size_of::<ObservationRequest>() + 2 * 4096)
        .map_err(|_| HdfsAccessFailure::Funding)?;
    Ok(HdfsFileObservationOperation {
        operation,
        request: ObservationRequest {
            scope: target.scope,
            root: target.root.clone(),
            path: target.path.clone(),
            _payment: payment,
        },
    })
}

// The real witness stays inline in the measured original result/oneshot quote;
// adding a Box here would introduce another separately paid retirement owner.
#[allow(clippy::large_enum_variant)]
enum Observed {
    Absent,
    Closed(HdfsContentWitness),
    Refused(metadata::Failure),
}
/// A drained observation at a recorded time, not a capability to read a file.
/// Only current registry/Window publication may release this native owner.
pub struct HdfsFileObservation {
    pub(super) identity: HdfsOperationIdentity,
    request: ObservationRequest,
    config: HdfsConnectionSettingsV1,
    outcome: Observed,
    datanodes: [Option<SocketAddr>; 64],
    pub(super) expires_at: i64,
    observed_at_seconds: i64,
    close: prisena_hdfs_nn::CloseReport,
    answered_kdc_endpoint_ordinal: Option<usize>,
    _configuration_payment: ledger::Permit,
    _owner: ledger::Permit,
}

/// Shared immutable observed metadata. This is not a Source/Session admission
/// token. It keeps the exact original observation and all of its real payments
/// through derived native owners; no later Job reconstructs its baseline.
pub struct SharedHdfsFileObservation(ControlArc<HdfsFileObservation>);
impl Clone for SharedHdfsFileObservation {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl SharedHdfsFileObservation {
    pub fn observation(&self) -> &HdfsFileObservation {
        &self.0
    }
}
impl HdfsFileObservation {
    /// Actual retained requested payments only. This describes the existing
    /// complete Host metadata owner; it creates no transferable source credit.
    pub(crate) fn retained_requested_bytes(&self) -> Option<usize> {
        let mut bytes = self
            ._owner
            .claim()
            .bytes
            .checked_add(self._configuration_payment.claim().bytes)?
            .checked_add(self.request._payment.claim().bytes)?;
        if let Observed::Closed(content) = &self.outcome {
            bytes = bytes
                .checked_add(content._owner.claim().bytes)?
                .checked_add(content.blocks._payment.claim().bytes)?
                .checked_add(content.pool._payment.claim().bytes)?;
        }
        Some(bytes)
    }
    /// Arc backing was included in result_quote before the observation. The
    /// private ControlArc frees that backing before dropping the original value
    /// and its permits. Neither sharing nor dropping it changes source access.
    pub fn into_shared(self) -> SharedHdfsFileObservation {
        SharedHdfsFileObservation(ControlArc::new(self))
    }
    pub(crate) fn configuration(&self) -> &HdfsConnectionSettingsV1 {
        &self.config
    }
    pub fn identity(&self) -> &HdfsOperationIdentity {
        &self.identity
    }
    pub fn root(&self) -> &HdfsMountedRootV1 {
        &self.request.root
    }
    pub fn path(&self) -> &HdfsAbsolutePath {
        &self.request.path
    }
    pub fn scope(&self) -> ScopeId {
        self.request.scope
    }
    pub fn content(&self) -> metadata::Result<Option<&HdfsContentWitness>> {
        match &self.outcome {
            Observed::Absent => Ok(None),
            Observed::Closed(content) => Ok(Some(content)),
            Observed::Refused(error) => Err(*error),
        }
    }
    /// Numeric endpoints frozen from every admitted main/tail replica mapping.
    /// This does not connect to DN or authorize a later Reader service set.
    pub fn datanodes(&self) -> impl Iterator<Item = (usize, SocketAddr, &ServiceBinding)> {
        self.datanodes
            .iter()
            .enumerate()
            .filter_map(|(index, numeric)| {
                Some((
                    index,
                    (*numeric)?,
                    self.config.config().datanode_mappings()[index].service(),
                ))
            })
    }
    pub fn observed_at_seconds(&self) -> i64 {
        self.observed_at_seconds
    }
    pub fn credential_expires_at_seconds(&self) -> i64 {
        self.expires_at
    }
    pub fn close(&self) -> prisena_hdfs_nn::CloseReport {
        self.close
    }
    pub fn answered_kdc_endpoint_ordinal(&self) -> Option<usize> {
        self.answered_kdc_endpoint_ordinal
    }
}

struct DecodeControl<'a>(&'a AuthorityControl);
impl metadata::Control for DecodeControl<'_> {
    fn checkpoint(&self) -> metadata::Result<()> {
        self.0.check().map(|_| ()).map_err(|error| match error {
            HdfsAccessFailure::Canceled => metadata::Failure::Canceled,
            HdfsAccessFailure::Revoked => metadata::Failure::Revoked,
            HdfsAccessFailure::Deadline | HdfsAccessFailure::NameNode(NnFailure::Deadline) => {
                metadata::Failure::Deadline
            }
            _ => metadata::Failure::Funding,
        })
    }
}

struct ObservationReply<'a> {
    logical: &'a [u8],
    call_id: u32,
    client_id: &'a [u8; 16],
    need_block_token: bool,
}
struct Decoded {
    outcome: Observed,
    datanodes: [Option<SocketAddr>; 64],
    owner: ledger::Permit,
}
fn result_quote() -> Option<usize> {
    control_arc_layout::<HdfsFileObservation>()
        .ok()?
        .checked_add(4096)
}

fn decode(
    response: ObservationReply<'_>,
    request: &ObservationRequest,
    config: &HdfsConnectionSettingsV1,
    account: &ledger::OperationAccount,
    control: &AuthorityControl,
) -> metadata::Result<Decoded> {
    if response.need_block_token {
        return Err(metadata::Failure::Request);
    }
    let request = metadata::HostObservationRequest::new(
        &request.root,
        &request.path,
        response.call_id,
        response.client_id,
    )?;
    let length = metadata::LogicalLength::check(
        u32::try_from(response.logical.len()).map_err(|_| metadata::Failure::Limit)?,
    )
    .map_err(|_| metadata::Failure::Limit)?;
    let control = DecodeControl(control);
    let requirements = metadata::host_requirements(&request, length, response.logical, &control)?;
    let mut budget = DecodeBudget::new(account);
    let result_owner = budget.reserve(result_quote().ok_or(metadata::Failure::Funding)?)?;
    let _frame = budget.reserve(
        std::mem::size_of::<DecodeBudget<'_>>()
            + std::mem::size_of::<metadata::HostLocatedObservation<'_, '_, '_>>(),
    )?;
    let mut slots = budget.slice(requirements.block_slots, metadata::HostScratchSlot::EMPTY)?;
    let mut order = budget.slice(requirements.duplicate_order_slots, 0u16)?;
    let observation = metadata::observe_host(
        &request,
        length,
        response.logical,
        config.config(),
        &mut slots.values,
        &mut order.values,
        &control,
    )?;
    let metadata::HostLocatedObservation::Closed(closed) = observation else {
        return Ok(Decoded {
            outcome: Observed::Absent,
            datanodes: [None; 64],
            owner: result_owner,
        });
    };
    let original = closed.content();
    let owner = budget.reserve(std::mem::size_of::<HdfsContentWitness>())?;
    let pool = original.block(0).map_or("", |block| block.pool_id);
    let mut pools = budget.slice(pool.len(), 0u8)?;
    pools.values.copy_from_slice(pool.as_bytes());
    let mut blocks = budget.slice(original.block_count(), EMPTY_BLOCK)?;
    for (index, slot) in blocks.values.iter_mut().enumerate() {
        metadata::Control::checkpoint(&control)?;
        let block = original.block(index).ok_or(metadata::Failure::Shape)?;
        *slot = ContentBlock {
            id: block.block_id,
            generation: block.generation_stamp,
            offset: block.offset,
            length: block.length,
        };
    }
    let mut datanodes = [None; 64];
    for (index, mapping) in closed.configured_mappings() {
        let endpoint = mapping.service().endpoint();
        let ip = endpoint.ip_addr().ok_or(metadata::Failure::Mapping)?;
        datanodes[index] = Some(SocketAddr::new(ip, endpoint.port()));
    }
    metadata::Control::checkpoint(&control)?;
    Ok(Decoded {
        outcome: Observed::Closed(HdfsContentWitness {
            blocks,
            pool: pools,
            file_id: original.file_id(),
            length: original.length(),
            modified: original.modification_time(),
            _owner: owner,
        }),
        datanodes,
        owner: result_owner,
    })
}

impl HdfsCheckOperation {
    /// Called only while owned by the original process driver on its dedicated
    /// HDFS thread. The finite synchronous parser has no detached producer.
    pub(super) async fn run_file_observation(
        &mut self,
        request: ObservationRequest,
    ) -> Result<HdfsFileObservation> {
        self.queue_payment = None;
        self.reserve_acquisition().await?;
        // Reject unresolved configured DN mappings before acquiring credentials.
        // HD-9 owns later bounded DNS; no ambient resolver is used here.
        if self
            .config
            .config()
            .datanode_mappings()
            .iter()
            .any(|mapping| mapping.service().endpoint().ip_addr().is_none())
        {
            return Err(HdfsAccessFailure::DnsNotImplemented);
        }
        let channel = tokio::select! {
            biased;
            _ = self.control.changed() => return Err(self.control.check().err().unwrap_or(HdfsAccessFailure::Canceled)),
            channel = ledger::HdfsAggregate::global().reserve_nn_channel(ledger::NnChannelClass::Priority, self.control.deadline) =>
                channel.map_err(|e| if e == ledger::BudgetFailure::Deadline { HdfsAccessFailure::Deadline } else { HdfsAccessFailure::Funding })?,
        };
        let configuration_payment = self
            .account
            .reserve_kerberos_owned(256 * 1024)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let config = self.config.clone();
        let control = self.control.clone();
        let account = self.account.clone();
        let _io_payment = account
            .reserve_kerberos_owned(std::mem::size_of::<kdc::KdcIo<'_>>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let io = kdc::KdcIo::new(config.config(), &control, &account)?;
        let services = self.acquire_services(&config, &io).await?;
        let answered_kdc_endpoint_ordinal = io.answered_endpoint_ordinal();
        let funding = self
            .account
            .begin_nn_reserved_owned(
                prisena_hdfs_nn::ConnectionAllowance {
                    max_calls: 1,
                    max_stream_bytes: 32 * 1024 * 1024,
                    max_admitted_logical_bytes: 8 * 1024 * 1024,
                },
                channel,
            )
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let credential = services.credential(0).ok_or(HdfsAccessFailure::Authority)?;
        let expires_at = credential.endtime();
        let mut client = NnClient::connect(
            NameNodeBinding {
                config: config.config(),
                numeric: self.numeric_nn,
            },
            Some(DiscoveryScope {
                id: request.scope,
                mounted_root: &request.root,
            }),
            credential,
            &*control,
            &funding,
            prisena_hdfs_nn::Limits {
                deadline: control.deadline,
                connection: funding.allowance(),
                traversal_entries: prisena_hdfs_nn::TraversalEntryCeilings {
                    max_inspected_entries: 0,
                    max_directory_entries: 0,
                },
            },
        )
        .await
        .map_err(HdfsAccessFailure::NameNode)?;
        let response = client
            .get_located_file_info(&request.path, false)
            .await
            .map_err(HdfsAccessFailure::NameNode)?;
        let close = client.close();
        funding.connection_closed();
        drop(services);
        let Decoded {
            outcome,
            datanodes,
            owner,
        } = match decode(
            ObservationReply {
                logical: response.logical(),
                call_id: response.call_id(),
                client_id: response.client_id(),
                need_block_token: response.need_block_token(),
            },
            &request,
            &config,
            &account,
            &control,
        ) {
            Ok(observed) => observed,
            Err(error) => Decoded {
                outcome: Observed::Refused(error),
                datanodes: [None; 64],
                owner: account
                    .reserve_owned(result_quote().ok_or(HdfsAccessFailure::Funding)?)
                    .map_err(|_| HdfsAccessFailure::Funding)?,
            },
        };
        drop(response);
        let observed_at_seconds = control.check()?.seconds();
        // KdcIo contains borrowed/inline state only. Its final use precedes the
        // config transfer; its original inline-state payment lasts to return.
        Ok(HdfsFileObservation {
            identity: self.identity.clone(),
            request,
            config,
            outcome,
            datanodes,
            expires_at,
            observed_at_seconds,
            close,
            answered_kdc_endpoint_ordinal,
            _configuration_payment: configuration_payment,
            _owner: owner,
        })
    }
}
