//! Stock HDFS through one Host Storage Session.

#[cfg(feature = "hdfs-kerberos")]
mod kerberos;
#[cfg(feature = "hdfs-kerberos")]
pub use kerberos::{HdfsKeytabSource, HdfsVaultKeytab};

#[cfg(all(test, feature = "hdfs-kerberos"))]
#[path = "hdfs_kerberos_tests.rs"]
mod kerberos_tests;
#[cfg(test)]
#[path = "hdfs_tests.rs"]
mod tests;

use std::{ffi::OsString, sync::Arc};

#[cfg(feature = "hdfs-kerberos")]
use prisena_hdfs_contract::HdfsAuthenticationV2;
use prisena_hdfs_contract::{HdfsAbsolutePath, HdfsConnectionConfigV2, MinimumProtectionV2};
use prisena_hdfs_nn::{
    ByteReservation, Failure, KerberosNameNodeFacts, LocatedFile, NameNodeClient,
    NameNodeObservation, NameNodeProtection, Operation, OperationScope, ProtocolBudget,
    ProtocolBytes, ServerDefaults,
};
#[cfg(feature = "hdfs-kerberos")]
use prisena_hdfs_nn::{DataEncryptionKey, DataNodeProtection};

use crate::{
    AuthenticationMethod, Backend, BackendFuture, ByteAllowance, DirectoryBatch, EntryKind,
    EntryObservation, EntryStat, HdfsEntryFacts, IoContext, LimitAxis, ListContinuation,
    ListRequest, MAX_DIRECTORY_ENTRIES, NegotiatedProtection, Protection, ReadRangeRequest,
    RemoteLocator, RevisionWitness, SessionCheck, SessionCheckFailure, SignInPermit, StatKind,
    StatRequest, StorageAccess, StorageError, StorageFailure, StorageSessionHandle,
    StorageSessionKey, UnsupportedSource,
};

#[cfg(feature = "hdfs-kerberos")]
use crate::DataNodeCipher;

const MAX_VISIBLE_HDFS_ENTRIES: usize = 5_000;

impl StorageAccess {
    /// Install the process's native, Settings-owned keytab resolver once.
    #[cfg(feature = "hdfs-kerberos")]
    pub fn install_hdfs_keytab_source(
        &self,
        source: Arc<dyn HdfsKeytabSource>,
    ) -> Result<(), StorageFailure> {
        self.hdfs_keytabs
            .set(source)
            .map_err(|_| StorageFailure::Internal)
    }

    /// Select the Storage Session for the original HDFS settings.
    pub fn hdfs_metadata_session(
        &self,
        key: StorageSessionKey,
        configuration: &HdfsConnectionConfigV2,
    ) -> Result<StorageSessionHandle, StorageError> {
        let backend = self.hdfs_metadata_backend(&key, configuration, false)?;
        self.session(key, || backend)
    }

    /// Check a fresh session for the exact configured HDFS authentication.
    pub async fn check_hdfs_connection(
        self: &Arc<Self>,
        key: StorageSessionKey,
        configuration: &HdfsConnectionConfigV2,
    ) -> Result<SessionCheck, SessionCheckFailure> {
        let backend = self.hdfs_metadata_backend(&key, configuration, true)?;
        self.check_candidate(key, backend).await
    }

    fn hdfs_metadata_backend(
        &self,
        key: &StorageSessionKey,
        configuration: &HdfsConnectionConfigV2,
        checking: bool,
    ) -> Result<HdfsBackend, StorageFailure> {
        #[cfg(feature = "hdfs-kerberos")]
        if matches!(
            configuration.authentication(),
            HdfsAuthenticationV2::Kerberos { .. }
        ) {
            let source = self
                .hdfs_keytabs
                .get()
                .ok_or(StorageFailure::CredentialUnavailable)?;
            return HdfsBackend::for_kerberos(key.clone(), configuration, Arc::clone(source));
        }
        #[cfg(not(feature = "hdfs-kerberos"))]
        let _ = key;
        if checking {
            HdfsBackend::for_check(configuration)
        } else {
            HdfsBackend::new(configuration)
        }
    }
}

/// Construct with the admitted Connection Revision's validated configuration.
pub struct HdfsBackend {
    namenode: HdfsNameNode,
    minimum_protection: MinimumProtectionV2,
    metadata_attempts: u32,
}

enum HdfsNameNode {
    Simple(Arc<NameNodeClient>),
    #[cfg(feature = "hdfs-kerberos")]
    Kerberos(kerberos::KerberosSession),
}

impl HdfsBackend {
    pub fn new(configuration: &HdfsConnectionConfigV2) -> Result<Self, StorageFailure> {
        Self::simple_backend(configuration, NameNodeClient::for_storage_session)
    }

    pub fn for_check(configuration: &HdfsConnectionConfigV2) -> Result<Self, StorageFailure> {
        Self::simple_backend(configuration, NameNodeClient::for_storage_check)
    }

    fn simple_backend(
        configuration: &HdfsConnectionConfigV2,
        client: fn(&HdfsConnectionConfigV2) -> prisena_hdfs_nn::Result<NameNodeClient>,
    ) -> Result<Self, StorageFailure> {
        let client = client(configuration).map_err(storage_failure)?;
        Ok(Self {
            namenode: HdfsNameNode::Simple(Arc::new(client)),
            minimum_protection: configuration.minimum_protection(),
            metadata_attempts: metadata_attempts(configuration),
        })
    }

    /// Construct a Kerberos backend for an exact Storage Session.
    #[cfg(feature = "hdfs-kerberos")]
    pub fn for_kerberos(
        key: crate::StorageSessionKey,
        configuration: &HdfsConnectionConfigV2,
        credentials: Arc<dyn HdfsKeytabSource>,
    ) -> Result<Self, StorageFailure> {
        let session = kerberos::KerberosSession::new(key, configuration, credentials)?;
        Ok(Self {
            namenode: HdfsNameNode::Kerberos(session),
            minimum_protection: configuration.minimum_protection(),
            metadata_attempts: metadata_attempts(configuration),
        })
    }

    async fn namenode(
        &self,
        io: &IoContext,
        operation: &mut Operation,
        check_permit: Option<&SignInPermit>,
    ) -> Result<Arc<NameNodeClient>, StorageFailure> {
        #[cfg(not(feature = "hdfs-kerberos"))]
        let _ = (io, operation, check_permit);
        match &self.namenode {
            HdfsNameNode::Simple(client) => Ok(Arc::clone(client)),
            #[cfg(feature = "hdfs-kerberos")]
            HdfsNameNode::Kerberos(session) => session.client(io, operation, check_permit).await,
        }
    }

    async fn check_connection(
        &self,
        io: IoContext,
        sign_in: &SignInPermit,
    ) -> Result<NegotiatedProtection, StorageFailure> {
        let mut operation = protocol_operation(&io, self.metadata_attempts);
        self.namenode(&io, &mut operation, Some(sign_in))
            .await?
            .check_server_defaults(&mut operation)
            .await
            .map_err(|error| name_node_failure(error, &operation))?;
        let observed = observed_name_node(&operation)?;
        if observed.authentication == AuthenticationMethod::Simple
            && self.minimum_protection != MinimumProtectionV2::FollowCluster
        {
            return Err(StorageFailure::ProtectionInsufficient(Some(observed)));
        }
        io.observe_protection(observed.clone());
        Ok(observed)
    }

    async fn list_directory(
        &self,
        request: ListRequest,
        io: IoContext,
    ) -> Result<DirectoryBatch, StorageFailure> {
        let path = absolute_path(&request.directory)?;
        let mut directory = io.hdfs_state().directory.lock().await;
        io.checkpoint()?;
        let directory = directory.get_or_insert_with(|| ListingScope {
            path: path.clone(),
            inspected: 0,
            visible: 0,
        });
        if directory.path != path {
            return Err(StorageFailure::PermissionDenied);
        }
        let inspect = MAX_DIRECTORY_ENTRIES as usize - directory.inspected;
        let visible =
            (MAX_VISIBLE_HDFS_ENTRIES - directory.visible).min(request.max_entries as usize);
        if inspect == 0 || visible == 0 {
            return Err(StorageFailure::Limit(LimitAxis::DirectoryEntries));
        }
        let after = request
            .continuation
            .as_ref()
            .map(|cursor| std::str::from_utf8(cursor.cursor()))
            .transpose()
            .map_err(|_| StorageFailure::Protocol)?;
        let mut operation = protocol_operation(&io, self.metadata_attempts);
        let listing = self
            .namenode(&io, &mut operation, None)
            .await?
            .get_listing_bounded(&mut operation, &path, after, inspect)
            .await
            .map_err(|error| name_node_failure(error, &operation))?;
        let inspected_entries = listing.entries.len();
        directory.inspected += inspected_entries;
        let more = listing.entries.len() > visible || listing.remaining_entries > 0;
        let mut entries = listing.entries;
        entries.truncate(visible);
        directory.visible += entries.len();
        let continuation = if more {
            let last = entries.last().ok_or(StorageFailure::Protocol)?;
            Some(ListContinuation::for_request(
                &request,
                last.name.as_bytes().into(),
            )?)
        } else {
            None
        };
        io.observe_protection(observed_name_node(&operation)?);
        Ok(DirectoryBatch {
            inspected_entries: inspected_entries as u32,
            #[cfg(feature = "ftps")]
            ftps: None,
            unrepresentable_entries: 0,
            entries: entries
                .into_iter()
                .map(|entry| EntryObservation {
                    kind: entry_kind(entry.kind),
                    hdfs: Some(hdfs_facts(&entry)),
                    attributes: None,
                    #[cfg(feature = "s3")]
                    s3: None,
                    name: OsString::from(entry.name),
                })
                .collect(),
            continuation,
            partial_limit: None,
        })
    }

    async fn observe(
        &self,
        request: StatRequest,
        io: IoContext,
    ) -> Result<EntryStat, StorageFailure> {
        let path = absolute_path(&request.locator)?;
        let mut operation = protocol_operation(
            &io,
            if request.kind == StatKind::Entry {
                self.metadata_attempts
            } else {
                3
            },
        );
        let (value, protection) = match request.kind {
            StatKind::Entry => {
                let entry = self
                    .namenode(&io, &mut operation, None)
                    .await?
                    .get_file_info(&mut operation, &path)
                    .await
                    .map_err(|error| name_node_failure(error, &operation))?;
                let value = EntryStat {
                    kind: entry_kind(entry.kind),
                    witness: None,
                    hdfs: Some(hdfs_facts(&entry)),
                    attributes: None,
                };
                (value, observed_name_node(&operation)?)
            }
            StatKind::FileWitness => {
                let mut retained = io.hdfs_state().file.lock().await;
                io.checkpoint()?;
                if retained
                    .as_ref()
                    .is_some_and(|original| original.path != path)
                {
                    return Err(StorageFailure::PermissionDenied);
                }
                let client = self.namenode(&io, &mut operation, None).await?;
                let (witness, protection) = if retained.is_none() && io.can_read_source() {
                    let original = self.prepare_file(&client, path, &mut operation).await?;
                    let witness = original.witness.clone();
                    let protection = original.name_node.clone();
                    *retained = Some(Arc::new(original));
                    (witness, protection)
                } else {
                    // Each explicit observation after the first checks the
                    // current closed-file identity without replacing its read source.
                    let current = client
                        .get_located_file_info(&mut operation, &path, false)
                        .await
                        .map_err(|error| name_node_failure(error, &operation))?;
                    (
                        RevisionWitness::Hdfs(HdfsFileWitness::from_file(&current)?),
                        observed_name_node(&operation)?,
                    )
                };
                let value = EntryStat {
                    kind: EntryKind::File,
                    witness: Some(witness),
                    hdfs: None,
                    attributes: None,
                };
                (value, protection)
            }
        };
        io.observe_protection(protection);
        Ok(value)
    }

    async fn prepare_file(
        &self,
        client: &NameNodeClient,
        path: HdfsAbsolutePath,
        operation: &mut Operation,
    ) -> Result<ReadSource, StorageFailure> {
        #[cfg(feature = "hdfs-kerberos")]
        if matches!(self.namenode, HdfsNameNode::Kerberos(_)) {
            client
                .pin_ticket_generation(operation)
                .map_err(storage_failure)?;
        }
        let file = client
            .get_located_file_info(operation, &path, true)
            .await
            .map_err(|error| name_node_failure(error, operation))?;
        let name_node = observed_name_node(operation)?;
        let defaults = client
            .get_server_defaults(operation)
            .await
            .map_err(|error| name_node_failure(error, operation))?;
        let witness = RevisionWitness::Hdfs(HdfsFileWitness::from_file(&file)?);
        #[cfg(feature = "hdfs-kerberos")]
        let key = if matches!(self.namenode, HdfsNameNode::Kerberos(_))
            && defaults.encrypt_data_transfer()
        {
            Some(
                client
                    .get_data_encryption_key(operation, &defaults)
                    .await
                    .map_err(|error| name_node_failure(error, operation))?,
            )
        } else {
            None
        };
        Ok(ReadSource {
            path,
            witness,
            file,
            defaults,
            #[cfg(feature = "hdfs-kerberos")]
            key,
            name_node,
        })
    }

    async fn read(
        &self,
        request: ReadRangeRequest,
        io: IoContext,
    ) -> Result<Box<[u8]>, StorageFailure> {
        let path = absolute_path(&request.file.locator)?;
        if !matches!(request.file.witness, RevisionWitness::Hdfs(_)) {
            return Err(StorageFailure::PermissionDenied);
        }
        let mut operation = protocol_operation(&io, 3);
        let original = {
            let mut retained = io.hdfs_state().file.lock().await;
            io.checkpoint()?;
            if let Some(original) = retained.as_ref() {
                if original.path != path {
                    return Err(StorageFailure::PermissionDenied);
                }
                if original.witness != request.file.witness {
                    return Err(StorageFailure::SourceChanged);
                }
                Arc::clone(original)
            } else {
                let client = self.namenode(&io, &mut operation, None).await?;
                let original = self.prepare_file(&client, path, &mut operation).await?;
                if original.witness != request.file.witness {
                    return Err(StorageFailure::SourceChanged);
                }
                let original = Arc::new(original);
                *retained = Some(Arc::clone(&original));
                original
            }
        };
        #[cfg(feature = "hdfs-kerberos")]
        if matches!(self.namenode, HdfsNameNode::Kerberos(_)) {
            let result = prisena_hdfs_dn::read_stock_range(
                &mut operation,
                &original.defaults,
                &original.file,
                original.key.as_ref(),
                request.offset,
                request.length as usize,
            )
            .await;
            let bytes = result.map_err(|error| {
                if error == Failure::ProtectionInsufficient {
                    return StorageFailure::ProtectionInsufficient(
                        operation.data_node_protection_refusal().map(|data_node| {
                            data_node_protection(original.name_node.clone(), data_node)
                        }),
                    );
                }
                storage_failure(error)
            })?;
            io.observe_data_node(
                &original.name_node,
                operation
                    .data_node_protection()
                    .ok_or(StorageFailure::Protocol)?,
            );
            return Ok(bytes.into_boxed_slice());
        }
        let bytes = prisena_hdfs_dn::read_range(
            &mut operation,
            &original.defaults,
            &original.file,
            request.offset,
            request.length as usize,
        )
        .await
        .map_err(storage_failure)?;
        let mut observed = original.name_node.clone();
        observed.data_node = Some(Protection::None);
        io.observe_protection(observed);
        Ok(bytes.into_boxed_slice())
    }
}

impl Backend for HdfsBackend {
    fn list(&self, request: ListRequest, io: IoContext) -> BackendFuture<'_, DirectoryBatch> {
        Box::pin(self.list_directory(request, io))
    }

    fn stat(&self, request: StatRequest, io: IoContext) -> BackendFuture<'_, EntryStat> {
        Box::pin(self.observe(request, io))
    }

    fn read_range(&self, request: ReadRangeRequest, io: IoContext) -> BackendFuture<'_, Box<[u8]>> {
        Box::pin(self.read(request, io))
    }

    fn check<'a>(
        &'a self,
        io: IoContext,
        sign_in: &'a SignInPermit,
    ) -> BackendFuture<'a, NegotiatedProtection> {
        Box::pin(self.check_connection(io, sign_in))
    }

    fn drain(&self) {
        match &self.namenode {
            HdfsNameNode::Simple(client) => client.drain(),
            #[cfg(feature = "hdfs-kerberos")]
            HdfsNameNode::Kerberos(session) => session.drain(),
        }
    }
}

#[derive(Default)]
pub(crate) struct OperationState {
    protocol: OperationScope,
    directory: tokio::sync::Mutex<Option<ListingScope>>,
    file: tokio::sync::Mutex<Option<Arc<ReadSource>>>,
    protection: std::sync::Mutex<ProtectionObservation>,
    #[cfg(feature = "hdfs-kerberos")]
    kerberos_client: tokio::sync::Mutex<Option<Arc<NameNodeClient>>>,
}

#[derive(Default)]
struct ProtectionObservation {
    facts: Option<NegotiatedProtection>,
    #[cfg(feature = "hdfs-kerberos")]
    data_node: Option<DataNodeProtection>,
}

impl OperationState {
    pub(crate) fn retire(&self, clean: bool) {
        self.protocol.retire(clean);
    }

    pub(crate) fn observe_protection(&self, observation: &NegotiatedProtection) {
        let mut protection = crate::lock(&self.protection);
        // A later NameNode-only observation cannot erase an observed DataNode leg.
        if observation.data_node.is_some()
            || protection
                .facts
                .as_ref()
                .is_none_or(|prior| prior.data_node.is_none())
        {
            protection.facts = Some(observation.clone());
        }
    }

    #[cfg(feature = "hdfs-kerberos")]
    pub(crate) fn observe_data_node(
        &self,
        name_node: &NegotiatedProtection,
        data_node: DataNodeProtection,
    ) -> NegotiatedProtection {
        let mut protection = crate::lock(&self.protection);
        let common = protection
            .data_node
            .map_or(data_node, |earlier| earlier.common_protection(data_node));
        protection.data_node = Some(common);
        protection.facts = Some(data_node_protection(name_node.clone(), common));
        data_node_protection(name_node.clone(), data_node)
    }

    pub(crate) fn protection(&self) -> Option<NegotiatedProtection> {
        crate::lock(&self.protection).facts.clone()
    }

    #[cfg(feature = "hdfs-kerberos")]
    pub(crate) fn read_ticket_deadline(
        &self,
    ) -> Result<Option<std::time::Instant>, StorageFailure> {
        self.protocol
            .read_ticket_deadline()
            .map_err(storage_failure)
    }
}

struct ListingScope {
    path: HdfsAbsolutePath,
    inspected: usize,
    visible: usize,
}

struct ReadSource {
    path: HdfsAbsolutePath,
    witness: RevisionWitness,
    file: LocatedFile,
    defaults: ServerDefaults,
    #[cfg(feature = "hdfs-kerberos")]
    key: Option<DataEncryptionKey>,
    name_node: NegotiatedProtection,
}

fn absolute_path(locator: &RemoteLocator) -> Result<HdfsAbsolutePath, StorageFailure> {
    let relative = locator
        .as_path()
        .and_then(std::path::Path::to_str)
        .ok_or(StorageFailure::PermissionDenied)?;
    HdfsAbsolutePath::new(&format!("/{relative}")).map_err(|_| StorageFailure::PermissionDenied)
}

fn entry_kind(kind: prisena_hdfs_nn::EntryKind) -> EntryKind {
    use prisena_hdfs_nn::EntryKind as HdfsKind;
    match kind {
        HdfsKind::Directory => EntryKind::Directory,
        HdfsKind::File => EntryKind::File,
        HdfsKind::Unsupported(prisena_hdfs_nn::UnsupportedSource::Symlink) => EntryKind::Symlink,
        HdfsKind::Unsupported(_) | HdfsKind::UnavailablePath => EntryKind::Other,
    }
}

fn hdfs_facts(entry: &prisena_hdfs_nn::Entry) -> HdfsEntryFacts {
    HdfsEntryFacts {
        file_id: entry.file_id,
        length: entry.length,
        modified_ms: entry.modified_ms,
        unsupported_source: match entry.kind {
            prisena_hdfs_nn::EntryKind::Unsupported(family) => Some(unsupported_source(family)),
            _ => None,
        },
    }
}

fn unsupported_source(family: prisena_hdfs_nn::UnsupportedSource) -> UnsupportedSource {
    use prisena_hdfs_nn::UnsupportedSource as HdfsUnsupported;
    match family {
        HdfsUnsupported::ErasureCoded => UnsupportedSource::ErasureCoded,
        HdfsUnsupported::EncryptionZone => UnsupportedSource::EncryptionZone,
        HdfsUnsupported::Symlink => UnsupportedSource::Symlink,
        HdfsUnsupported::UnderConstruction => UnsupportedSource::UnderConstruction,
    }
}

fn simple_protection() -> NegotiatedProtection {
    NegotiatedProtection {
        authentication: AuthenticationMethod::Simple,
        responding_name_node: None,
        service_principal: None,
        ticket_encryption_type: None,
        name_node: Protection::None,
        data_node: None,
        data_node_cipher: None,
    }
}

#[cfg(feature = "hdfs-kerberos")]
fn data_node_protection(
    mut base: NegotiatedProtection,
    observed: DataNodeProtection,
) -> NegotiatedProtection {
    let (protection, cipher) = match observed {
        DataNodeProtection::Plaintext => (Protection::None, None),
        DataNodeProtection::Authentication => (Protection::Authentication, None),
        DataNodeProtection::Integrity => (Protection::Integrity, None),
        DataNodeProtection::TripleDesPrivacy => {
            (Protection::Privacy, Some(DataNodeCipher::TripleDes))
        }
        DataNodeProtection::AesCtrPrivacy => (Protection::Privacy, Some(DataNodeCipher::AesCtr)),
        DataNodeProtection::MixedPrivacy => (Protection::Privacy, None),
    };
    base.data_node = Some(protection);
    base.data_node_cipher = cipher;
    base
}

fn observed_name_node(operation: &Operation) -> Result<NegotiatedProtection, StorageFailure> {
    let mut protection = match operation
        .name_node_observation()
        .ok_or(StorageFailure::Protocol)?
    {
        NameNodeObservation::Simple => simple_protection(),
        NameNodeObservation::Kerberos(facts) => kerberos_protection(facts.protection, Some(facts)),
    };
    protection.responding_name_node = operation.responding_name_node().map(ToString::to_string);
    Ok(protection)
}

fn name_node_failure(error: Failure, operation: &Operation) -> StorageFailure {
    if let Failure::KerberosProtectionInsufficient(protection) = error {
        let facts = operation
            .name_node_minimum_refusal()
            .filter(|facts| facts.protection == protection);
        let mut observed = kerberos_protection(protection, facts);
        if facts.is_some() {
            observed.responding_name_node =
                operation.responding_name_node().map(ToString::to_string);
        }
        return StorageFailure::ProtectionInsufficient(Some(observed));
    }
    storage_failure(error)
}

fn kerberos_protection(
    protection: NameNodeProtection,
    authenticated: Option<&KerberosNameNodeFacts>,
) -> NegotiatedProtection {
    NegotiatedProtection {
        authentication: AuthenticationMethod::Kerberos,
        responding_name_node: None,
        service_principal: authenticated.map(|facts| facts.service_principal.clone()),
        ticket_encryption_type: authenticated.map(|facts| facts.ticket_encryption_type),
        name_node: match protection {
            NameNodeProtection::Authentication => Protection::Authentication,
            NameNodeProtection::Integrity => Protection::Integrity,
            NameNodeProtection::Privacy => Protection::Privacy,
        },
        data_node: None,
        data_node_cipher: None,
    }
}

/// The complete ordered content identity. Endpoints, tokens and mutable replica
/// placement are retained only in the admitted operation's read source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HdfsFileWitness {
    file_id: u64,
    len: u64,
    mtime_ms: u64,
    blocks: Arc<[HdfsBlockWitness]>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HdfsBlockWitness {
    pub pool_id: String,
    pub block_id: u64,
    pub generation_stamp: u64,
    pub offset: u64,
    pub len: u64,
}

impl HdfsFileWitness {
    fn from_file(file: &LocatedFile) -> Result<Self, StorageFailure> {
        let entry = file.entry();
        let file_id = entry.file_id.ok_or(StorageFailure::Protocol)?;
        Ok(Self {
            file_id,
            len: entry.length,
            mtime_ms: entry.modified_ms,
            blocks: file
                .blocks()
                .iter()
                .map(|block| HdfsBlockWitness {
                    pool_id: block.pool.clone(),
                    block_id: block.id,
                    generation_stamp: block.generation,
                    offset: block.offset,
                    len: block.length,
                })
                .collect(),
        })
    }

    pub fn file_id(&self) -> u64 {
        self.file_id
    }
    pub fn file_len(&self) -> u64 {
        self.len
    }
    pub fn blocks(&self) -> &[HdfsBlockWitness] {
        &self.blocks
    }

    pub(crate) fn modified_unix_time(&self) -> (i64, i64) {
        (
            (self.mtime_ms / 1000) as i64,
            ((self.mtime_ms % 1000) * 1_000_000) as i64,
        )
    }

    pub(crate) fn canonical_bytes(&self) -> Vec<u8> {
        let mut bytes = vec![2];
        for value in [self.file_id, self.len, self.mtime_ms] {
            bytes.extend(value.to_be_bytes());
        }
        bytes.extend((self.blocks.len() as u32).to_be_bytes());
        for block in self.blocks.iter() {
            bytes.extend((block.pool_id.len() as u16).to_be_bytes());
            bytes.extend(block.pool_id.as_bytes());
            for value in [
                block.block_id,
                block.generation_stamp,
                block.offset,
                block.len,
            ] {
                bytes.extend(value.to_be_bytes());
            }
        }
        bytes
    }
}

fn metadata_attempts(configuration: &HdfsConnectionConfigV2) -> u32 {
    if configuration.name_nodes().len() > 1 {
        3
    } else {
        1
    }
}

fn protocol_operation(io: &IoContext, maximum_attempts: u32) -> Operation {
    Operation::for_storage(
        io.hdfs_state().protocol.clone(),
        io.deadline(),
        io.clone(),
        maximum_attempts,
    )
}

impl ProtocolBudget for IoContext {
    fn checkpoint(&self) -> prisena_hdfs_nn::Result<()> {
        IoContext::checkpoint(self).map_err(protocol_failure)
    }

    fn request(&self) -> prisena_hdfs_nn::Result<()> {
        IoContext::request(self).map_err(protocol_failure)
    }

    fn attempt(&self) -> prisena_hdfs_nn::Result<()> {
        IoContext::attempt(self).map_err(protocol_failure)
    }

    fn reserve(
        &self,
        kind: ProtocolBytes,
        bytes: u64,
    ) -> prisena_hdfs_nn::Result<Box<dyn ByteReservation>> {
        let reserved = match kind {
            ProtocolBytes::Source => self.source_io(bytes),
            ProtocolBytes::Wire => self.wire_io(bytes),
        }
        .map_err(protocol_failure)?;
        Ok(Box::new(reserved))
    }
}

impl ByteReservation for ByteAllowance {
    fn consumed(&mut self, bytes: u64) -> prisena_hdfs_nn::Result<()> {
        ByteAllowance::consumed(self, bytes).map_err(protocol_failure)
    }
}

fn protocol_failure(error: StorageFailure) -> Failure {
    use prisena_hdfs_nn::LimitReason;
    match error {
        StorageFailure::Canceled | StorageFailure::Revoked | StorageFailure::TrustChanged => {
            Failure::Canceled
        }
        StorageFailure::Deadline => Failure::Deadline,
        StorageFailure::Limit(axis) => Failure::Limit(match axis {
            LimitAxis::LogicalRequests => LimitReason::LogicalRequests,
            LimitAxis::PhysicalAttempts => LimitReason::PhysicalAttempts,
            LimitAxis::SourceBytes => LimitReason::SourceBytes,
            LimitAxis::WireBytes => LimitReason::WireBytes,
            LimitAxis::DirectoryEntries => LimitReason::DirectoryEntries,
            _ => LimitReason::ProtocolInput,
        }),
        _ => Failure::Protocol,
    }
}

fn storage_failure(error: Failure) -> StorageFailure {
    use prisena_hdfs_nn::LimitReason;
    match error {
        Failure::Canceled => StorageFailure::Canceled,
        Failure::Deadline => StorageFailure::Deadline,
        Failure::Connect
        | Failure::Io
        | Failure::Eof
        | Failure::Standby
        | Failure::ReplicaUnavailable => StorageFailure::EndpointUnavailable,
        Failure::PermissionDenied => StorageFailure::PermissionDenied,
        Failure::CredentialUnavailable => StorageFailure::CredentialUnavailable,
        Failure::CredentialExpired | Failure::DataEncryptionKeyExpired => {
            StorageFailure::CredentialExpired
        }
        Failure::AuthenticationMethod | Failure::KerberosAuthenticationMethod => {
            StorageFailure::Unauthorized {
                method_mismatch: true,
            }
        }
        Failure::AccessToken | Failure::DataEncryptionKeyRefused => StorageFailure::Unauthorized {
            method_mismatch: false,
        },
        Failure::NotFound => StorageFailure::NotFound,
        Failure::NotDirectory => StorageFailure::NotDirectory,
        Failure::NotFile => StorageFailure::NotFile,
        Failure::UnsupportedSource(family) => {
            StorageFailure::UnsupportedSource(unsupported_source(family))
        }
        Failure::ProtectionInsufficient => StorageFailure::ProtectionInsufficient(None),
        Failure::KerberosProtectionInsufficient(protection) => {
            StorageFailure::ProtectionInsufficient(Some(kerberos_protection(protection, None)))
        }
        Failure::UnsupportedConfiguration => StorageFailure::UnsupportedConfiguration,
        Failure::UnsupportedDataProtection => StorageFailure::UnsupportedDataProtection,
        Failure::Limit(axis) => StorageFailure::Limit(match axis {
            LimitReason::LogicalRequests => LimitAxis::LogicalRequests,
            LimitReason::PhysicalAttempts => LimitAxis::PhysicalAttempts,
            LimitReason::SourceBytes => LimitAxis::SourceBytes,
            LimitReason::WireBytes => LimitAxis::WireBytes,
            LimitReason::DirectoryEntries => LimitAxis::DirectoryEntries,
            LimitReason::ProtocolInput => LimitAxis::ProtocolInput,
        }),
        Failure::Allocation => StorageFailure::Internal,
        Failure::InvalidRequest | Failure::Remote | Failure::Protocol | Failure::Checksum => {
            StorageFailure::Protocol
        }
    }
}
