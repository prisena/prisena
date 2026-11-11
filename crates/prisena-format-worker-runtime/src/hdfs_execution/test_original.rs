//! Opt-in cross-crate component fixture. These are the existing unit-test
//! profile/source facts, admitted by the REAL Reading constructor and normal
//! state transitions. They never qualify a source/caller/Reader, flip a mode,
//! enable a production Some profile or change a resource amount.
use super::*;
use prisena_format_plugin_contract::{hdfs_reader::Correlation, reader_range::FrozenSource};
use std::cell::Cell;
type BeforeCreditObserver = fn(usize, usize);
thread_local! {static BEFORE_CREDIT:Cell<Option<BeforeCreditObserver>>=const{Cell::new(None)};}
pub(crate) fn before_value_credit(original: usize, bytes: usize) {
    if let Some(observer) = BEFORE_CREDIT.with(Cell::get) {
        observer(original, bytes);
    }
}
pub struct NativeHdfsReadingTestOriginal {
    owner: HdfsExecutionOwner,
    handle: HdfsExecutionHandle,
    changed: Arc<tokio::sync::Notify>,
    native_custody: Option<InitialCancellationCustody>,
}
impl NativeHdfsReadingTestOriginal {
    pub fn new(job: &str, window: &str) -> Result<Self, HdfsExecutionError> {
        Self::import_source(job, window, profile(), None, false)
    }
    /// Explicit SDK consuming-store component family, entirely derived BEFORE
    /// import from both actual typed factory source getters plus the actual
    /// SDK model/Arc/Node/index and constructor working getters. These are test
    /// quantities, never a production profile/caller/Source qualification.
    pub fn for_sdk_session_consuming_source(
        job: &str,
        window: &str,
        bases: [crate::NativeHdfsBaseSourceLayouts; 2],
        owned: [Layout; 4],
        constructor_working: Layout,
    ) -> Result<Self, HdfsExecutionError> {
        let (selected, format) = Self::sdk_source_profile(bases, owned, constructor_working)?;
        Self::import_source(job, window, selected, Some(format), false)
    }
    fn sdk_source_profile(
        bases: [crate::NativeHdfsBaseSourceLayouts; 2],
        owned: [Layout; 4],
        constructor_working: Layout,
    ) -> Result<(HdfsOpenResourceProfile, usize), HdfsExecutionError> {
        let mut selected = profile();
        let base_bytes = bases
            .iter()
            .try_fold(0usize, |sum, part| sum.checked_add(part.retained.size()))
            .ok_or(HdfsExecutionError::Capacity)?;
        let retained = owned
            .iter()
            .try_fold(base_bytes, |sum, part| sum.checked_add(part.size()))
            .ok_or(HdfsExecutionError::Capacity)?;
        let base_work = bases
            .iter()
            .map(|part| part.constructor_working.size())
            .max()
            .ok_or(HdfsExecutionError::Capacity)?;
        let work = base_work.max(constructor_working.size());
        // Keep the old leaf profile untouched. This separately named family
        // prices simultaneous persistent roots/values AND the largest actual
        // sequential constructor overlap; its ticket passes the normal caps.
        selected.planning_bytes = work;
        selected.working_bytes = work;
        selected.output_ipc_bytes = base_bytes;
        let format = selected
            .control_bytes
            .checked_add(retained)
            .and_then(|n| n.checked_add(work.checked_mul(2)?))
            .ok_or(HdfsExecutionError::Capacity)?;
        let mut digest = sha2::Sha256::new();
        use sha2::Digest;
        digest.update(b"sdk-consuming-session-physical-source-v1");
        for part in bases
            .iter()
            .flat_map(|part| [part.retained, part.constructor_working])
            .chain(owned)
            .chain([constructor_working])
        {
            digest.update(part.size().to_le_bytes());
            digest.update(part.align().to_le_bytes());
        }
        selected.execution_profile_digest = digest.finalize().into();
        selected.validate()?;
        Ok((selected, format))
    }
    fn import_source(
        job: &str,
        window: &str,
        selected: HdfsOpenResourceProfile,
        format: Option<usize>,
        native: bool,
    ) -> Result<Self, HdfsExecutionError> {
        let mut source = info();
        source.window = window.to_owned();
        let (owner, native_custody) = if native {
            let (owner, custody) = HdfsExecutionOwner::import_native_prejob_original(
                selected,
                &source,
                CancellationToken::new(),
                CancellationToken::new(),
            )?;
            (owner, Some(custody))
        } else {
            (
                HdfsExecutionOwner::import_prejob_original_open(
                    selected,
                    &source,
                    CancellationToken::new(),
                    CancellationToken::new(),
                )?,
                None,
            )
        };
        owner.bind_actual_job(job)?;
        let changed = Arc::new(tokio::sync::Notify::new());
        owner.prepare_retirements(1, &source, &changed)?;
        let handle = owner.begin_import()?;
        owner.witness_ready()?;
        let mut grant = partition(&source, [12; 32], job);
        if let Some(format) = format {
            grant.format_bytes = u64::try_from(format).map_err(|_| HdfsExecutionError::Capacity)?;
            grant.ipc_live_bytes = grant
                .quarantine_bytes
                .checked_add(selected.control_ipc_bytes as u64)
                .and_then(|n| n.checked_add(selected.output_ipc_bytes as u64))
                .ok_or(HdfsExecutionError::Capacity)?;
        }
        owner.import_partition(grant, &[12; 32], 8)?;
        owner.descriptor_ready()?;
        Ok(Self {
            owner,
            handle,
            changed,
            native_custody,
        })
    }
    /// Ordinary test callback source only. The real Task Join is observed here
    /// before setting the production original's actual producer-join marker.
    /// This is not native Task billing, application admission or Source8 proof.
    pub async fn run_native_sdk_component<T, F>(
        job: &str,
        window: &str,
        bases: [crate::NativeHdfsBaseSourceLayouts; 2],
        owned: [Layout; 4],
        working: Layout,
        callback: F,
    ) -> Result<(Self, T), HdfsExecutionError>
    where
        T: Send + 'static,
        F: FnOnce(&Self) -> T + Send + 'static,
    {
        let (selected, format) = Self::sdk_source_profile(bases, owned, working)?;
        let job = job.to_owned();
        let window = window.to_owned();
        let (original, value) = tokio::task::spawn_blocking(move || {
            let original = Self::import_source(&job, &window, selected, Some(format), true)?;
            let value = callback(&original);
            Ok::<_, HdfsExecutionError>((original, value))
        })
        .await
        .map_err(|_| HdfsExecutionError::Invariant)??;
        original.owner.close_after_actual_join()?;
        original.owner.producer_joined()?;
        Ok((original, value))
    }
    pub fn complete_through_range_component(
        &self,
    ) -> Result<crate::source_range::HdfsCompletionFence, HdfsExecutionError> {
        range_component::complete(&self.owner, &self.handle)
    }
    pub fn range_component_working_layout() -> Result<Layout, HdfsExecutionError> {
        range_component::working_layout()
    }
    pub fn joined_publication_valid(
        &self,
        fence: &crate::source_range::HdfsCompletionFence,
    ) -> bool {
        self.handle.validate_joined_completion_fence(fence).is_ok()
    }
    pub fn native_control_live(&self) -> bool {
        self.handle.native_control_current().is_ok()
    }
    pub fn retire_native_control(&mut self) -> bool {
        self.native_custody
            .as_mut()
            .is_none_or(|custody| custody.try_retire())
    }
    pub fn changed_signal(&self) -> Arc<tokio::sync::Notify> {
        self.changed.clone()
    }
    pub fn handle(&self) -> HdfsExecutionHandle {
        self.handle.clone()
    }
    pub fn original_identity(&self) -> usize {
        self.handle.original_identity()
    }
    pub fn set_value_credit_observer(observer: Option<fn(usize, usize)>) {
        BEFORE_CREDIT.with(|slot| slot.set(observer));
    }
    /// The fixture itself promises no producer Join/SourceEnd. Only existing
    /// aliases are canceled here; component callers assert their own domain.
    pub fn stop(&self) {
        self.owner.burn();
    }
}
fn info() -> SourceInfo {
    SourceInfo {
        source_reference: "source-original".into(),
        connection_revision: "opaque-revision".into(),
        connection_id: "connection-original".into(),
        credential_binding_id: "binding-original".into(),
        source_correlation_epoch: 29,
        window: "window-original".into(),
        worker_epoch: "epoch-original".into(),
        metadata_bytes: 256,
        witness_fingerprint: [1; 32],
        source_readiness: [2; 32],
        release_nonce: [3; 32],
        initial_pregrant_nonce: [4; 32],
        pregrant_nonce: [4; 32],
        operation_deadline_ns: crate::source_range::monotonic_ns().unwrap() + 10_000_000_000,
        metadata_profile_digest: [5; 32],
        witness_predebited_bytes: 32 * 1024,
        open_control_predebited_bytes: 32 * 1024,
        bootstrap_values_predebited_bytes: 32 * 1024,
        bootstrap_ipc_predebited_bytes: 16 * 1024,
        display_name: "file.parquet".into(),
        display_path: "/fixture/file.parquet".into(),
    }
}
fn profile() -> HdfsOpenResourceProfile {
    HdfsOpenResourceProfile {
        bootstrap:
            prisena_format_plugin_contract::reader_open_requirements::BootstrapRequirements {
                live_bytes: 32 * 1024,
                ipc_bytes: 16 * 1024,
            },
        metadata_profile_digest: [5; 32],
        execution_profile_digest: [6; 32],
        planning_bytes: 512,
        working_bytes: 512,
        quarantine_bytes: 512,
        control_bytes: 512,
        control_ipc_bytes: 512,
        output_ipc_bytes: 256,
    }
}
fn partition(info: &SourceInfo, readiness: [u8; 32], job: &str) -> FormatPartitionGrant {
    FormatPartitionGrant {
        source: FrozenSource {
            correlation: Correlation {
                launch_nonce: [7; 32],
                reader_epoch: [8; 32],
                format_worker_epoch: native_identity_fingerprint(
                    NativeIdentity::FormatWorkerEpoch,
                    &info.worker_epoch,
                )
                .unwrap(),
                format_worker_readiness: readiness,
                job: native_identity_fingerprint(NativeIdentity::Job, job).unwrap(),
                connection: native_identity_fingerprint(
                    NativeIdentity::Connection,
                    &info.connection_id,
                )
                .unwrap(),
                binding: native_identity_fingerprint(
                    NativeIdentity::CredentialBinding,
                    &info.credential_binding_id,
                )
                .unwrap(),
                source: native_identity_fingerprint(
                    NativeIdentity::RetainedSource,
                    &info.source_reference,
                )
                .unwrap(),
                source_readiness: info.source_readiness,
                witness_fingerprint: info.witness_fingerprint,
                credential_generation: [9; 32],
                funding_partition: [10; 32],
                connection_revision: info.source_correlation_epoch,
            },
            length: 8,
            operation_deadline_ns: info.operation_deadline_ns,
            generation_deadline_ns: info.operation_deadline_ns,
            remaining_range_requests: 4,
            remaining_ipc_stream_bytes: 8192,
        },
        partition_nonce: [11; 32],
        format_bytes: 4096,
        quarantine_bytes: 2048,
        ipc_live_bytes: 2048 + 512 + 256,
        owned_tasks: 1,
        queued_operations: 1,
    }
}

#[cfg(test)]
#[test]
fn reader_partition_preserves_original_operation_and_shorter_generation_deadlines() {
    use prisena_format_plugin_contract::{
        hdfs_reader::{Bootstrap, BootstrapSpec, Budget, Endpoint, EndpointRole, Operation},
        hdfs_reader_source::{
            DnShare, Grant, LegacyNnShare, LegacyNnShares, RpcShare, TransportShares,
        },
        reader_partition::PARTITION_GRANT_BYTES,
        reader_range,
    };

    let now = crate::source_range::monotonic_ns().unwrap();
    let mut source = info();
    source.operation_deadline_ns = now + 60_000_000_000;
    let generation = now + 15_000_000_000;
    let job = "job-original";
    let readiness = [12; 32];
    let (owner, _custody) = HdfsExecutionOwner::import_native_prejob_original(
        profile(),
        &source,
        CancellationToken::new(),
        CancellationToken::new(),
    )
    .unwrap();
    owner.bind_actual_job(job).unwrap();
    let changed = Arc::new(tokio::sync::Notify::new());
    owner.prepare_retirements(1, &source, &changed).unwrap();
    let _handle = owner.begin_import().unwrap();
    owner.witness_ready().unwrap();

    let mut partition = partition(&source, readiness, job);
    let correlation = partition.source.correlation;
    let budget = Budget {
        operation: Operation::Open,
        live_bytes: 4096,
        kerberos_bytes: 2048,
        decoded_dn_bytes: 0,
        socket_stream_bytes: 2048,
        final_control_stream_bytes: 1024,
        ipc_live_bytes: 2048,
        logical_calls_and_segments: 2,
        physical_attempts: 2,
        namenode_channels: 1,
        datanode_attempts: 0,
        queued_operations: 1,
        owned_tasks: 1,
        final_control_calls: 1,
        final_control_attempts: 1,
    };
    let spec = BootstrapSpec {
        correlation,
        operation_deadline_ns: source.operation_deadline_ns,
        generation_deadline_ns: generation,
        budget,
        endpoints: &[Endpoint {
            role: EndpointRole::NameNode,
            ordinal: 0,
            address: ([127, 0, 0, 1], 8020).into(),
            service_binding: [13; 32],
        }],
    };
    let mut bootstrap_bytes =
        [0; prisena_format_plugin_contract::hdfs_reader::MAX_BOOTSTRAP_FRAME_BYTES];
    let bootstrap = Bootstrap::decode(spec.encode(&mut bootstrap_bytes).unwrap(), now).unwrap();
    let rpc = RpcShare {
        calls: 1,
        attempts: 1,
        stream_bytes: 1024,
    };
    let legacy = LegacyNnShare {
        connections: 1,
        calls: 1,
        stream_bytes: 1024,
        logical_bytes: 1024,
    };
    let grant = Grant {
        correlation,
        bootstrap_digest: bootstrap.digest(),
        supply_nonce: [14; 32],
        local_deadline_ns: generation,
        minimum_issuer_endtime: 200,
        predebited: budget,
        transport: TransportShares {
            namenode: rpc,
            datanode: DnShare {
                segments: 0,
                attempts: 0,
                decoded_bytes: 0,
                stream_bytes: 0,
            },
            final_control: rpc,
        },
        source_bytes: 16,
        capsule_bytes: 4,
        range_requests: partition.source.remaining_range_requests,
        ipc_stream_bytes: partition.source.remaining_ipc_stream_bytes,
        legacy_namenode: LegacyNnShares {
            payload: legacy,
            final_control: legacy,
        },
        layout_profile_digest: [15; 32],
    };
    grant.validate(&bootstrap, now, 100).unwrap();
    let length = partition.source.length;
    partition.source = grant.frozen_source(length, &bootstrap);
    let mut frame = [0; PARTITION_GRANT_BYTES];
    partition.encode(&mut frame).unwrap();
    let supplied = FormatPartitionGrant::decode(&frame, now).unwrap();
    owner
        .import_partition(supplied, &readiness, length)
        .expect("actual Worker partition must accept the Grant-derived original");
    owner.descriptor_ready().unwrap();

    assert_eq!(
        supplied.source.operation_deadline_ns,
        source.operation_deadline_ns
    );
    assert_eq!(supplied.source.generation_deadline_ns, generation);
    assert_eq!(supplied.source.validate(generation - 1), Ok(()));
    assert_eq!(
        supplied.source.validate(generation),
        Err(reader_range::Error::Deadline)
    );

    let local = generation - 1_000_000_000;
    let earlier = Grant {
        local_deadline_ns: local,
        ..grant
    };
    earlier.validate(&bootstrap, now, 100).unwrap();
    let frozen = earlier.frozen_source(length, &bootstrap);
    assert_eq!(frozen.operation_deadline_ns, source.operation_deadline_ns);
    assert_eq!(frozen.deadline_ns(), local);
    assert_eq!(frozen.validate(local), Err(reader_range::Error::Deadline));
}

#[path = "test_original/range_component.rs"]
mod range_component;
