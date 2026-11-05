//! Move the actual accepted native Source/Open owners once. Neither a metadata
//! frame nor a peer's descriptive amounts can enter this custody on its own.
use super::*;
use crate::hdfs_reader_startup::SourceImportSelection;

pub(crate) struct OriginalSourceIdentity {
    source: String,
    worker_epoch: String,
    source_epoch: u64,
    readiness: [u8; 32],
    release_nonce: [u8; 32],
    pregrant_nonce: [u8; 32],
    metadata_profile_digest: [u8; 32],
    witness_fingerprint: [u8; 32],
}
impl OriginalSourceIdentity {
    pub(crate) fn source_epoch(&self) -> u64 {
        self.source_epoch
    }
    pub(crate) fn readiness(&self) -> [u8; 32] {
        self.readiness
    }
    pub(crate) fn release_nonce(&self) -> [u8; 32] {
        self.release_nonce
    }
    pub(crate) fn pregrant_nonce(&self) -> [u8; 32] {
        self.pregrant_nonce
    }
    pub(crate) fn metadata_profile_digest(&self) -> [u8; 32] {
        self.metadata_profile_digest
    }
    pub(crate) fn witness_fingerprint(&self) -> [u8; 32] {
        self.witness_fingerprint
    }
    pub(crate) fn into_ids(self) -> (String, String) {
        (self.source, self.worker_epoch)
    }
}

/// Decomposition of the sealed custody, never an alternative constructor input.
pub(crate) struct OriginalSourceParts {
    pub(crate) observation: HdfsFileObservation,
    pub(crate) reading: ReadingOperationAccount,
    pub(crate) producer: crate::hdfs_account::reading::OriginalFormatProducer,
    pub(crate) source_account: RootAccount,
    pub(crate) original_job: OperationAccount,
    pub(crate) identity: OriginalSourceIdentity,
    pub(crate) custody_payment: RootReservation,
    pub(crate) quote: prisena_format_plugin_contract::reader_open_requirements::ImportQuote,
}

/// The only constructor is the real accepted HdfsOpenFundingOwner below.
/// Fields stay private; there is no arbitrary-account, amount or wire importer.
#[must_use = "move these exact original owners into the native source/runner or retire them"]
pub(crate) struct OriginalHdfsSourceCustody<'a> {
    observation: HdfsFileObservation,
    reading: ReadingOperationAccount,
    producer: crate::hdfs_account::reading::OriginalFormatProducer,
    source_account: RootAccount,
    original_job: OperationAccount,
    identity: OriginalSourceIdentity,
    selected: &'a SourceImportSelection<'a>,
    // Actual copied identity/custody backing dies before this original payment.
    original: HdfsOpenFundingOwner,
    _control: RootReservation,
}
impl OriginalHdfsSourceCustody<'_> {
    pub(crate) fn check_current(&self) -> Result<(), SelectedHostError> {
        self.original.current()?;
        self.selected
            .check_current()
            .map_err(|_| funding_error(SelectedHostErrorCode::WorkerEpochFailed))
    }
    pub(crate) fn into_parts(self) -> OriginalSourceParts {
        let Self {
            observation,
            reading,
            producer,
            source_account,
            original_job,
            identity,
            selected,
            original,
            _control,
        } = self;
        drop(original);
        OriginalSourceParts {
            observation,
            reading,
            producer,
            source_account,
            original_job,
            identity,
            custody_payment: _control,
            quote: selected.import_quote(),
        }
    }
}

impl HdfsOpenFundingOwner {
    /// Called only with a selection bound by the complete native qualifier.
    /// Reserve every copied owner before allocation, then move the one original
    /// observation/reading account. A failed later import cannot retry by
    /// rebuilding another SourceRoot, reading account or metadata baseline.
    pub(crate) fn take_source_custody<'a>(
        &self,
        metadata: &HdfsOpenMetadataFrame,
        selected: &'a SourceImportSelection<'a>,
    ) -> Result<OriginalHdfsSourceCustody<'a>, SelectedHostError> {
        self.current()?;
        selected
            .check_current()
            .map_err(|_| funding_error(SelectedHostErrorCode::WorkerEpochFailed))?;
        if !self.0.same(&metadata._funding.0) || metadata.bytes.len() != selected.metadata_bytes() {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        let epoch = selected
            .connection()
            .process_epoch()
            .filter(|value| valid_wire_id(value, WORKER_ID_BYTES))
            .ok_or_else(|| funding_error(SelectedHostErrorCode::WorkerEpochFailed))?;
        let identity = self.identity();
        let source_epoch = identity::correlation(identity).source_epoch();
        let control_bytes = std::mem::size_of::<OriginalHdfsSourceCustody<'_>>()
            .checked_add(identity.source.len())
            .and_then(|n| n.checked_add(epoch.len()))
            .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let control = self
            .0
            .source_account()
            .reserve_owned(control_bytes)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut nonces = [[0; 32]; 3];
        for nonce in &mut nonces {
            getrandom::fill(nonce)
                .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
            if *nonce == [0; 32] {
                return Err(funding_error(SelectedHostErrorCode::InvalidState));
            }
        }
        let native_identity = OriginalSourceIdentity {
            source: copy_id(&identity.source)?,
            worker_epoch: copy_id(epoch)?,
            source_epoch,
            readiness: nonces[0],
            release_nonce: nonces[1],
            pregrant_nonce: nonces[2],
            metadata_profile_digest: selected.metadata_profile_digest(),
            witness_fingerprint: metadata.fingerprint(),
        };
        let mut state = self.0.state()?;
        if !matches!(state.phase, Phase::Accepted)
            || !matches!(state.custody, Custody::Pending)
            || state.stopped
            || state.remote_attempted
            || !state.metadata_encoded
            || state.reading.is_none()
            || state.observation.is_none()
        {
            return Err(funding_error(SelectedHostErrorCode::RequestConflict));
        }
        // This is the final fallible fence before the one-way ownership move.
        self.0
            .original_job()
            .checkpoint()
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        selected
            .check_current()
            .map_err(|_| funding_error(SelectedHostErrorCode::WorkerEpochFailed))?;
        let producer = state
            .reading
            .as_mut()
            .expect("checked original reading owner")
            .reserve_format_producer(selected.qualification())
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        // A lifecycle ownership move, not a successful qualifier or physical
        // retirement fact. The returned sealed custody now owns both originals.
        state.custody = Custody::Native;
        Ok(OriginalHdfsSourceCustody {
            observation: state
                .observation
                .take()
                .expect("checked original observation"),
            reading: state
                .reading
                .take()
                .expect("checked original reading owner"),
            producer,
            source_account: self.0.source_account().clone(),
            original_job: self.0.original_job().clone(),
            identity: native_identity,
            selected,
            original: self.clone(),
            _control: control,
        })
    }
}

/// Native preparation only: the original Source/Open owners and full metadata
/// remain held while the caller installs its real descriptor/notification path.
/// No public field or constructor can turn metadata, a quote or a flag into it.
#[must_use = "finish native source installation under current publication fences or drop all local owners"]
pub struct PreparedNativeHdfsSource {
    import: crate::hdfs_reader_export::NativeSourceImport,
    metadata: HdfsOpenMetadataFrame,
    qualification: crate::hdfs_reader_startup::SelectedNativeStartupQualification,
    operation_key: String,
    description: NativeHdfsDescription,
    _control: RootReservation,
}
impl PreparedNativeHdfsSource {
    pub fn source(&self) -> &crate::hdfs_reader_export::HdfsRetainedSourceOwner {
        self.import.source()
    }
    pub fn metadata(&self) -> &HdfsOpenMetadataFrame {
        &self.metadata
    }
    pub(crate) fn into_metadata(self) -> Result<NativeMetadataPreparation, SelectedHostError> {
        NativeMetadataPreparation::new(
            self.import,
            self.metadata,
            self.qualification,
            self.operation_key,
            self.description,
            self._control,
        )
    }
}
impl Workbench {
    /// The real original-payer Source constructor. The current selected native
    /// census still refuses before a metadata encode, private description or
    /// ownership move when any required implementation/phase remains missing.
    /// The successful path performs all actual reservations and ownership moves;
    /// publication/descriptor delivery remain separately native and one-use.
    pub(super) fn prepare_native_hdfs_source_qualified(
        &self,
        selection: &ValidatedOperationSelection,
        open_request_id: &str,
        qualified: crate::hdfs_reader_startup::SelectedNativeStartupQualification,
        context: &crate::connection_registry::hdfs_access::reader_runner::ReaderRunnerContext<'_>,
    ) -> Result<PreparedNativeHdfsSource, SelectedHostError> {
        self.ensure_open()?;
        let route = self
            .process
            .workers
            .route_provider(&ProviderOperation::verified(selection))?;
        let funding = {
            let state = lock(&self.state)?;
            let opening = state
                .openings
                .get(open_request_id)
                .filter(|opening| opening.route.can_bind(&route) && opening.source.is_none())
                .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
            let funding = opening
                .hdfs_funding
                .as_ref()
                .filter(|funding| {
                    funding.matches_open(
                        &self.window_id,
                        open_request_id,
                        &opening.source_reference,
                    )
                })
                .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
            funding.clone()
        };
        funding.current()?;
        context
            .check_original(funding.0.original_job())
            .map_err(|_| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        let layouts = route
            .connection
            .hdfs_description_layouts(&route.declaration.operation_key)?;
        let mut payments = [const { None }; 4];
        for (slot, layout) in payments.iter_mut().zip([
            layouts.request_object,
            layouts.request_owned_heap,
            layouts.accepted_description_object,
            layouts.accepted_reply_owned_heap,
        ]) {
            *slot = Some(
                funding
                    .0
                    .source_account()
                    .reserve_owned(layout.size())
                    .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?,
            );
        }
        let description = route
            .connection
            .describe_hdfs_open(&route.declaration.operation_key)?;
        let metadata = funding.encode_metadata()?;
        let selected = qualified
            .bind_source_import(&route.connection, &description, metadata.bytes.len())
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        let control = funding
            .0
            .source_account()
            .reserve_owned(
                std::mem::size_of::<PreparedNativeHdfsSource>()
                    .checked_add(route.declaration.operation_key.len())
                    .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?,
            )
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let custody = funding.take_source_custody(&metadata, &selected)?;
        let import = crate::hdfs_reader_export::NativeSourceImport::from_original(custody)
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        funding.current()?;
        let state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire)
            || state
                .revoked_connection_revisions
                .contains(funding.revision())
            || !state.openings.get(open_request_id).is_some_and(|opening| {
                opening.route.can_bind(&route)
                    && opening.source.is_none()
                    && opening
                        .hdfs_funding
                        .as_ref()
                        .is_some_and(|current| current.0.same(&funding.0))
            })
            || !route.connection.is_live()
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        Ok(PreparedNativeHdfsSource {
            import,
            metadata,
            qualification: qualified,
            operation_key: copy_id(&route.declaration.operation_key)?,
            description: NativeHdfsDescription {
                description,
                _payments: payments,
            },
            _control: control,
        })
    }
}
pub(super) struct NativeHdfsDescription {
    pub(super) description: prisena_format_plugin_host::HdfsOpenDescription,
    _payments: [Option<RootReservation>; 4],
}
