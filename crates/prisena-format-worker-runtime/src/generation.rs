//! Worker-owned create-only generation publication.
//!
//! The host delegates one exact local parent and child name. The Worker keeps
//! all writes below a hidden, mode-0700 sibling and publishes with one
//! no-replace rename after cancellation has lost the publication claim.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs::{self, File},
    os::unix::{
        ffi::OsStringExt,
        fs::{MetadataExt, PermissionsExt},
    },
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};

use prisena_format_plugin_contract::{
    GENERATION_RESULT_ENVELOPE_SCHEMA_V1, GeneratedOutputV1, GenerationOutputDispositionV1,
    GenerationResultEnvelopeV1, GenerationWorkerBindingV1, InspectionTargetKindV1,
    InspectionTargetShapeV1, MAX_GENERATED_OUTPUTS, grpc::valid_wire_id,
    grpc_wire::DelegatedOutputAuthority, valid_format_identifier, valid_generation_child_name_v1,
    valid_generation_relative_path_v1,
};
use rustix::fs::{AtFlags, Mode, OFlags, RenameFlags};
use sha2::{Digest, Sha256};

use crate::{AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext};

const PUBLICATION_OPEN: u8 = 0;
const PUBLICATION_FENCED: u8 = 1;
const PUBLICATION_CLAIMED: u8 = 2;
const PUBLICATION_PUBLISHED: u8 = 3;
const MAX_CLEANUP_DEPTH: usize = 64;
const MAX_CLEANUP_ENTRIES: usize = 200_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdapterOutputAuthority {
    pub authority_id: String,
    pub owner_window_id: String,
    pub generation_id: String,
    pub worker_group_id: String,
    pub process_epoch: String,
    pub function_id: String,
    pub operation_key: String,
    pub canonical_parent: PathBuf,
    pub parent_device: u64,
    pub parent_inode: u64,
    pub child_name: String,
}

impl AdapterOutputAuthority {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn decode(
        wire: DelegatedOutputAuthority,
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

    fn open_parent(&self) -> Result<File, AdapterFailure> {
        let descriptor = rustix::fs::open(
            &self.canonical_parent,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(directory_failure)?;
        let parent = File::from(descriptor);
        let metadata = parent.metadata().map_err(directory_failure)?;
        let observed = (metadata.dev(), metadata.ino());
        if observed != (self.parent_device, self.parent_inode)
            || self
                .canonical_parent
                .canonicalize()
                .map_err(|_| changed_destination())?
                != self.canonical_parent
        {
            return Err(changed_destination());
        }
        Ok(parent)
    }

    fn validate_parent(&self) -> Result<(), AdapterFailure> {
        let metadata =
            fs::symlink_metadata(&self.canonical_parent).map_err(|_| changed_destination())?;
        if !metadata.is_dir()
            || metadata.file_type().is_symlink()
            || (metadata.dev(), metadata.ino()) != (self.parent_device, self.parent_inode)
        {
            return Err(changed_destination());
        }
        self.open_parent().map(|_| ())
    }

    pub fn published_path(&self) -> PathBuf {
        self.canonical_parent.join(&self.child_name)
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

pub trait GenerationExecutor: Send + Sync {
    fn execute(
        &self,
        plan: &GenerationPlan,
        staging_root: &Path,
        context: &JobExecutionContext,
    ) -> Result<GenerationExecution, AdapterFailure>;
}

impl<F> GenerationExecutor for F
where
    F: Fn(
            &GenerationPlan,
            &Path,
            &JobExecutionContext,
        ) -> Result<GenerationExecution, AdapterFailure>
        + Send
        + Sync,
{
    fn execute(
        &self,
        plan: &GenerationPlan,
        staging_root: &Path,
        context: &JobExecutionContext,
    ) -> Result<GenerationExecution, AdapterFailure> {
        self(plan, staging_root, context)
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

    let execution = match executor.execute(&plan, transaction.staging_root(), context) {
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
        validate_written_outputs(&plan, transaction.staging_root(), &execution.outputs)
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
    // published directory into an apparently failed Job.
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
    let envelope = GenerationResultEnvelopeV1 {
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
        outputs: execution
            .outputs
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
    };
    Ok(AdapterResult {
        private_result: execution.private_result,
        published_session_id: None,
        query_run: None,
        generation_result: Some(envelope),
    })
}

#[derive(Debug)]
struct GenerationOutputTransaction {
    authority: AdapterOutputAuthority,
    parent: File,
    staging_name: String,
    staging_root: PathBuf,
    staging_handle: File,
    staging_identity: rustix::fs::Stat,
    committed: bool,
}

impl GenerationOutputTransaction {
    fn create(authority: AdapterOutputAuthority) -> Result<Self, AdapterFailure> {
        authority.validate_parent()?;
        require_missing(&authority)?;
        let parent = authority.open_parent()?;
        let staging_name = staging_name(&authority);
        rustix::fs::mkdirat(&parent, staging_name.as_str(), Mode::from_raw_mode(0o700)).map_err(
            |error| {
                if error == rustix::io::Errno::EXIST {
                    AdapterFailure::new("stagingConflict", "outputStaging")
                } else {
                    directory_failure(error)
                }
            },
        )?;
        let staging_root = authority.canonical_parent.join(&staging_name);
        let staging_identity =
            rustix::fs::statat(&parent, staging_name.as_str(), AtFlags::SYMLINK_NOFOLLOW)
                .map_err(|_| AdapterFailure::new("cleanupFailed", "outputStaging"))?;
        let staging_handle = match rustix::fs::openat(
            &parent,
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
            staging_root,
            staging_handle,
            staging_identity,
            committed: false,
        })
    }

    fn staging_root(&self) -> &Path {
        &self.staging_root
    }

    fn validate(&self) -> Result<(), AdapterFailure> {
        self.authority.validate_parent()?;
        let actual = rustix::fs::statat(
            &self.parent,
            self.staging_name.as_str(),
            AtFlags::SYMLINK_NOFOLLOW,
        )
        .map_err(|_| changed_destination())?;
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
                if error == rustix::io::Errno::EXIST {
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
        Err(_) => AdapterFailure::new("cleanupFailed", "outputStaging"),
    }
}

fn validate_written_outputs(
    plan: &GenerationPlan,
    root: &Path,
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

fn validate_exact_output_roots(root: &Path, plan: &GenerationPlan) -> Result<(), AdapterFailure> {
    let root = File::from(
        rustix::fs::open(
            root,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(directory_failure)?,
    );
    let roots = plan
        .outputs
        .iter()
        .map(|output| output.relative_output_path.as_str())
        .collect::<Vec<_>>();
    let mut remaining = MAX_CLEANUP_ENTRIES;
    validate_exact_output_directory(&root, "", &roots, 0, &mut remaining)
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
    let mut entries = rustix::fs::Dir::read_from(directory).map_err(directory_failure)?;
    while let Some(entry) = entries.read() {
        let entry = entry.map_err(directory_failure)?;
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
            .map_err(directory_failure)?;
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
            .map_err(directory_failure)?,
        );
        let held = rustix::fs::fstat(&child).map_err(directory_failure)?;
        if !same_directory(&observed, &held) {
            return Err(changed_destination());
        }
        validate_exact_output_directory(&child, &relative, roots, depth + 1, remaining)?;
    }
    Ok(())
}

fn validate_output_tree(
    root: &Path,
    relative: &str,
    target_shape: InspectionTargetShapeV1,
    expected_bytes: u64,
    remaining: &mut usize,
) -> Result<(), AdapterFailure> {
    let path = root.join(relative);
    let observed = rustix::fs::stat(&path).map_err(directory_failure)?;
    let kind = rustix::fs::FileType::from_raw_mode(observed.st_mode);
    let expects_file = target_shape == InspectionTargetShapeV1::File;
    if (expects_file && kind != rustix::fs::FileType::RegularFile)
        || (!expects_file && kind != rustix::fs::FileType::Directory)
    {
        return Err(AdapterFailure::new(
            "outputTypeMismatch",
            "generationOutput",
        ));
    }
    let flags = OFlags::RDONLY
        | OFlags::NOFOLLOW
        | OFlags::CLOEXEC
        | if kind == rustix::fs::FileType::Directory {
            OFlags::DIRECTORY
        } else {
            OFlags::empty()
        };
    let handle =
        File::from(rustix::fs::open(&path, flags, Mode::empty()).map_err(directory_failure)?);
    let held = rustix::fs::fstat(&handle).map_err(directory_failure)?;
    if observed.st_dev != held.st_dev
        || observed.st_ino != held.st_ino
        || rustix::fs::FileType::from_raw_mode(held.st_mode) != kind
    {
        return Err(changed_destination());
    }
    let actual_bytes = if kind == rustix::fs::FileType::RegularFile {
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
    let mut entries = rustix::fs::Dir::read_from(directory).map_err(directory_failure)?;
    while let Some(entry) = entries.read() {
        let entry = entry.map_err(directory_failure)?;
        let name = entry.file_name();
        if name.to_bytes() == b"." || name.to_bytes() == b".." {
            continue;
        }
        *remaining = remaining
            .checked_sub(1)
            .ok_or_else(|| AdapterFailure::new("outputEntriesExceeded", "generationOutput"))?;
        let observed = rustix::fs::statat(directory, name, AtFlags::SYMLINK_NOFOLLOW)
            .map_err(directory_failure)?;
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
                    .map_err(directory_failure)?,
                );
                let held = rustix::fs::fstat(&child).map_err(directory_failure)?;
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

fn validate_contained_path(root: &Path, relative: &str) -> Result<(), AdapterFailure> {
    if !valid_generation_relative_path_v1(relative) {
        return Err(invalid("generationOutputPath"));
    }
    let mut path = root.to_path_buf();
    for component in Path::new(relative).components() {
        let Component::Normal(component) = component else {
            return Err(invalid("generationOutputPath"));
        };
        path.push(component);
        let metadata = fs::symlink_metadata(&path)
            .map_err(|_| AdapterFailure::new("missingOutput", "generationOutput"))?;
        if metadata.file_type().is_symlink() {
            return Err(AdapterFailure::new("symlinkOutput", "generationOutput"));
        }
    }
    let canonical_root = root.canonicalize().map_err(directory_failure)?;
    let canonical = path.canonicalize().map_err(directory_failure)?;
    if canonical_root != root || !canonical.starts_with(root) {
        return Err(changed_destination());
    }
    Ok(())
}

fn clean_directory_contents(
    directory: &File,
    depth: usize,
    remaining: &mut usize,
) -> Result<(), AdapterFailure> {
    if depth > MAX_CLEANUP_DEPTH {
        return Err(AdapterFailure::new("cleanupFailed", "outputDepth"));
    }
    let mut entries = rustix::fs::Dir::read_from(directory).map_err(directory_failure)?;
    while let Some(entry) = entries.read() {
        let entry = entry.map_err(directory_failure)?;
        let name = entry.file_name();
        if name.to_bytes() == b"." || name.to_bytes() == b".." {
            continue;
        }
        *remaining = remaining
            .checked_sub(1)
            .ok_or_else(|| AdapterFailure::new("cleanupFailed", "outputEntries"))?;
        let observed = rustix::fs::statat(directory, name, AtFlags::SYMLINK_NOFOLLOW)
            .map_err(directory_failure)?;
        if rustix::fs::FileType::from_raw_mode(observed.st_mode) == rustix::fs::FileType::Directory
        {
            let child = File::from(
                rustix::fs::openat(
                    directory,
                    name,
                    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(directory_failure)?,
            );
            let held = rustix::fs::fstat(&child).map_err(directory_failure)?;
            if !same_directory(&observed, &held) {
                return Err(changed_destination());
            }
            clean_directory_contents(&child, depth + 1, remaining)?;
            remove_matching_empty_directory(directory, name, &held)?;
        } else {
            rustix::fs::unlinkat(directory, name, AtFlags::empty()).map_err(directory_failure)?;
        }
    }
    Ok(())
}

fn remove_matching_empty_directory(
    parent: &File,
    name: impl rustix::path::Arg + Copy,
    expected: &rustix::fs::Stat,
) -> Result<(), AdapterFailure> {
    let current = rustix::fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)
        .map_err(|_| changed_destination())?;
    if !same_directory(expected, &current) {
        return Err(changed_destination());
    }
    rustix::fs::unlinkat(parent, name, AtFlags::REMOVEDIR).map_err(directory_failure)
}

fn require_missing(authority: &AdapterOutputAuthority) -> Result<(), AdapterFailure> {
    let parent = authority.open_parent()?;
    match rustix::fs::statat(
        &parent,
        authority.child_name.as_str(),
        AtFlags::SYMLINK_NOFOLLOW,
    ) {
        Ok(_) => Err(name_conflict()),
        Err(rustix::io::Errno::NOENT) => Ok(()),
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

fn directory_failure(_error: impl std::fmt::Display) -> AdapterFailure {
    AdapterFailure::new("directoryUnavailable", "outputDirectory")
}

fn changed_destination() -> AdapterFailure {
    AdapterFailure::new("destinationChanged", "outputDirectory")
}

fn name_conflict() -> AdapterFailure {
    AdapterFailure::new("nameConflict", "outputChild")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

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
            canonical_parent,
            parent_device: metadata.dev(),
            parent_inode: metadata.ino(),
            child_name: format!("generated-{suffix}"),
        }
    }

    #[test]
    fn staging_is_hidden_private_and_publication_is_one_no_replace_rename() {
        let parent = tempfile::tempdir().unwrap();
        let authority = authority(parent.path(), "publish");
        let mut transaction = GenerationOutputTransaction::create(authority.clone()).unwrap();
        assert!(transaction.staging_name.starts_with(".prisena-generating-"));
        assert_eq!(
            transaction
                .staging_root
                .metadata()
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        fs::write(transaction.staging_root.join("output.parquet"), b"data").unwrap();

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
        assert!(!transaction.staging_root.exists());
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
        fs::write(transaction.staging_root.join("partial"), b"partial").unwrap();
        let staging = transaction.staging_root.clone();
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
        fs::write(transaction.staging_root.join("ours"), b"ours").unwrap();
        fs::create_dir(authority.published_path()).unwrap();
        fs::write(authority.published_path().join("theirs"), b"theirs").unwrap();
        let staging = transaction.staging_root.clone();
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
    fn output_validation_rejects_undeclared_staging_members() {
        let parent = tempfile::tempdir().unwrap();
        let authority = authority(parent.path(), "unexpected");
        let transaction = GenerationOutputTransaction::create(authority).unwrap();
        fs::write(transaction.staging_root.join("output.parquet"), b"data").unwrap();
        fs::write(transaction.staging_root.join("extra.tmp"), b"extra").unwrap();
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
            validate_written_outputs(&plan, transaction.staging_root(), &written).unwrap_err();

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
            transaction.staging_root.join("output.parquet"),
        )
        .unwrap();

        let failure =
            validate_contained_path(transaction.staging_root(), "output.parquet").unwrap_err();

        assert_eq!(failure.code, "symlinkOutput");
    }

    #[test]
    fn output_tree_validation_rejects_wrong_size_type_and_nested_symlink() {
        let parent = tempfile::tempdir().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        let authority = authority(parent.path(), "tree");
        let transaction = GenerationOutputTransaction::create(authority).unwrap();
        let output = transaction.staging_root.join("parquet/region.parquet");
        fs::create_dir_all(output.parent().unwrap()).unwrap();
        fs::write(&output, b"data").unwrap();
        let mut remaining = MAX_CLEANUP_ENTRIES;
        let wrong_size = validate_output_tree(
            transaction.staging_root(),
            "parquet/region.parquet",
            InspectionTargetShapeV1::File,
            5,
            &mut remaining,
        )
        .unwrap_err();
        assert_eq!(wrong_size.code, "outputSizeMismatch");

        let tree = transaction.staging_root.join("parquet/nation.parquet");
        fs::create_dir_all(&tree).unwrap();
        fs::write(tree.join("data.parquet"), b"data").unwrap();
        let mut remaining = MAX_CLEANUP_ENTRIES;
        let wrong_type = validate_output_tree(
            transaction.staging_root(),
            "parquet/nation.parquet",
            InspectionTargetShapeV1::File,
            4,
            &mut remaining,
        )
        .unwrap_err();
        assert_eq!(wrong_type.code, "outputTypeMismatch");

        // Directory-shaped outputs are walked member by member; a nested
        // symlink is never followed into or counted.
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
    fn replacing_the_selected_parent_invalidates_the_authority() {
        let outer = tempfile::tempdir().unwrap();
        let selected = outer.path().join("selected");
        fs::create_dir(&selected).unwrap();
        let authority = authority(&selected, "parent");
        fs::rename(&selected, outer.path().join("old-selected")).unwrap();
        fs::create_dir(&selected).unwrap();

        let failure = GenerationOutputTransaction::create(authority).unwrap_err();

        assert_eq!(failure.code, "destinationChanged");
        assert_eq!(fs::read_dir(&selected).unwrap().count(), 0);
    }

    #[test]
    fn delegated_parent_preserves_native_path_bytes() {
        let outer = tempfile::tempdir().unwrap();
        let selected = outer.path().join("输出-Δ");
        fs::create_dir(&selected).unwrap();
        let canonical = selected.canonicalize().unwrap();
        let metadata = canonical.metadata().unwrap();
        let wire = DelegatedOutputAuthority {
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
        };

        let decoded = AdapterOutputAuthority::decode(
            wire,
            "window-1",
            "generation-native-path",
            "test.worker",
            "epoch-1",
            "parquet.writer",
            "parquet.generate",
        )
        .unwrap();

        assert_eq!(decoded.canonical_parent, canonical);
        let transaction = GenerationOutputTransaction::create(decoded).unwrap();
        assert!(transaction.staging_root.exists());
    }
}
