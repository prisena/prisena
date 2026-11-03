//! Independent original native settlement subscription. No source, Job, Task,
//! runtime or allocation-loan back-reference is held. Channel loss leaves the
//! Host's original debts Unknown; only exact release events or actual epoch
//! reap may settle them.
use crate::hdfs_execution::{HdfsExecutionError, ImportedSettlementControl};
use crate::source_metadata::SourceInfo;
use prisena_format_plugin_contract::grpc_wire::{
    JobEvent, OpenImportWorkRetiredEvent, ReaderAliasesReleasedEvent, ReaderWorkRetiredEvent,
    SourceReleased, job_event,
};
use prisena_format_plugin_contract::reader_import_retired::{
    IMPORT_WORK_RETIRED_BYTES, OpenImportWorkRetired,
};
use prisena_format_plugin_contract::reader_partition::{
    ALIAS_RELEASE_BYTES, FormatPartitionGrant, ReaderAliasesReleased, ReaderWorkRetired,
    WORK_RETIRED_BYTES,
};
use sha2::{Digest, Sha256};
use std::alloc::Layout;
use std::sync::{Arc, Mutex};

const ID_BYTES: usize = 128;
#[derive(Clone, Copy)]
struct Id {
    bytes: [u8; ID_BYTES],
    len: usize,
}
impl Id {
    fn new(value: &str) -> Result<Self, HdfsExecutionError> {
        if !prisena_format_plugin_contract::grpc::valid_wire_id(value, ID_BYTES) {
            return Err(HdfsExecutionError::Authority);
        }
        let mut bytes = [0; ID_BYTES];
        bytes[..value.len()].copy_from_slice(value.as_bytes());
        Ok(Self {
            bytes,
            len: value.len(),
        })
    }
    fn get(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).expect("admitted native ID")
    }
}
#[derive(Default)]
struct State {
    partition: Option<FormatPartitionGrant>,
    source_released: bool,
    source_sent: bool,
    work: Option<[u8; WORK_RETIRED_BYTES]>,
    import_work: Option<[u8; IMPORT_WORK_RETIRED_BYTES]>,
    work_sent: bool,
    aliases: Option<[u8; ALIAS_RELEASE_BYTES]>,
    aliases_sent: bool,
    fault: bool,
}
pub(crate) struct ReaderRetirement {
    channel: u64,
    job: Id,
    epoch: Id,
    source: Id,
    source_readiness: [u8; 32],
    release_nonce: [u8; 32],
    pregrant_nonce: [u8; 32],
    state: Mutex<State>,
    changed: Arc<tokio::sync::Notify>,
    // Moved once out of the SAME original pregrant, never refunded/reserved
    // again, and never a loan pointing back into the account being observed.
    _control: ImportedSettlementControl,
}
impl ReaderRetirement {
    pub(crate) fn layout() -> Result<Layout, HdfsExecutionError> {
        let bytes = size_of::<Self>()
            .checked_add(2 * size_of::<usize>() + 71)
            .ok_or(HdfsExecutionError::Capacity)?;
        Layout::from_size_align(bytes, align_of::<Self>()).map_err(|_| HdfsExecutionError::Capacity)
    }
    pub(crate) fn new(
        channel: u64,
        job: &str,
        info: &SourceInfo,
        changed: Arc<tokio::sync::Notify>,
        control: ImportedSettlementControl,
    ) -> Result<Self, HdfsExecutionError> {
        Ok(Self {
            channel,
            job: Id::new(job)?,
            epoch: Id::new(&info.worker_epoch)?,
            source: Id::new(&info.source_reference)?,
            source_readiness: info.source_readiness,
            release_nonce: info.release_nonce,
            pregrant_nonce: info.pregrant_nonce,
            state: Mutex::new(State::default()),
            changed,
            _control: control,
        })
    }
    fn update(
        &self,
        f: impl FnOnce(&mut State) -> Result<(), HdfsExecutionError>,
    ) -> Result<(), HdfsExecutionError> {
        let result = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| HdfsExecutionError::Invariant)?;
            if state.fault {
                return Err(HdfsExecutionError::Invariant);
            }
            let result = f(&mut state);
            if result.is_err() {
                state.fault = true;
            }
            result
        };
        self.changed.notify_waiters();
        result
    }
    pub(crate) fn partition(
        &self,
        partition: FormatPartitionGrant,
    ) -> Result<(), HdfsExecutionError> {
        self.update(|state| {
            if state.partition.is_some() || state.work_sent || state.import_work.is_some() {
                return Err(HdfsExecutionError::Invariant);
            }
            state.partition = Some(partition);
            Ok(())
        })
    }
    fn nonce(&self, kind: &[u8], original: &FormatPartitionGrant) -> [u8; 32] {
        let mut digest = Sha256::new();
        digest.update(kind);
        digest.update(self.pregrant_nonce);
        digest.update(self.job.get().as_bytes());
        digest.update(original.partition_nonce);
        digest.finalize().into()
    }
    pub(crate) fn work_retired(&self) -> Result<(), HdfsExecutionError> {
        self.update(|state| {
            if state.work_sent || state.work.is_some() || state.import_work.is_some() {
                return Err(HdfsExecutionError::Invariant);
            }
            if let Some(original) = state.partition {
                let retired = ReaderWorkRetired {
                    correlation: original.source.correlation,
                    partition_nonce: original.partition_nonce,
                    partition_digest: original
                        .digest()
                        .map_err(|_| HdfsExecutionError::Invariant)?,
                    work_nonce: self.nonce(b"prisena-reader-work-retired-v1\0", &original),
                };
                let mut frame = [0; WORK_RETIRED_BYTES];
                retired
                    .encode(&mut frame, &original)
                    .map_err(|_| HdfsExecutionError::Invariant)?;
                state.work = Some(frame);
            } else {
                let retired = OpenImportWorkRetired {
                    job: self.job.get(),
                    worker_epoch: self.epoch.get(),
                    source_reference: self.source.get(),
                    pregrant_nonce: self.pregrant_nonce,
                };
                let mut frame = [0; IMPORT_WORK_RETIRED_BYTES];
                retired
                    .encode(&mut frame)
                    .map_err(|_| HdfsExecutionError::Invariant)?;
                state.import_work = Some(frame);
                state.aliases_sent = true;
            }
            Ok(())
        })
    }
    pub(crate) fn aliases_retired(&self) -> Result<(), HdfsExecutionError> {
        self.update(|state| {
            let Some(original) = state.partition else {
                return Ok(());
            };
            if state.aliases_sent || state.aliases.is_some() {
                return Ok(());
            }
            let released = ReaderAliasesReleased {
                correlation: original.source.correlation,
                partition_nonce: original.partition_nonce,
                partition_digest: original
                    .digest()
                    .map_err(|_| HdfsExecutionError::Invariant)?,
                release_nonce: self.nonce(b"prisena-reader-aliases-retired-v1\0", &original),
            };
            let mut frame = [0; ALIAS_RELEASE_BYTES];
            released
                .encode(&mut frame, &original)
                .map_err(|_| HdfsExecutionError::Invariant)?;
            state.aliases = Some(frame);
            Ok(())
        })
    }
    /// Called after actual account Arc/control/identity backing destruction,
    /// independently of Job ACK and without a strong source/account reference.
    pub(crate) fn source_retired(&self) {
        let _ = self.update(|state| {
            state.source_released = true;
            Ok(())
        });
    }
    pub(crate) fn take_event(&self, channel: u64) -> Result<Option<JobEvent>, HdfsExecutionError> {
        if self.channel != channel {
            return Ok(None);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?;
        if state.fault {
            return Err(HdfsExecutionError::Invariant);
        }
        let event = if let Some(frame) = state.work.take() {
            state.work_sent = true;
            Some(job_event::Event::ReaderWorkRetired(
                ReaderWorkRetiredEvent {
                    retirement_frame: frame.to_vec(),
                },
            ))
        } else if let Some(frame) = state.import_work.take() {
            state.work_sent = true;
            Some(job_event::Event::OpenImportWorkRetired(
                OpenImportWorkRetiredEvent {
                    retirement_frame: frame.to_vec(),
                },
            ))
        } else if let Some(frame) = state.aliases.take() {
            state.aliases_sent = true;
            Some(job_event::Event::ReaderAliasesReleased(
                ReaderAliasesReleasedEvent {
                    release_frame: frame.to_vec(),
                },
            ))
        } else if state.source_released && !state.source_sent {
            state.source_sent = true;
            Some(job_event::Event::SourceReleased(SourceReleased {
                source_reference: Some(self.source.get().to_owned()),
                worker_epoch: Some(self.epoch.get().to_owned()),
                source_readiness: self.source_readiness.to_vec(),
                release_nonce: self.release_nonce.to_vec(),
            }))
        } else {
            None
        };
        Ok(event.map(|event| JobEvent { event: Some(event) }))
    }
    pub(crate) fn settled(&self) -> bool {
        self.state.lock().is_ok_and(|state| {
            !state.fault && state.source_sent && state.work_sent && state.aliases_sent
        })
    }
}
