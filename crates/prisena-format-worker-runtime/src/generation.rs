//! Worker-owned create-only generation publication.
//!
//! The host delegates one parent directory, as the descriptor it opened, and
//! a child name (ADR-0166). The Worker keeps all writes below a hidden,
//! mode-0700 sibling it creates relative to that descriptor, hands writers
//! the staging directory rather than a path, and publishes with one
//! no-replace rename after cancellation has lost the publication claim.
//! Nothing here opens, stats or resolves a path.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs::File,
    io,
    os::unix::{
        ffi::OsStringExt,
        fs::{MetadataExt, PermissionsExt},
    },
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};

use prisena_format_plugin_contract::{
    GENERATION_RESULT_ENVELOPE_SCHEMA_V1, GeneratedOutputV1, GenerationContractErrorCodeV1,
    GenerationOutputDispositionV1, GenerationResultEnvelopeV1, GenerationWorkerBindingV1,
    InspectionTargetKindV1, InspectionTargetShapeV1, MAX_GENERATED_OUTPUTS,
    MAX_GENERATION_RESULT_ENVELOPE_BYTES, grpc::valid_wire_id, grpc_wire::DelegatedOutputAuthority,
    valid_format_identifier, valid_generation_child_name_v1, valid_generation_relative_path_v1,
    validate_generation_result_envelope_v1,
};
use rustix::fs::{AtFlags, FileType, Mode, OFlags, RenameFlags};
use rustix::io::Errno;
use sha2::{Digest, Sha256};

use crate::sandbox::SandboxExtension;
use crate::{AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext};

const PUBLICATION_OPEN: u8 = 0;
const PUBLICATION_FENCED: u8 = 1;
const PUBLICATION_CLAIMED: u8 = 2;
const PUBLICATION_PUBLISHED: u8 = 3;
const MAX_CLEANUP_DEPTH: usize = 64;
const MAX_CLEANUP_ENTRIES: usize = 200_000;

#[derive(Clone, Debug)]
pub struct AdapterOutputAuthority {
    pub authority_id: String,
    pub owner_window_id: String,
    pub generation_id: String,
    pub worker_group_id: String,
    pub process_epoch: String,
    pub function_id: String,
    pub operation_key: String,
    /// The parent the Host selected, for display only.
    pub canonical_parent: PathBuf,
    pub parent_device: u64,
    pub parent_inode: u64,
    pub child_name: String,
    /// The parent directory the Host opened and delivered: every create,
    /// check and rename of this grant is relative to it.
    parent: Arc<File>,
    /// In a confined Worker, the sandbox extension that lets this grant
    /// write beneath the parent, held for as long as the grant is
    /// (ADR-0167).
    _extension: Option<Arc<SandboxExtension>>,
}

impl AdapterOutputAuthority {
    /// Decode a grant whose delivered parent directory is `parent`, written
    /// under `extension` when the Worker is confined.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn decode(
        wire: DelegatedOutputAuthority,
        parent: File,
        extension: Option<SandboxExtension>,
        owner_window_id: &str,
        generation_id: &str,
        worker_group_id: &str,
        process_epoch: &str,
        function_id: &str,
        operation_key: &str,
    ) -> Result<Self, AdapterFailure> {
        if wire.canonical_parent.is_empty()
            || wire.canonical_parent.len() > prisena_format_plugin_contract::MAX_SOURCE_PATH_BYTES
            || wire.canonical_parent.contains(&0)
        {
            return Err(invalid("outputParent"));
        }
        let canonical_parent = PathBuf::from(OsString::from_vec(wire.canonical_parent));
        if !canonical_parent.is_absolute() {
            return Err(invalid("outputParent"));
        }
        let authority = Self {
            authority_id: required_id(wire.authority_id, "outputAuthority")?,
            owner_window_id: required_id(wire.owner_window_id, "outputOwner")?,
            generation_id: required_id(wire.generation_id, "generation")?,
            worker_group_id: required_id(wire.worker_group_id, "workerGroup")?,
            process_epoch: required_id(wire.process_epoch, "workerEpoch")?,
            function_id: required_id(wire.function_id, "function")?,
            operation_key: required_id(wire.operation_key, "operation")?,
            canonical_parent,
            parent_device: wire.parent_device,
            parent_inode: wire.parent_inode,
            child_name: wire
                .child_name
                .filter(|value| valid_generation_child_name_v1(value))
                .ok_or_else(|| invalid("outputChild"))?,
            parent: Arc::new(parent),
            _extension: extension.map(Arc::new),
        };
        if authority.owner_window_id != owner_window_id
            || authority.generation_id != generation_id
            || authority.worker_group_id != worker_group_id
            || authority.process_epoch != process_epoch
            || authority.function_id != function_id
            || authority.operation_key != operation_key
            || authority.parent_inode == 0
        {
            return Err(AdapterFailure::new(
                "outputAuthorityMismatch",
                "outputAuthority",
            ));
        }
        authority.validate_parent()?;
        require_missing(&authority)?;
        Ok(authority)
    }

    /// The delivered parent is the directory the Host authorized. Where its
    /// path now leads does not matter: the grant writes into this object.
    fn validate_parent(&self) -> Result<(), AdapterFailure> {
        let metadata = self.parent.metadata().map_err(|error| {
            changed_destination().with_static_developer_detail(output_io_detail(error))
        })?;
        if !metadata.is_dir()
            || (metadata.dev(), metadata.ino()) != (self.parent_device, self.parent_inode)
        {
            return Err(changed_destination());
        }
        Ok(())
    }

    /// Where the Host will name the published child, for display only.
    pub fn published_path(&self) -> PathBuf {
        self.canonical_parent.join(&self.child_name)
    }
}

/// The staging directory one generation writes into, held open by the
/// Worker (ADR-0166). A writer creates every output relative to
/// [`Self::directory`] or through [`Self::create_file`], and reads one back
/// through [`Self::open_file`]; nothing names a path, and nothing follows a
/// link.
pub struct GenerationStaging<'a> {
    directory: &'a File,
}

impl GenerationStaging<'_> {
    /// The staging directory itself.
    pub fn directory(&self) -> &File {
        self.directory
    }

    /// Create the new file at `relative`, a generation-relative path, with
    /// any missing parent directories beneath the staging directory.
    pub fn create_file(&self, relative: &str) -> Result<File, AdapterFailure> {
        let (parents, name) = split_output_path(relative)?;
        let mut current: Option<File> = None;
        for component in parents {
            let next = {
                let base = current.as_ref().unwrap_or(self.directory);
                match rustix::fs::mkdirat(base, component, Mode::from_raw_mode(0o777)) {
                    Ok(()) | Err(Errno::EXIST) => {}
                    Err(error) => return Err(directory_failure(error)),
                }
                open_directory_at(base, component)?
            };
            current = Some(next);
        }
        let base = current.as_ref().unwrap_or(self.directory);
        rustix::fs::openat(
            base,
            name,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o666),
        )
        .map(File::from)
        .map_err(|error| {
            if error == Errno::EXIST {
                AdapterFailure::new("outputExists", "generationOutput")
            } else {
                directory_failure(error)
            }
        })
    }

    /// Open the regular file at `relative` beneath the staging directory for
    /// reading.
    pub fn open_file(&self, relative: &str) -> Result<File, AdapterFailure> {
        let (parent, name) = walk_to_parent(self.directory, relative)?;
        let file = File::from(
            rustix::fs::openat(
                parent.as_ref().unwrap_or(self.directory),
                name,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|error| missing_output(error))?,
        );
        if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
            return Err(AdapterFailure::new(
                "outputTypeMismatch",
                "generationOutput",
            ));
        }
        Ok(file)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenerationOutputIdentity {
    pub output_key: String,
    pub table: String,
    pub format: String,
    pub target_kind: InspectionTargetKindV1,
    pub target_shape: InspectionTargetShapeV1,
    pub relative_output_path: String,
    pub relative_open_path: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenerationPlan {
    pub outputs: Vec<GenerationOutputIdentity>,
}

impl GenerationPlan {
    pub fn validate(&self) -> Result<(), AdapterFailure> {
        if self.outputs.is_empty() || self.outputs.len() > MAX_GENERATED_OUTPUTS {
            return Err(invalid("generationPlan"));
        }
        let mut keys = BTreeSet::new();
        let mut pairs = BTreeSet::new();
        let mut output_paths = Vec::<&str>::new();
        for output in &self.outputs {
            if !valid_wire_id(&output.output_key, 128)
                || !valid_wire_id(&output.table, 128)
                || !valid_format_identifier(&output.format)
                || !keys.insert(output.output_key.as_str())
                || !pairs.insert((output.table.as_str(), output.format.as_str()))
                || !valid_generation_relative_path_v1(&output.relative_output_path)
                || !valid_generation_relative_path_v1(&output.relative_open_path)
                || !relative_path_contains(&output.relative_output_path, &output.relative_open_path)
                || output_paths.iter().any(|existing| {
                    relative_path_contains(existing, &output.relative_output_path)
                        || relative_path_contains(&output.relative_output_path, existing)
                })
            {
                return Err(invalid("generationPlan"));
            }
            output_paths.push(&output.relative_output_path);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenerationWrittenOutput {
    pub output_key: String,
    pub table: String,
    pub format: String,
    pub target_kind: InspectionTargetKindV1,
    pub target_shape: InspectionTargetShapeV1,
    pub row_count: u64,
    pub byte_count: u64,
    pub relative_output_path: String,
    pub relative_open_path: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenerationExecution {
    pub private_result: Vec<u8>,
    pub outputs: Vec<GenerationWrittenOutput>,
}

/// What writes one generation's outputs into its staging directory.
pub trait GenerationExecutor: Send + Sync {
    fn execute(
        &self,
        plan: &GenerationPlan,
        staging: &GenerationStaging<'_>,
        context: &JobExecutionContext,
    ) -> Result<GenerationExecution, AdapterFailure>;
}

impl<F> GenerationExecutor for F
where
    F: Fn(
            &GenerationPlan,
            &GenerationStaging<'_>,
            &JobExecutionContext,
        ) -> Result<GenerationExecution, AdapterFailure>
        + Send
        + Sync,
{
    fn execute(
        &self,
        plan: &GenerationPlan,
        staging: &GenerationStaging<'_>,
        context: &JobExecutionContext,
    ) -> Result<GenerationExecution, AdapterFailure> {
        self(plan, staging, context)
    }
}

#[derive(Debug)]
pub struct GenerationPublicationControl {
    state: AtomicU8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PublicationFenceOutcome {
    Installed,
    AlreadyFenced,
    PublicationWon,
    Invalid,
}

impl Default for GenerationPublicationControl {
    fn default() -> Self {
        Self {
            state: AtomicU8::new(PUBLICATION_OPEN),
        }
    }
}

impl GenerationPublicationControl {
    pub fn install_fence(&self) -> PublicationFenceOutcome {
        match self.state.compare_exchange(
            PUBLICATION_OPEN,
            PUBLICATION_FENCED,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => PublicationFenceOutcome::Installed,
            Err(PUBLICATION_FENCED) => PublicationFenceOutcome::AlreadyFenced,
            Err(PUBLICATION_CLAIMED) | Err(PUBLICATION_PUBLISHED) => {
                PublicationFenceOutcome::PublicationWon
            }
            Err(_) => PublicationFenceOutcome::Invalid,
        }
    }

    pub(crate) fn claim(&self) -> Result<(), AdapterFailure> {
        match self.state.compare_exchange(
            PUBLICATION_OPEN,
            PUBLICATION_CLAIMED,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => Ok(()),
            Err(PUBLICATION_FENCED) => Err(AdapterFailure::canceled()),
            Err(_) => Err(AdapterFailure::new(
                "publicationStateInvalid",
                "publication",
            )),
        }
    }

    pub(crate) fn mark_published(&self) -> Result<(), AdapterFailure> {
        self.state
            .compare_exchange(
                PUBLICATION_CLAIMED,
                PUBLICATION_PUBLISHED,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map(|_| ())
            .map_err(|_| AdapterFailure::new("publicationStateUnknown", "publication"))
    }

    pub(crate) fn mark_not_published(&self) -> Result<(), AdapterFailure> {
        self.state
            .compare_exchange(
                PUBLICATION_CLAIMED,
                PUBLICATION_FENCED,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map(|_| ())
            .map_err(|_| AdapterFailure::new("publicationStateUnknown", "publication"))
    }

    pub fn disposition(&self) -> GenerationOutputDispositionV1 {
        match self.state.load(Ordering::Acquire) {
            PUBLICATION_OPEN | PUBLICATION_FENCED => GenerationOutputDispositionV1::NotPublished,
            PUBLICATION_PUBLISHED => GenerationOutputDispositionV1::Published,
            _ => GenerationOutputDispositionV1::Unknown,
        }
    }
}

pub fn execute_generation_job(
    job: &AdapterJob,
    context: &JobExecutionContext,
    plan: GenerationPlan,
    executor: &dyn GenerationExecutor,
) -> Result<AdapterResult, AdapterFailure> {
    plan.validate()?;
    let authority = job
        .output_authority
        .as_ref()
        .ok_or_else(|| invalid("outputAuthority"))?;
    context.check_cancelled()?;
    let mut transaction = GenerationOutputTransaction::create(authority.clone())?;
    context.report_generation_progress("preparing", None, None, 0, 0, plan.outputs.len() as u32);

    let execution = match executor.execute(&plan, &transaction.staging(), context) {
        Ok(execution) => execution,
        Err(failure) => return Err(cleanup_after_failure(&transaction, failure)),
    };
    let accounting = execution
        .outputs
        .iter()
        .try_fold((0_u64, 0_u64), |(rows, bytes), output| {
            Ok((
                rows.checked_add(output.row_count)
                    .ok_or_else(|| invalid("generationRows"))?,
                bytes
                    .checked_add(output.byte_count)
                    .ok_or_else(|| invalid("generationBytes"))?,
            ))
        })
        .and_then(|(rows, bytes)| {
            u32::try_from(execution.outputs.len())
                .map(|completed| (rows, bytes, completed))
                .map_err(|_| invalid("generationOutputs"))
        });
    let (total_rows, total_bytes, completed_outputs) = match accounting {
        Ok(accounting) => accounting,
        Err(failure) => return Err(cleanup_after_failure(&transaction, failure)),
    };
    context.report_generation_progress(
        "verifying",
        None,
        None,
        total_rows,
        completed_outputs,
        plan.outputs.len() as u32,
    );
    if let Err(failure) = context.check_cancelled().and_then(|_| {
        validate_written_outputs(&plan, &transaction.staging_handle, &execution.outputs)
    }) {
        return Err(cleanup_after_failure(&transaction, failure));
    }
    if execution.private_result.len() as u64 > job.result_policy.payload_bytes {
        return Err(cleanup_after_failure(
            &transaction,
            AdapterFailure::new("resultTooLarge", "result"),
        ));
    }

    // Finish every fallible accounting step before the publication claim. Once
    // the no-replace rename wins, no later validation error may turn a
    // published directory into an apparently failed Job. That includes the
    // result envelope, which must also fit the snapshots that deliver it.
    let envelope = match validated_result_envelope(result_envelope(
        job,
        authority,
        total_rows,
        total_bytes,
        execution.outputs,
    )) {
        Ok(envelope) => envelope,
        Err(failure) => return Err(cleanup_after_failure(&transaction, failure)),
    };
    context.report_generation_progress(
        "publishing",
        None,
        None,
        total_rows,
        completed_outputs,
        plan.outputs.len() as u32,
    );
    let publication = match context.publication_control() {
        Ok(publication) => Arc::clone(publication),
        Err(failure) => return Err(cleanup_after_failure(&transaction, failure)),
    };
    if let Err(failure) = context.claim_generation_publication() {
        return Err(cleanup_after_failure(&transaction, failure));
    }
    if let Err(failure) = transaction.publish(&publication) {
        return Err(cleanup_after_failure(&transaction, failure));
    }
    Ok(AdapterResult {
        private_result: execution.private_result.into(),
        published_session_id: None,
        query_run: None,
        generation_result: Some(envelope),
    })
}

/// The envelope a generation that publishes `outputs` returns. It states the
/// publication it will report, and is built before the claim.
pub(crate) fn result_envelope(
    job: &AdapterJob,
    authority: &AdapterOutputAuthority,
    total_rows: u64,
    total_bytes: u64,
    outputs: Vec<GenerationWrittenOutput>,
) -> GenerationResultEnvelopeV1 {
    GenerationResultEnvelopeV1 {
        schema_version: GENERATION_RESULT_ENVELOPE_SCHEMA_V1.into(),
        generation_id: authority.generation_id.clone(),
        function_id: job.function_id.clone(),
        worker: GenerationWorkerBindingV1 {
            worker_group_id: job.worker_group_id.clone(),
            process_epoch: job.process_epoch.clone(),
            operation_key: job.operation_key.clone(),
        },
        output_authority_id: authority.authority_id.clone(),
        directory_name: authority.child_name.clone(),
        output_disposition: GenerationOutputDispositionV1::Published,
        job_policy_revision: job.policy_revision.clone(),
        job_policy: job.job_policy,
        admission_policy_revision: job.admission_policy_revision.clone(),
        total_rows,
        total_bytes,
        outputs: outputs
            .into_iter()
            .map(|output| GeneratedOutputV1 {
                output_key: output.output_key,
                table: output.table,
                format: output.format,
                target_kind: output.target_kind,
                target_shape: output.target_shape,
                row_count: output.row_count,
                byte_count: output.byte_count,
                relative_output_path: output.relative_output_path,
                relative_open_path: output.relative_open_path,
            })
            .collect(),
    }
}

/// `envelope` as the runtime accepts every result envelope: one that would
/// not fit the snapshots that deliver it is `resultTooLarge`. Its route is
/// the Job's by construction; the runtime still compares it with the Job's
/// record when the Job finishes.
fn validated_result_envelope(
    envelope: GenerationResultEnvelopeV1,
) -> Result<GenerationResultEnvelopeV1, AdapterFailure> {
    let encoded = serde_json::to_vec(&envelope).map_err(|error| {
        let explanation = match error.classify() {
            serde_json::error::Category::Io => {
                "The Generation result envelope could not be written"
            }
            _ => "The Generation result envelope could not be encoded as JSON",
        };
        AdapterFailure::new("invalidGenerationResultEnvelope", "serialization")
            .with_static_developer_detail(explanation)
    })?;
    if encoded.len() > MAX_GENERATION_RESULT_ENVELOPE_BYTES {
        return Err(AdapterFailure::new("resultTooLarge", "result-envelope"));
    }
    validate_generation_result_envelope_v1(
        &envelope,
        &envelope.worker.operation_key,
        &envelope.function_id,
        &envelope.worker.worker_group_id,
        &envelope.worker.process_epoch,
        &envelope.generation_id,
        &envelope.output_authority_id,
        &envelope.directory_name,
    )
    .map_err(|error| {
        let explanation = match error.code {
            GenerationContractErrorCodeV1::BoundsExceeded => {
                "The Generation result envelope exceeds its declared limits"
            }
            GenerationContractErrorCodeV1::InvalidIdentity => {
                "The Generation result envelope contains an invalid identity"
            }
            GenerationContractErrorCodeV1::InvalidEnvelope => {
                "The Generation result envelope violates its schema"
            }
            GenerationContractErrorCodeV1::RouteMismatch => {
                "The Generation result envelope does not match its owning Job"
            }
        };
        AdapterFailure::new("invalidGenerationResultEnvelope", "generation")
            .with_static_developer_detail(explanation)
    })?;
    Ok(envelope)
}

#[derive(Debug)]
struct GenerationOutputTransaction {
    authority: AdapterOutputAuthority,
    parent: Arc<File>,
    staging_name: String,
    staging_handle: File,
    staging_identity: rustix::fs::Stat,
    committed: bool,
}

impl GenerationOutputTransaction {
    fn create(authority: AdapterOutputAuthority) -> Result<Self, AdapterFailure> {
        authority.validate_parent()?;
        require_missing(&authority)?;
        let parent = Arc::clone(&authority.parent);
        let staging_name = staging_name(&authority);
        rustix::fs::mkdirat(&*parent, staging_name.as_str(), Mode::from_raw_mode(0o700)).map_err(
            |error| {
                if error == Errno::EXIST {
                    AdapterFailure::new("stagingConflict", "outputStaging")
                } else {
                    directory_failure(error)
                }
            },
        )?;
        let staging_identity =
            rustix::fs::statat(&*parent, staging_name.as_str(), AtFlags::SYMLINK_NOFOLLOW)
                .map_err(|error| {
                    AdapterFailure::new("cleanupFailed", "outputStaging")
                        .with_static_developer_detail(output_io_detail(error))
                })?;
        let staging_handle = match rustix::fs::openat(
            &*parent,
            staging_name.as_str(),
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(handle) => File::from(handle),
            Err(error) => {
                return match remove_matching_empty_directory(
                    &parent,
                    &staging_name,
                    &staging_identity,
                ) {
                    Ok(()) => Err(directory_failure(error)),
                    Err(cleanup) => Err(cleanup),
                };
            }
        };
        let actual = match rustix::fs::fstat(&staging_handle) {
            Ok(actual) => actual,
            Err(error) => {
                let failure = directory_failure(error);
                return match remove_matching_empty_directory(
                    &parent,
                    &staging_name,
                    &staging_identity,
                ) {
                    Ok(()) => Err(failure),
                    Err(cleanup) => Err(cleanup),
                };
            }
        };
        let metadata = match staging_handle.metadata() {
            Ok(metadata) => metadata,
            Err(error) => {
                let failure = directory_failure(error);
                return match remove_matching_empty_directory(
                    &parent,
                    &staging_name,
                    &staging_identity,
                ) {
                    Ok(()) => Err(failure),
                    Err(cleanup) => Err(cleanup),
                };
            }
        };
        if !same_directory(&staging_identity, &actual)
            || metadata.permissions().mode() & 0o777 != 0o700
        {
            let _ = remove_matching_empty_directory(&parent, &staging_name, &staging_identity);
            return Err(changed_destination());
        }
        Ok(Self {
            authority,
            parent,
            staging_name,
            staging_handle,
            staging_identity,
            committed: false,
        })
    }

    fn staging(&self) -> GenerationStaging<'_> {
        GenerationStaging {
            directory: &self.staging_handle,
        }
    }

    fn validate(&self) -> Result<(), AdapterFailure> {
        self.authority.validate_parent()?;
        let actual = rustix::fs::statat(
            &self.parent,
            self.staging_name.as_str(),
            AtFlags::SYMLINK_NOFOLLOW,
        )
        .map_err(|error| {
            changed_destination().with_static_developer_detail(output_io_detail(error))
        })?;
        if !same_directory(&self.staging_identity, &actual) {
            return Err(changed_destination());
        }
        Ok(())
    }

    fn publish(
        &mut self,
        publication: &Arc<GenerationPublicationControl>,
    ) -> Result<(), AdapterFailure> {
        let publication_attempt = self.validate().and_then(|_| {
            require_missing(&self.authority)?;
            rustix::fs::renameat_with(
                &self.parent,
                self.staging_name.as_str(),
                &self.parent,
                self.authority.child_name.as_str(),
                RenameFlags::NOREPLACE,
            )
            .map_err(|error| {
                if error == Errno::EXIST {
                    name_conflict()
                } else {
                    directory_failure(error)
                }
            })
        });
        if let Err(failure) = publication_attempt {
            publication.mark_not_published()?;
            return Err(failure);
        }
        self.committed = true;
        publication.mark_published()
    }

    fn cleanup(&self) -> Result<(), AdapterFailure> {
        if self.committed {
            return Ok(());
        }
        self.validate()?;
        let mut remaining = MAX_CLEANUP_ENTRIES;
        clean_directory_contents(&self.staging_handle, 0, &mut remaining)?;
        remove_matching_empty_directory(&self.parent, &self.staging_name, &self.staging_identity)
    }
}

impl Drop for GenerationOutputTransaction {
    fn drop(&mut self) {
        if !self.committed {
            let _ = self.cleanup();
        }
    }
}

fn cleanup_after_failure(
    transaction: &GenerationOutputTransaction,
    failure: AdapterFailure,
) -> AdapterFailure {
    match transaction.cleanup() {
        Ok(()) => failure,
        Err(mut cleanup) => {
            "cleanupFailed".clone_into(&mut cleanup.code);
            "outputStaging".clone_into(&mut cleanup.subject);
            cleanup
        }
    }
}

/// Every declared output, and nothing else, beneath the staging directory
/// `root`, walked from its descriptor.
fn validate_written_outputs(
    plan: &GenerationPlan,
    root: &File,
    written: &[GenerationWrittenOutput],
) -> Result<(), AdapterFailure> {
    if written.len() != plan.outputs.len() {
        return Err(AdapterFailure::new("incompleteOutput", "generationOutput"));
    }
    let expected = plan
        .outputs
        .iter()
        .map(|output| (output.output_key.as_str(), output))
        .collect::<BTreeMap<_, _>>();
    validate_exact_output_roots(root, plan)?;
    let mut seen = BTreeSet::new();
    let mut remaining = MAX_CLEANUP_ENTRIES;
    for output in written {
        let Some(identity) = expected.get(output.output_key.as_str()) else {
            return Err(AdapterFailure::new("unexpectedOutput", "generationOutput"));
        };
        if !seen.insert(output.output_key.as_str())
            || output.table != identity.table
            || output.format != identity.format
            || output.target_kind != identity.target_kind
            || output.target_shape != identity.target_shape
            || output.relative_output_path != identity.relative_output_path
            || output.relative_open_path != identity.relative_open_path
        {
            return Err(AdapterFailure::new(
                "outputIdentityMismatch",
                "generationOutput",
            ));
        }
        validate_contained_path(root, &output.relative_output_path)?;
        validate_contained_path(root, &output.relative_open_path)?;
        validate_output_tree(
            root,
            &output.relative_output_path,
            output.target_shape,
            output.byte_count,
            &mut remaining,
        )?;
    }
    Ok(())
}

fn validate_exact_output_roots(root: &File, plan: &GenerationPlan) -> Result<(), AdapterFailure> {
    let roots = plan
        .outputs
        .iter()
        .map(|output| output.relative_output_path.as_str())
        .collect::<Vec<_>>();
    let mut remaining = MAX_CLEANUP_ENTRIES;
    validate_exact_output_directory(root, "", &roots, 0, &mut remaining)
}

fn validate_exact_output_directory(
    directory: &File,
    prefix: &str,
    roots: &[&str],
    depth: usize,
    remaining: &mut usize,
) -> Result<(), AdapterFailure> {
    if depth > MAX_CLEANUP_DEPTH {
        return Err(AdapterFailure::new(
            "outputDepthExceeded",
            "generationOutput",
        ));
    }
    let mut entries =
        rustix::fs::Dir::read_from(directory).map_err(|error| directory_failure(error))?;
    while let Some(entry) = entries.read() {
        let entry = entry.map_err(|error| directory_failure(error))?;
        let name = entry.file_name();
        if name.to_bytes() == b"." || name.to_bytes() == b".." {
            continue;
        }
        *remaining = remaining
            .checked_sub(1)
            .ok_or_else(|| AdapterFailure::new("outputEntriesExceeded", "generationOutput"))?;
        let name = std::str::from_utf8(name.to_bytes())
            .map_err(|_| AdapterFailure::new("unexpectedOutput", "generationOutput"))?;
        let relative = if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}/{name}")
        };
        if roots.contains(&relative.as_str()) {
            continue;
        }
        if !roots
            .iter()
            .any(|root| relative_path_contains(&relative, root))
        {
            return Err(AdapterFailure::new("unexpectedOutput", "generationOutput"));
        }
        let observed = rustix::fs::statat(directory, entry.file_name(), AtFlags::SYMLINK_NOFOLLOW)
            .map_err(|error| directory_failure(error))?;
        if rustix::fs::FileType::from_raw_mode(observed.st_mode) != rustix::fs::FileType::Directory
        {
            return Err(AdapterFailure::new(
                "outputTypeMismatch",
                "generationOutput",
            ));
        }
        let child = File::from(
            rustix::fs::openat(
                directory,
                entry.file_name(),
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|error| directory_failure(error))?,
        );
        let held = rustix::fs::fstat(&child).map_err(|error| directory_failure(error))?;
        if !same_directory(&observed, &held) {
            return Err(changed_destination());
        }
        validate_exact_output_directory(&child, &relative, roots, depth + 1, remaining)?;
    }
    Ok(())
}

fn validate_output_tree(
    root: &File,
    relative: &str,
    target_shape: InspectionTargetShapeV1,
    expected_bytes: u64,
    remaining: &mut usize,
) -> Result<(), AdapterFailure> {
    let (parent, name) = walk_to_parent(root, relative)?;
    let parent = parent.as_ref().unwrap_or(root);
    let observed = rustix::fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)
        .map_err(|error| directory_failure(error))?;
    let kind = FileType::from_raw_mode(observed.st_mode);
    let expects_file = target_shape == InspectionTargetShapeV1::File;
    if (expects_file && kind != FileType::RegularFile)
        || (!expects_file && kind != FileType::Directory)
    {
        return Err(AdapterFailure::new(
            "outputTypeMismatch",
            "generationOutput",
        ));
    }
    let flags = OFlags::RDONLY
        | OFlags::NOFOLLOW
        | OFlags::CLOEXEC
        | if kind == FileType::Directory {
            OFlags::DIRECTORY
        } else {
            OFlags::NONBLOCK
        };
    let handle = File::from(
        rustix::fs::openat(parent, name, flags, Mode::empty())
            .map_err(|error| directory_failure(error))?,
    );
    let held = rustix::fs::fstat(&handle).map_err(|error| directory_failure(error))?;
    if observed.st_dev != held.st_dev
        || observed.st_ino != held.st_ino
        || FileType::from_raw_mode(held.st_mode) != kind
    {
        return Err(changed_destination());
    }
    let actual_bytes = if kind == FileType::RegularFile {
        if held.st_nlink != 1 {
            return Err(AdapterFailure::new("linkedOutput", "generationOutput"));
        }
        u64::try_from(held.st_size)
            .map_err(|_| AdapterFailure::new("outputSizeInvalid", "generationOutput"))?
    } else {
        output_tree_bytes(&handle, 0, remaining)?
    };
    if actual_bytes != expected_bytes {
        return Err(AdapterFailure::new(
            "outputSizeMismatch",
            "generationOutput",
        ));
    }
    Ok(())
}

fn output_tree_bytes(
    directory: &File,
    depth: usize,
    remaining: &mut usize,
) -> Result<u64, AdapterFailure> {
    if depth > MAX_CLEANUP_DEPTH {
        return Err(AdapterFailure::new(
            "outputDepthExceeded",
            "generationOutput",
        ));
    }
    let mut total = 0_u64;
    let mut entries =
        rustix::fs::Dir::read_from(directory).map_err(|error| directory_failure(error))?;
    while let Some(entry) = entries.read() {
        let entry = entry.map_err(|error| directory_failure(error))?;
        let name = entry.file_name();
        if name.to_bytes() == b"." || name.to_bytes() == b".." {
            continue;
        }
        *remaining = remaining
            .checked_sub(1)
            .ok_or_else(|| AdapterFailure::new("outputEntriesExceeded", "generationOutput"))?;
        let observed = rustix::fs::statat(directory, name, AtFlags::SYMLINK_NOFOLLOW)
            .map_err(|error| directory_failure(error))?;
        match rustix::fs::FileType::from_raw_mode(observed.st_mode) {
            rustix::fs::FileType::RegularFile => {
                if observed.st_nlink != 1 {
                    return Err(AdapterFailure::new("linkedOutput", "generationOutput"));
                }
                total = total
                    .checked_add(u64::try_from(observed.st_size).map_err(|_| {
                        AdapterFailure::new("outputSizeInvalid", "generationOutput")
                    })?)
                    .ok_or_else(|| AdapterFailure::new("outputSizeInvalid", "generationOutput"))?;
            }
            rustix::fs::FileType::Directory => {
                let child = File::from(
                    rustix::fs::openat(
                        directory,
                        name,
                        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                        Mode::empty(),
                    )
                    .map_err(|error| directory_failure(error))?,
                );
                let held = rustix::fs::fstat(&child).map_err(|error| directory_failure(error))?;
                if !same_directory(&observed, &held) {
                    return Err(changed_destination());
                }
                total = total
                    .checked_add(output_tree_bytes(&child, depth + 1, remaining)?)
                    .ok_or_else(|| AdapterFailure::new("outputSizeInvalid", "generationOutput"))?;
            }
            _ => {
                return Err(AdapterFailure::new(
                    "unsupportedOutputMember",
                    "generationOutput",
                ));
            }
        }
    }
    Ok(total)
}

/// `relative` exists beneath the staging directory `root`, with no link on
/// the way to it or at its end.
fn validate_contained_path(root: &File, relative: &str) -> Result<(), AdapterFailure> {
    let (parent, name) = walk_to_parent(root, relative)?;
    let observed = rustix::fs::statat(
        parent.as_ref().unwrap_or(root),
        name,
        AtFlags::SYMLINK_NOFOLLOW,
    )
    .map_err(|error| missing_output(error))?;
    if FileType::from_raw_mode(observed.st_mode) == FileType::Symlink {
        return Err(AdapterFailure::new("symlinkOutput", "generationOutput"));
    }
    Ok(())
}

/// A generation-relative path as its parent components and its last name.
fn split_output_path(relative: &str) -> Result<(Vec<&str>, &str), AdapterFailure> {
    if !valid_generation_relative_path_v1(relative) {
        return Err(invalid("generationOutputPath"));
    }
    let mut components = relative.split('/').collect::<Vec<_>>();
    let name = components
        .pop()
        .ok_or_else(|| invalid("generationOutputPath"))?;
    if components
        .iter()
        .chain([&name])
        .any(|component| matches!(*component, "" | "." | ".."))
    {
        return Err(invalid("generationOutputPath"));
    }
    Ok((components, name))
}

/// Open each parent directory of `relative` beneath `root` in turn, never
/// through a link, and return the last one (`None` for `root` itself) with
/// the final name.
fn walk_to_parent<'a>(
    root: &File,
    relative: &'a str,
) -> Result<(Option<File>, &'a str), AdapterFailure> {
    let (parents, name) = split_output_path(relative)?;
    let mut current: Option<File> = None;
    for component in parents {
        let next = {
            let base = current.as_ref().unwrap_or(root);
            let observed = rustix::fs::statat(base, component, AtFlags::SYMLINK_NOFOLLOW)
                .map_err(|error| missing_output(error))?;
            match FileType::from_raw_mode(observed.st_mode) {
                FileType::Directory => {}
                FileType::Symlink => {
                    return Err(AdapterFailure::new("symlinkOutput", "generationOutput"));
                }
                _ => {
                    return Err(AdapterFailure::new(
                        "outputTypeMismatch",
                        "generationOutput",
                    ));
                }
            }
            let child = open_directory_at(base, component)?;
            let held = rustix::fs::fstat(&child).map_err(|error| directory_failure(error))?;
            if !same_directory(&observed, &held) {
                return Err(changed_destination());
            }
            child
        };
        current = Some(next);
    }
    Ok((current, name))
}

fn open_directory_at(base: &File, name: &str) -> Result<File, AdapterFailure> {
    rustix::fs::openat(
        base,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map(File::from)
    .map_err(|error| directory_failure(error))
}

fn clean_directory_contents(
    directory: &File,
    depth: usize,
    remaining: &mut usize,
) -> Result<(), AdapterFailure> {
    if depth > MAX_CLEANUP_DEPTH {
        return Err(AdapterFailure::new("cleanupFailed", "outputDepth")
            .with_static_developer_detail("The staging tree exceeds the cleanup depth limit"));
    }
    let mut entries =
        rustix::fs::Dir::read_from(directory).map_err(|error| directory_failure(error))?;
    while let Some(entry) = entries.read() {
        let entry = entry.map_err(|error| directory_failure(error))?;
        let name = entry.file_name();
        if name.to_bytes() == b"." || name.to_bytes() == b".." {
            continue;
        }
        *remaining = remaining.checked_sub(1).ok_or_else(|| {
            AdapterFailure::new("cleanupFailed", "outputEntries")
                .with_static_developer_detail("The staging tree exceeds the cleanup entry limit")
        })?;
        let observed = rustix::fs::statat(directory, name, AtFlags::SYMLINK_NOFOLLOW)
            .map_err(|error| directory_failure(error))?;
        if rustix::fs::FileType::from_raw_mode(observed.st_mode) == rustix::fs::FileType::Directory
        {
            let child = File::from(
                rustix::fs::openat(
                    directory,
                    name,
                    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(|error| directory_failure(error))?,
            );
            let held = rustix::fs::fstat(&child).map_err(|error| directory_failure(error))?;
            if !same_directory(&observed, &held) {
                return Err(changed_destination());
            }
            clean_directory_contents(&child, depth + 1, remaining)?;
            remove_matching_empty_directory(directory, name, &held)?;
        } else {
            rustix::fs::unlinkat(directory, name, AtFlags::empty())
                .map_err(|error| directory_failure(error))?;
        }
    }
    Ok(())
}

fn remove_matching_empty_directory(
    parent: &File,
    name: impl rustix::path::Arg + Copy,
    expected: &rustix::fs::Stat,
) -> Result<(), AdapterFailure> {
    let current = rustix::fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW).map_err(|error| {
        changed_destination().with_static_developer_detail(output_io_detail(error))
    })?;
    if !same_directory(expected, &current) {
        return Err(changed_destination());
    }
    rustix::fs::unlinkat(parent, name, AtFlags::REMOVEDIR).map_err(|error| directory_failure(error))
}

fn require_missing(authority: &AdapterOutputAuthority) -> Result<(), AdapterFailure> {
    authority.validate_parent()?;
    match rustix::fs::statat(
        &*authority.parent,
        authority.child_name.as_str(),
        AtFlags::SYMLINK_NOFOLLOW,
    ) {
        Ok(_) => Err(name_conflict()),
        Err(Errno::NOENT) => Ok(()),
        Err(error) => Err(directory_failure(error)),
    }
}

fn same_directory(expected: &rustix::fs::Stat, actual: &rustix::fs::Stat) -> bool {
    expected.st_dev == actual.st_dev
        && expected.st_ino == actual.st_ino
        && rustix::fs::FileType::from_raw_mode(actual.st_mode) == rustix::fs::FileType::Directory
}

fn staging_name(authority: &AdapterOutputAuthority) -> String {
    let digest = Sha256::digest(
        format!(
            "{}\0{}\0{}",
            authority.authority_id, authority.generation_id, authority.child_name
        )
        .as_bytes(),
    );
    let suffix = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!(".prisena-generating-{suffix}")
}

fn relative_path_contains(root: &str, target: &str) -> bool {
    target == root
        || target
            .strip_prefix(root)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

fn required_id(value: Option<String>, subject: &str) -> Result<String, AdapterFailure> {
    value
        .filter(|value| valid_wire_id(value, 128))
        .ok_or_else(|| invalid(subject))
}

fn invalid(subject: &str) -> AdapterFailure {
    AdapterFailure::new("invalidGenerationRequest", subject)
}

#[track_caller]
fn directory_failure(error: impl Into<io::Error>) -> AdapterFailure {
    AdapterFailure::new("directoryUnavailable", "outputDirectory")
        .with_static_developer_detail(output_io_detail(error))
}

#[track_caller]
fn missing_output(error: Errno) -> AdapterFailure {
    AdapterFailure::new("missingOutput", "generationOutput")
        .with_static_developer_detail(output_io_detail(error))
}

fn output_io_detail(error: impl Into<io::Error>) -> &'static str {
    match error.into().kind() {
        io::ErrorKind::NotFound => "A required output member or directory could not be found",
        io::ErrorKind::PermissionDenied => "The operating system denied the output operation",
        io::ErrorKind::AlreadyExists => "An output member with that name already exists",
        io::ErrorKind::NotADirectory => "An output parent component is not a directory",
        io::ErrorKind::DirectoryNotEmpty => "The output directory still contains entries",
        io::ErrorKind::ReadOnlyFilesystem => "The output filesystem is read-only",
        io::ErrorKind::StorageFull => "The output filesystem has no space for the operation",
        _ => "The operating system could not complete the output operation",
    }
}

#[track_caller]
fn changed_destination() -> AdapterFailure {
    AdapterFailure::new("destinationChanged", "outputDirectory")
        .with_static_developer_detail("The output does not match its required identity or state")
}

fn name_conflict() -> AdapterFailure {
    AdapterFailure::new("nameConflict", "outputChild")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write as _;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    use std::path::Path;

    fn open_directory(path: &Path) -> File {
        File::open(path).unwrap()
    }

    /// A grant over `parent` as the Host delivers it: the canonical path and
    /// identity, and the directory itself, opened.
    fn authority(parent: &Path, suffix: &str) -> AdapterOutputAuthority {
        let canonical_parent = parent.canonicalize().unwrap();
        let metadata = canonical_parent.metadata().unwrap();
        AdapterOutputAuthority {
            authority_id: format!("authority-{suffix}"),
            owner_window_id: "window-1".into(),
            generation_id: format!("generation-{suffix}"),
            worker_group_id: "test.worker".into(),
            process_epoch: "epoch-1".into(),
            function_id: "parquet.writer".into(),
            operation_key: "parquet.generate".into(),
            parent: Arc::new(open_directory(&canonical_parent)),
            _extension: None,
            canonical_parent,
            parent_device: metadata.dev(),
            parent_inode: metadata.ino(),
            child_name: format!("generated-{suffix}"),
        }
    }

    fn staging_path(transaction: &GenerationOutputTransaction) -> PathBuf {
        transaction
            .authority
            .canonical_parent
            .join(&transaction.staging_name)
    }

    fn write(staging: &GenerationStaging<'_>, relative: &str, bytes: &[u8]) {
        staging
            .create_file(relative)
            .unwrap()
            .write_all(bytes)
            .unwrap();
    }

    #[test]
    fn staging_is_hidden_private_and_publication_is_one_no_replace_rename() {
        let parent = tempfile::tempdir().unwrap();
        let authority = authority(parent.path(), "publish");
        let mut transaction = GenerationOutputTransaction::create(authority.clone()).unwrap();
        assert!(transaction.staging_name.starts_with(".prisena-generating-"));
        assert_eq!(
            transaction
                .staging_handle
                .metadata()
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        write(&transaction.staging(), "output.parquet", b"data");
        let staging = staging_path(&transaction);

        let publication = Arc::new(GenerationPublicationControl::default());
        publication.claim().unwrap();
        transaction.publish(&publication).unwrap();

        assert_eq!(
            publication.disposition(),
            GenerationOutputDispositionV1::Published
        );
        assert_eq!(
            fs::read(authority.published_path().join("output.parquet")).unwrap(),
            b"data"
        );
        assert!(!staging.exists());
    }

    #[test]
    fn same_name_before_staging_rejects_without_writes() {
        let parent = tempfile::tempdir().unwrap();
        let authority = authority(parent.path(), "existing");
        fs::create_dir(authority.published_path()).unwrap();

        let failure = GenerationOutputTransaction::create(authority.clone()).unwrap_err();

        assert_eq!(failure.code, "nameConflict");
        assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 1);
        assert!(authority.published_path().is_dir());
    }

    #[test]
    fn cancel_fence_wins_before_rename_and_cleanup_removes_staging() {
        let parent = tempfile::tempdir().unwrap();
        let authority = authority(parent.path(), "cancel");
        let transaction = GenerationOutputTransaction::create(authority.clone()).unwrap();
        write(&transaction.staging(), "partial/data", b"partial");
        let staging = staging_path(&transaction);
        let publication = GenerationPublicationControl::default();

        assert_eq!(
            publication.install_fence(),
            PublicationFenceOutcome::Installed
        );
        assert_eq!(publication.claim().unwrap_err().code, "canceled");
        drop(transaction);

        assert_eq!(
            publication.disposition(),
            GenerationOutputDispositionV1::NotPublished
        );
        assert!(!staging.exists());
        assert!(!authority.published_path().exists());
    }

    #[test]
    fn create_only_collision_after_claim_is_not_published_and_never_replaces_target() {
        let parent = tempfile::tempdir().unwrap();
        let authority = authority(parent.path(), "race");
        let mut transaction = GenerationOutputTransaction::create(authority.clone()).unwrap();
        write(&transaction.staging(), "ours", b"ours");
        fs::create_dir(authority.published_path()).unwrap();
        fs::write(authority.published_path().join("theirs"), b"theirs").unwrap();
        let staging = staging_path(&transaction);
        let publication = Arc::new(GenerationPublicationControl::default());
        publication.claim().unwrap();

        let failure = transaction.publish(&publication).unwrap_err();
        drop(transaction);

        assert_eq!(failure.code, "nameConflict");
        assert_eq!(
            publication.disposition(),
            GenerationOutputDispositionV1::NotPublished
        );
        assert_eq!(
            fs::read(authority.published_path().join("theirs")).unwrap(),
            b"theirs"
        );
        assert!(!staging.exists());
    }

    #[test]
    fn output_io_refusals_keep_their_labels_and_fixed_cause() {
        let parent = tempfile::tempdir().unwrap();
        let transaction =
            GenerationOutputTransaction::create(authority(parent.path(), "missing")).unwrap();
        let expected = cfg!(feature = "developer-detail")
            .then_some("A required output member or directory could not be found");

        let failure = transaction
            .staging()
            .open_file("unwritten.parquet")
            .unwrap_err();
        assert_eq!(failure.code, "missingOutput");
        assert_eq!(failure.subject, "generationOutput");
        assert_eq!(
            failure.developer_detail().map(|detail| detail.message()),
            expected
        );
        assert!(!failure.owns_developer_detail());

        let moved = parent.path().join("moved-staging");
        fs::rename(staging_path(&transaction), &moved).unwrap();
        let primary = AdapterFailure::new("writeFailed", "generationOutput")
            .with_static_developer_detail("The staging write was refused");
        let cleanup = cleanup_after_failure(&transaction, primary);
        assert_eq!(cleanup.code, "cleanupFailed");
        assert_eq!(cleanup.subject, "outputStaging");
        assert_eq!(
            cleanup.developer_detail().map(|detail| detail.message()),
            expected
        );
        assert!(!cleanup.owns_developer_detail());
        drop(transaction);
        assert!(moved.is_dir());
    }

    #[test]
    fn staging_creates_beneath_itself_and_never_through_a_link() {
        let parent = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let transaction =
            GenerationOutputTransaction::create(authority(parent.path(), "links")).unwrap();
        let staging = transaction.staging();
        write(&staging, "parquet/region.parquet", b"data");
        let mut read = String::new();
        std::io::Read::read_to_string(
            &mut staging.open_file("parquet/region.parquet").unwrap(),
            &mut read,
        )
        .unwrap();
        assert_eq!(read, "data");
        assert_eq!(
            staging
                .create_file("parquet/region.parquet")
                .unwrap_err()
                .code,
            "outputExists"
        );
        // A link inside the staging tree is never followed, to create or to
        // read: nothing lands in, or is read from, where it points.
        symlink(outside.path(), staging_path(&transaction).join("linked")).unwrap();
        assert!(staging.create_file("linked/escape.parquet").is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
        fs::write(outside.path().join("secret"), b"secret").unwrap();
        symlink(
            outside.path().join("secret"),
            staging_path(&transaction).join("secret"),
        )
        .unwrap();
        assert!(staging.open_file("secret").is_err());
        assert!(staging.open_file("linked/secret").is_err());
        for refused in ["../escape", "/absolute", "a//b", "./a"] {
            assert!(staging.create_file(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn output_validation_rejects_undeclared_staging_members() {
        let parent = tempfile::tempdir().unwrap();
        let authority = authority(parent.path(), "unexpected");
        let transaction = GenerationOutputTransaction::create(authority).unwrap();
        write(&transaction.staging(), "output.parquet", b"data");
        write(&transaction.staging(), "extra.tmp", b"extra");
        let plan = GenerationPlan {
            outputs: vec![GenerationOutputIdentity {
                output_key: "region-parquet".into(),
                table: "region".into(),
                format: "parquet".into(),
                target_kind: InspectionTargetKindV1::from_static("parquetFile"),
                target_shape: InspectionTargetShapeV1::File,
                relative_output_path: "output.parquet".into(),
                relative_open_path: "output.parquet".into(),
            }],
        };
        let written = vec![GenerationWrittenOutput {
            output_key: "region-parquet".into(),
            table: "region".into(),
            format: "parquet".into(),
            target_kind: InspectionTargetKindV1::from_static("parquetFile"),
            target_shape: InspectionTargetShapeV1::File,
            row_count: 1,
            byte_count: 4,
            relative_output_path: "output.parquet".into(),
            relative_open_path: "output.parquet".into(),
        }];

        let failure =
            validate_written_outputs(&plan, &transaction.staging_handle, &written).unwrap_err();

        assert_eq!(failure.code, "unexpectedOutput");
    }

    #[test]
    fn output_validation_rejects_symlinks_before_publication() {
        let parent = tempfile::tempdir().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        let authority = authority(parent.path(), "symlink");
        let transaction = GenerationOutputTransaction::create(authority).unwrap();
        symlink(
            outside.path(),
            staging_path(&transaction).join("output.parquet"),
        )
        .unwrap();

        let failure =
            validate_contained_path(&transaction.staging_handle, "output.parquet").unwrap_err();

        assert_eq!(failure.code, "symlinkOutput");
    }

    #[test]
    fn output_tree_validation_rejects_wrong_size_type_and_nested_symlink() {
        let parent = tempfile::tempdir().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        let authority = authority(parent.path(), "tree");
        let transaction = GenerationOutputTransaction::create(authority).unwrap();
        write(&transaction.staging(), "parquet/region.parquet", b"data");
        let mut remaining = MAX_CLEANUP_ENTRIES;
        let wrong_size = validate_output_tree(
            &transaction.staging_handle,
            "parquet/region.parquet",
            InspectionTargetShapeV1::File,
            5,
            &mut remaining,
        )
        .unwrap_err();
        assert_eq!(wrong_size.code, "outputSizeMismatch");

        write(
            &transaction.staging(),
            "parquet/nation.parquet/data.parquet",
            b"data",
        );
        let mut remaining = MAX_CLEANUP_ENTRIES;
        let wrong_type = validate_output_tree(
            &transaction.staging_handle,
            "parquet/nation.parquet",
            InspectionTargetShapeV1::File,
            4,
            &mut remaining,
        )
        .unwrap_err();
        assert_eq!(wrong_type.code, "outputTypeMismatch");

        // Directory-shaped outputs are walked member by member; a nested
        // symlink is never followed into or counted.
        let tree = staging_path(&transaction).join("parquet/nation.parquet");
        symlink(outside.path(), tree.join("external")).unwrap();
        let handle = File::open(&tree).unwrap();
        let mut remaining = MAX_CLEANUP_ENTRIES;
        let nested_symlink = output_tree_bytes(&handle, 0, &mut remaining).unwrap_err();
        assert_eq!(nested_symlink.code, "unsupportedOutputMember");
    }

    #[test]
    fn generation_plan_rejects_overlapping_output_roots() {
        let output = |key: &str, path: &str| GenerationOutputIdentity {
            output_key: key.into(),
            table: key.into(),
            format: "parquet".into(),
            target_kind: InspectionTargetKindV1::from_static("parquetFile"),
            target_shape: InspectionTargetShapeV1::File,
            relative_output_path: path.into(),
            relative_open_path: path.into(),
        };
        let plan = GenerationPlan {
            outputs: vec![output("one", "parquet"), output("two", "parquet/region")],
        };

        assert_eq!(
            plan.validate().unwrap_err().code,
            "invalidGenerationRequest"
        );
    }

    #[test]
    fn a_grant_writes_into_the_directory_it_was_delivered_wherever_its_path_now_leads() {
        let outer = tempfile::tempdir().unwrap();
        let selected = outer.path().join("selected");
        fs::create_dir(&selected).unwrap();
        let authority = authority(&selected, "parent");
        let moved = outer.path().join("moved");
        fs::rename(&selected, &moved).unwrap();
        fs::create_dir(&selected).unwrap();

        let mut transaction = GenerationOutputTransaction::create(authority).unwrap();
        write(&transaction.staging(), "output.parquet", b"data");
        let publication = Arc::new(GenerationPublicationControl::default());
        publication.claim().unwrap();
        transaction.publish(&publication).unwrap();

        // The output lands in the directory the Host opened; the directory
        // now at the selected path is untouched.
        assert_eq!(
            fs::read(moved.join("generated-parent/output.parquet")).unwrap(),
            b"data"
        );
        assert_eq!(fs::read_dir(&selected).unwrap().count(), 0);
    }

    fn wire(canonical: &Path, metadata: &fs::Metadata) -> DelegatedOutputAuthority {
        DelegatedOutputAuthority {
            authority_id: Some("authority-native-path".into()),
            owner_window_id: Some("window-1".into()),
            generation_id: Some("generation-native-path".into()),
            worker_group_id: Some("test.worker".into()),
            process_epoch: Some("epoch-1".into()),
            function_id: Some("parquet.writer".into()),
            operation_key: Some("parquet.generate".into()),
            canonical_parent: canonical.as_os_str().as_bytes().to_vec(),
            parent_device: metadata.dev(),
            parent_inode: metadata.ino(),
            child_name: Some("generated-native-path".into()),
            descriptor_ticket: None,
            sandbox_extension: None,
        }
    }

    fn decode(
        wire: DelegatedOutputAuthority,
        parent: File,
    ) -> Result<AdapterOutputAuthority, AdapterFailure> {
        AdapterOutputAuthority::decode(
            wire,
            parent,
            None,
            "window-1",
            "generation-native-path",
            "test.worker",
            "epoch-1",
            "parquet.writer",
            "parquet.generate",
        )
    }

    #[test]
    fn delegated_parent_preserves_native_path_bytes() {
        let outer = tempfile::tempdir().unwrap();
        let selected = outer.path().join("输出-Δ");
        fs::create_dir(&selected).unwrap();
        let canonical = selected.canonicalize().unwrap();
        let metadata = canonical.metadata().unwrap();

        let decoded = decode(wire(&canonical, &metadata), open_directory(&canonical)).unwrap();

        assert_eq!(decoded.canonical_parent, canonical);
        let transaction = GenerationOutputTransaction::create(decoded).unwrap();
        assert!(staging_path(&transaction).exists());
    }

    #[test]
    fn a_delivered_directory_other_than_the_authorized_parent_is_refused() {
        let outer = tempfile::tempdir().unwrap();
        let selected = outer.path().join("selected");
        let other = outer.path().join("other");
        fs::create_dir(&selected).unwrap();
        fs::create_dir(&other).unwrap();
        let canonical = selected.canonicalize().unwrap();
        let metadata = canonical.metadata().unwrap();

        let failure = decode(wire(&canonical, &metadata), open_directory(&other)).unwrap_err();

        assert_eq!(failure.code, "destinationChanged");
        assert_eq!(fs::read_dir(&other).unwrap().count(), 0);
    }
}
