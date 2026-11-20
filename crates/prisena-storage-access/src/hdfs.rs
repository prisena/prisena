//! Stock SIMPLE HDFS through one Host Storage Session.

#[cfg(test)]
#[path = "hdfs_tests.rs"]
mod tests;

use std::{
    ffi::OsString,
    sync::{Arc, Mutex},
};

use prisena_hdfs_contract::{HdfsAbsolutePath, HdfsConnectionConfigV2};
use prisena_hdfs_nn::{
    ByteReservation, Failure, LocatedFile, NameNodeClient, Operation, OperationScope,
    ProtocolBudget, ProtocolBytes, ServerDefaults,
};

use crate::{
    AuthenticationMethod, Backend, BackendFuture, ByteAllowance, DirectoryBatch, EntryKind,
    EntryObservation, EntryStat, IoContext, LimitAxis, ListContinuation, ListRequest,
    NegotiatedProtection, Protection, ReadRangeRequest, RemoteLocator, RevisionWitness, StatKind,
    StatRequest, StorageFailure, UnsupportedSource, lock,
};

/// Construct with the admitted Connection Revision's validated configuration.
pub struct HdfsBackend {
    namenode: NameNodeClient,
}

impl HdfsBackend {
    pub fn new(configuration: &HdfsConnectionConfigV2) -> Result<Self, StorageFailure> {
        Ok(Self {
            namenode: NameNodeClient::for_storage_session(configuration)
                .map_err(storage_failure)?,
        })
    }

    async fn list_directory(
        &self,
        request: ListRequest,
        io: IoContext,
    ) -> Result<DirectoryBatch, StorageFailure> {
        let path = absolute_path(&request.directory)?;
        {
            let mut directory = lock(&io.hdfs_state().directory);
            if directory.as_ref().is_some_and(|previous| previous != &path) {
                return Err(StorageFailure::PermissionDenied);
            }
            directory.get_or_insert_with(|| path.clone());
        }
        let after = request
            .continuation
            .as_ref()
            .map(|cursor| std::str::from_utf8(cursor.cursor()))
            .transpose()
            .map_err(|_| StorageFailure::Protocol)?;
        let mut operation = protocol_operation(&io);
        let listing = self
            .namenode
            .get_listing(&mut operation, &path, after)
            .await
            .map_err(storage_failure)?;
        let limit = request.max_entries as usize;
        let more = listing.entries.len() > limit || listing.remaining_entries > 0;
        let mut entries = listing.entries;
        entries.truncate(limit);
        let continuation = if more {
            let last = entries.last().ok_or(StorageFailure::Protocol)?;
            Some(ListContinuation::for_request(
                &request,
                last.name.as_bytes().into(),
            )?)
        } else {
            None
        };
        io.observe_protection(simple_protection(false));
        Ok(DirectoryBatch {
            entries: entries
                .into_iter()
                .map(|entry| EntryObservation {
                    kind: entry_kind(entry.kind),
                    name: OsString::from(entry.name),
                })
                .collect(),
            continuation,
        })
    }

    async fn observe(
        &self,
        request: StatRequest,
        io: IoContext,
    ) -> Result<EntryStat, StorageFailure> {
        let path = absolute_path(&request.locator)?;
        let mut operation = protocol_operation(&io);
        let value = match request.kind {
            StatKind::Entry => {
                let entry = self
                    .namenode
                    .get_file_info(&mut operation, &path)
                    .await
                    .map_err(storage_failure)?;
                EntryStat {
                    kind: entry_kind(entry.kind),
                    witness: None,
                }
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
                let witness = if retained.is_none() && io.can_read_source() {
                    let original = self.prepare_file(path, &mut operation).await?;
                    let witness = original.witness.clone();
                    *retained = Some(Arc::new(original));
                    witness
                } else {
                    // Each explicit observation after the first checks the
                    // current closed-file identity without replacing its read source.
                    let current = self
                        .namenode
                        .get_located_file_info(&mut operation, &path, false)
                        .await
                        .map_err(storage_failure)?;
                    RevisionWitness::Hdfs(HdfsFileWitness::from_file(&current)?)
                };
                EntryStat {
                    kind: EntryKind::File,
                    witness: Some(witness),
                }
            }
        };
        io.observe_protection(simple_protection(false));
        Ok(value)
    }

    async fn prepare_file(
        &self,
        path: HdfsAbsolutePath,
        operation: &mut Operation,
    ) -> Result<ReadSource, StorageFailure> {
        let file = self
            .namenode
            .get_located_file_info(operation, &path, true)
            .await
            .map_err(storage_failure)?;
        let defaults = self
            .namenode
            .get_server_defaults(operation)
            .await
            .map_err(storage_failure)?;
        let witness = RevisionWitness::Hdfs(HdfsFileWitness::from_file(&file)?);
        Ok(ReadSource {
            path,
            witness,
            file,
            defaults,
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
        let mut operation = protocol_operation(&io);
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
                let original = self.prepare_file(path, &mut operation).await?;
                if original.witness != request.file.witness {
                    return Err(StorageFailure::SourceChanged);
                }
                let original = Arc::new(original);
                *retained = Some(Arc::clone(&original));
                original
            }
        };
        let bytes = prisena_hdfs_dn::read_range(
            &mut operation,
            &original.defaults,
            &original.file,
            request.offset,
            request.length as usize,
        )
        .await
        .map_err(storage_failure)?;
        io.observe_protection(simple_protection(true));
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

    fn drain(&self) {
        self.namenode.drain();
    }
}

#[derive(Default)]
pub(crate) struct OperationState {
    protocol: OperationScope,
    directory: Mutex<Option<HdfsAbsolutePath>>,
    file: tokio::sync::Mutex<Option<Arc<ReadSource>>>,
}

struct ReadSource {
    path: HdfsAbsolutePath,
    witness: RevisionWitness,
    file: LocatedFile,
    defaults: ServerDefaults,
}

fn absolute_path(locator: &RemoteLocator) -> Result<HdfsAbsolutePath, StorageFailure> {
    let relative = locator
        .path()
        .to_str()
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

fn simple_protection(data_node_read: bool) -> NegotiatedProtection {
    NegotiatedProtection {
        authentication: AuthenticationMethod::Simple,
        service_principal: None,
        ticket_encryption_type: None,
        name_node: Protection::None,
        data_node: data_node_read.then_some(Protection::None),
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

fn protocol_operation(io: &IoContext) -> Operation {
    Operation::for_storage(io.hdfs_state().protocol.clone(), io.deadline(), io.clone())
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
            _ => LimitReason::ProtocolInput,
        }),
        _ => Failure::Protocol,
    }
}

fn storage_failure(error: Failure) -> StorageFailure {
    use prisena_hdfs_nn::{LimitReason, UnsupportedSource as HdfsUnsupported};
    match error {
        Failure::Canceled => StorageFailure::Canceled,
        Failure::Deadline => StorageFailure::Deadline,
        Failure::Connect | Failure::Io | Failure::Eof | Failure::ReplicaUnavailable => {
            StorageFailure::EndpointUnavailable
        }
        Failure::PermissionDenied => StorageFailure::PermissionDenied,
        Failure::AuthenticationMethod => StorageFailure::Unauthorized {
            method_mismatch: true,
        },
        Failure::AccessToken => StorageFailure::Unauthorized {
            method_mismatch: false,
        },
        Failure::NotFound => StorageFailure::NotFound,
        Failure::UnsupportedSource(family) => StorageFailure::UnsupportedSource(match family {
            HdfsUnsupported::ErasureCoded => UnsupportedSource::ErasureCoded,
            HdfsUnsupported::EncryptionZone => UnsupportedSource::EncryptionZone,
            HdfsUnsupported::Symlink => UnsupportedSource::Symlink,
            HdfsUnsupported::UnderConstruction => UnsupportedSource::UnderConstruction,
        }),
        Failure::ProtectionInsufficient => {
            StorageFailure::ProtectionInsufficient(simple_protection(false))
        }
        Failure::Limit(axis) => StorageFailure::Limit(match axis {
            LimitReason::LogicalRequests => LimitAxis::LogicalRequests,
            LimitReason::PhysicalAttempts => LimitAxis::PhysicalAttempts,
            LimitReason::SourceBytes => LimitAxis::SourceBytes,
            LimitReason::WireBytes => LimitAxis::WireBytes,
            LimitReason::ProtocolInput => LimitAxis::ProtocolInput,
        }),
        Failure::Allocation => StorageFailure::Internal,
        Failure::InvalidRequest
        | Failure::UnsupportedConfiguration
        | Failure::UnsupportedDataProtection
        | Failure::Remote
        | Failure::Protocol
        | Failure::Checksum => StorageFailure::Protocol,
    }
}
