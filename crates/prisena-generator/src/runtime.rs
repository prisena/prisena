//! Window-owned generation with one process-wide worker and exclusive publication.

use crate::{
    GenerationError, GenerationObserver, GenerationSpec, JavaRuntime, OrcRuntime, OutputFormat,
    ScaleFactor, TpchTable, WriterProgress, WrittenTarget,
};
use rustix::fs::{AtFlags, Mode, OFlags, RenameFlags};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

type Result<T> = std::result::Result<T, GenerationError>;
type Executor = dyn Fn(
        &GenerationSpec,
        &Path,
        &Path,
        Option<&JavaRuntime>,
        Option<&OrcRuntime>,
        &dyn GenerationObserver,
    ) -> Result<Vec<WrittenTarget>>
    + Send
    + Sync;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationDirectory {
    pub directory_id: String,
    pub display_path: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GenerationPhase {
    Preparing,
    Generating,
    Finalizing,
    Completed,
    Canceling,
    Canceled,
    Failed,
}

impl GenerationPhase {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Canceled | Self::Failed)
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedOutput {
    pub output_id: String,
    pub table: TpchTable,
    pub format: OutputFormat,
    pub row_count: u64,
    pub bytes: u64,
    pub display_path: String,
    pub target_kind: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationSnapshot {
    pub job_id: String,
    pub phase: GenerationPhase,
    pub scale_factor: ScaleFactor,
    pub tables: Vec<TpchTable>,
    pub formats: Vec<OutputFormat>,
    pub format_options: crate::FormatOptions,
    pub directory_name: String,
    pub destination_display_path: String,
    pub current_table: Option<TpchTable>,
    pub current_format: Option<OutputFormat>,
    pub rows_written: u64,
    pub completed_outputs: u32,
    pub total_outputs: u32,
    pub outputs: Vec<GeneratedOutput>,
    pub error: Option<GenerationError>,
}

/// This input contains references, never a renderer-supplied filesystem path.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum GenerationDestination {
    Workspace {
        #[serde(rename = "rootId")]
        root_id: String,
    },
    Selected {
        #[serde(rename = "directoryId")]
        directory_id: String,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartGenerationRequest {
    pub destination: GenerationDestination,
    pub directory_name: String,
    pub scale_factor: ScaleFactor,
    pub tables: Vec<TpchTable>,
    pub formats: Vec<OutputFormat>,
    #[serde(default)]
    pub format_options: crate::FormatOptions,
}

/// Native-only output authority. The picker or the exact local Root resolves
/// this value; no serialized path can construct it across the command seam.
#[derive(Clone)]
pub struct OutputDirectoryAuthorization {
    path: PathBuf,
    handle: Arc<File>,
    identity: (u64, u64),
}

impl OutputDirectoryAuthorization {
    pub fn new(path: PathBuf) -> Result<Self> {
        let metadata = fs::symlink_metadata(&path).map_err(directory_error)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(GenerationError::new(
                "directoryUnavailable",
                "Select a real local directory, not a symbolic link.",
            ));
        }
        let path = path.canonicalize().map_err(directory_error)?;
        let fd = rustix::fs::open(
            &path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(directory_error)?;
        let handle = Arc::new(File::from(fd));
        let metadata = handle.metadata().map_err(directory_error)?;
        let result = Self {
            path,
            handle,
            identity: (metadata.dev(), metadata.ino()),
        };
        result.validate()?;
        Ok(result)
    }

    fn validate(&self) -> Result<()> {
        let metadata = fs::symlink_metadata(&self.path).map_err(|_| changed_directory())?;
        if !metadata.is_dir()
            || metadata.file_type().is_symlink()
            || (metadata.dev(), metadata.ino()) != self.identity
            || self.path.canonicalize().map_err(|_| changed_directory())? != self.path
        {
            return Err(changed_directory());
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct GeneratorRuntime {
    registry: Arc<Mutex<Registry>>,
    execute: Arc<Executor>,
}

#[derive(Default)]
struct Registry {
    windows: BTreeMap<String, WindowState>,
    // Native Window labels are never reused. Revocation outlives the Window's
    // retained job so a picker/start already queued on a worker cannot revive it.
    closed_owners: BTreeSet<String>,
    active: Option<String>,
    java: Option<JavaRuntime>,
    orc: Option<OrcRuntime>,
    shutting_down: bool,
}

#[derive(Default)]
struct WindowState {
    selected_directory: Option<(String, OutputDirectoryAuthorization)>,
    job: Option<Arc<Job>>,
}

struct Job {
    inner: Mutex<JobState>,
    canceled: AtomicBool,
}

struct JobState {
    snapshot: GenerationSnapshot,
    owner_alive: bool,
    published_path: Option<PathBuf>,
    targets: BTreeMap<String, ResolvedGeneratedTarget>,
}

#[derive(Clone, Debug)]
pub struct ResolvedGeneratedTarget {
    pub format: OutputFormat,
    pub path: PathBuf,
    pub output_root: PathBuf,
}

impl GenerationObserver for Job {
    fn checkpoint(&self) -> Result<()> {
        if self.canceled.load(Ordering::Acquire) {
            Err(canceled())
        } else {
            Ok(())
        }
    }

    fn update(&self, progress: WriterProgress) {
        let mut state = lock(&self.inner);
        if state.snapshot.phase.is_terminal() {
            return;
        }
        if !self.canceled.load(Ordering::Acquire) {
            state.snapshot.phase = GenerationPhase::Generating;
        }
        state.snapshot.current_table = Some(progress.table);
        state.snapshot.current_format = Some(progress.format);
        state.snapshot.rows_written = progress.rows_written;
        state.snapshot.completed_outputs =
            progress.completed_outputs.min(state.snapshot.total_outputs);
    }
}

impl Default for GeneratorRuntime {
    fn default() -> Self {
        Self::new(None)
    }
}

impl GeneratorRuntime {
    pub fn new(java: Option<JavaRuntime>) -> Self {
        Self {
            registry: Arc::new(Mutex::new(Registry {
                java,
                ..Registry::default()
            })),
            execute: Arc::new(crate::generate),
        }
    }

    pub fn configure_java(&self, java: JavaRuntime) {
        lock(&self.registry).java = Some(java);
    }

    pub fn configure_orc(&self, orc: OrcRuntime) {
        lock(&self.registry).orc = Some(orc);
    }

    pub fn select_directory(&self, owner: &str, path: PathBuf) -> Result<GenerationDirectory> {
        let directory = OutputDirectoryAuthorization::new(path)?;
        let directory_id = random_id("output-directory")?;
        let result = GenerationDirectory {
            directory_id: directory_id.clone(),
            display_path: directory.path.display().to_string(),
        };
        let mut registry = lock(&self.registry);
        admit_owner(&registry, owner)?;
        registry
            .windows
            .entry(owner.to_owned())
            .or_default()
            .selected_directory = Some((directory_id, directory));
        Ok(result)
    }

    pub fn selected_directory(
        &self,
        owner: &str,
        directory_id: &str,
    ) -> Result<OutputDirectoryAuthorization> {
        let registry = lock(&self.registry);
        admit_owner(&registry, owner)?;
        let directory = registry
            .windows
            .get(owner)
            .and_then(|window| window.selected_directory.as_ref())
            .filter(|(id, _)| id == directory_id)
            .map(|(_, directory)| directory.clone())
            .ok_or_else(|| {
                GenerationError::new(
                    "notFound",
                    "Select an output directory in this Window again.",
                )
            })?;
        directory.validate()?;
        Ok(directory)
    }

    pub fn state(&self, owner: &str) -> Option<GenerationSnapshot> {
        lock(&self.registry)
            .windows
            .get(owner)
            .and_then(|window| window.job.as_ref())
            .map(|job| lock(&job.inner).snapshot.clone())
    }

    pub fn start(
        &self,
        owner: &str,
        spec: GenerationSpec,
        directory_name: String,
        directory: OutputDirectoryAuthorization,
    ) -> Result<GenerationSnapshot> {
        spec.validate()?;
        validate_directory_name(&directory_name)?;
        directory.validate()?;
        require_missing(&directory, &directory_name)?;
        let mut registry = lock(&self.registry);
        admit_owner(&registry, owner)?;
        if registry.active.is_some() {
            return Err(GenerationError::new(
                "busy",
                "Another generation is still running. Wait for it to finish or cancel it.",
            ));
        }
        let java = registry.java.clone();
        let orc = registry.orc.clone();
        if spec.formats.contains(&OutputFormat::Hudi)
            && !java
                .as_ref()
                .is_some_and(|runtime| runtime.java.is_file() && runtime.helper_jar.is_file())
        {
            return Err(GenerationError::new(
                "runtimeUnavailable",
                "The bundled generation environment is missing. Rebuild or reinstall Prisena with its generator resources.",
            ));
        }
        if spec.formats.contains(&OutputFormat::Orc)
            && !orc.as_ref().is_some_and(|runtime| runtime.writer.is_file())
        {
            return Err(GenerationError::new(
                "runtimeUnavailable",
                "The bundled ORC generation environment is missing. Rebuild or reinstall Prisena with its ORC resources.",
            ));
        }
        let job_id = random_id("generation")?;
        let snapshot = GenerationSnapshot {
            job_id: job_id.clone(),
            phase: GenerationPhase::Preparing,
            scale_factor: spec.scale_factor,
            tables: spec.tables.clone(),
            formats: spec.formats.clone(),
            format_options: spec.format_options.clone(),
            directory_name: directory_name.clone(),
            destination_display_path: directory.path.join(&directory_name).display().to_string(),
            current_table: None,
            current_format: None,
            rows_written: 0,
            completed_outputs: 0,
            total_outputs: (spec.tables.len() * spec.formats.len()) as u32,
            outputs: Vec::new(),
            error: None,
        };
        let job = Arc::new(Job {
            inner: Mutex::new(JobState {
                snapshot: snapshot.clone(),
                owner_alive: true,
                published_path: None,
                targets: BTreeMap::new(),
            }),
            canceled: AtomicBool::new(false),
        });
        registry.active = Some(job_id.clone());
        registry.windows.entry(owner.to_owned()).or_default().job = Some(Arc::clone(&job));
        let runtime = self.clone();
        let thread_job = Arc::clone(&job);
        let spawn = std::thread::Builder::new()
            .name("prisena-generator".into())
            .spawn(move || {
                runtime.run(thread_job, spec, directory_name, directory, java, orc);
            });
        if let Err(error) = spawn {
            registry.active = None;
            let mut state = lock(&job.inner);
            state.snapshot.phase = GenerationPhase::Failed;
            state.snapshot.error = Some(GenerationError::new(
                "writeFailed",
                format!("Could not start the generator: {error}"),
            ));
            return Err(state.snapshot.error.clone().expect("failure assigned"));
        }
        Ok(snapshot)
    }

    pub fn cancel(&self, owner: &str, job_id: &str) -> Result<GenerationSnapshot> {
        let job = self.job(owner, job_id)?;
        let mut state = lock(&job.inner);
        if !state.snapshot.phase.is_terminal() {
            job.canceled.store(true, Ordering::Release);
            state.snapshot.phase = GenerationPhase::Canceling;
        }
        Ok(state.snapshot.clone())
    }

    /// Fence admission synchronously when native close is requested, including
    /// when an authorized start/picker has not reached this registry yet.
    /// Keep an active job observable as Canceling until the worker drains.
    pub fn begin_close_window(&self, owner: &str) -> bool {
        let mut registry = lock(&self.registry);
        registry.closed_owners.insert(owner.to_owned());
        registry
            .windows
            .get(owner)
            .and_then(|window| window.job.as_ref())
            .is_some_and(|job| revoke_job(job))
    }

    pub fn close_window(&self, owner: &str) {
        self.begin_close_window(owner);
        lock(&self.registry).windows.remove(owner);
    }

    /// Used on a blocking worker before the native Window actually disappears.
    pub fn drain_window(&self, owner: &str) {
        self.begin_close_window(owner);
        let job = lock(&self.registry)
            .windows
            .get(owner)
            .and_then(|window| window.job.clone());
        if let Some(job) = job {
            while !lock(&job.inner).snapshot.phase.is_terminal() {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        self.close_window(owner);
    }

    pub fn has_active_generation(&self) -> bool {
        lock(&self.registry).active.is_some()
    }

    /// Called synchronously for every native ExitRequested event. The result
    /// elects at most one off-thread drainer; even an idle exit revokes future
    /// admission before a delayed start or picker completion can arrive.
    pub fn begin_shutdown(&self) -> bool {
        let mut registry = lock(&self.registry);
        let first_request = !registry.shutting_down;
        registry.shutting_down = true;
        let owners = registry.windows.keys().cloned().collect::<Vec<_>>();
        registry.closed_owners.extend(owners);
        for window in registry.windows.values() {
            if let Some(job) = &window.job {
                revoke_job(job);
            }
        }
        first_request && registry.active.is_some()
    }

    /// Normal application quit drains helpers/staging and admits no new work.
    /// The desktop adapter must call this off its event thread.
    pub fn shutdown(&self) {
        self.begin_shutdown();
        let owners = lock(&self.registry)
            .windows
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        for owner in owners {
            self.drain_window(&owner);
        }
        while self.has_active_generation() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// Resolve an exact published result owned by this Window. No output path
    /// or format discriminator comes from the renderer.
    pub fn target(
        &self,
        owner: &str,
        job_id: &str,
        output_id: &str,
    ) -> Result<ResolvedGeneratedTarget> {
        let job = self.job(owner, job_id)?;
        let state = lock(&job.inner);
        if state.snapshot.phase != GenerationPhase::Completed {
            return Err(unpublished());
        }
        let target = state.targets.get(output_id).ok_or_else(unpublished)?;
        let path = &target.path;
        let root = state.published_path.as_ref().ok_or_else(unpublished)?;
        let root_canonical = root.canonicalize().map_err(directory_error)?;
        let canonical = path.canonicalize().map_err(directory_error)?;
        if &root_canonical != root
            || !canonical.starts_with(root)
            || fs::symlink_metadata(path)
                .map_err(directory_error)?
                .file_type()
                .is_symlink()
        {
            return Err(GenerationError::new(
                "destinationChanged",
                "The generated target's location changed. Open it through the ordinary picker.",
            ));
        }
        let output_root = target.output_root.canonicalize().map_err(directory_error)?;
        if output_root != target.output_root
            || !output_root.starts_with(root)
            || !canonical.starts_with(&output_root)
        {
            return Err(changed_directory());
        }
        Ok(ResolvedGeneratedTarget {
            format: target.format,
            path: canonical,
            output_root,
        })
    }

    pub fn published_directory(&self, owner: &str, job_id: &str) -> Result<PathBuf> {
        let job = self.job(owner, job_id)?;
        let state = lock(&job.inner);
        if state.snapshot.phase != GenerationPhase::Completed {
            return Err(unpublished());
        }
        let path = state.published_path.as_ref().ok_or_else(unpublished)?;
        if path.canonicalize().map_err(directory_error)? != *path || !path.is_dir() {
            return Err(changed_directory());
        }
        Ok(path.clone())
    }

    fn job(&self, owner: &str, job_id: &str) -> Result<Arc<Job>> {
        let registry = lock(&self.registry);
        admit_owner(&registry, owner)?;
        registry
            .windows
            .get(owner)
            .and_then(|window| window.job.as_ref())
            .filter(|job| lock(&job.inner).snapshot.job_id == job_id)
            .cloned()
            .ok_or_else(|| {
                GenerationError::new(
                    "notFound",
                    "This generation is no longer available in this Window.",
                )
            })
    }

    fn run(
        &self,
        job: Arc<Job>,
        spec: GenerationSpec,
        name: String,
        directory: OutputDirectoryAuthorization,
        java: Option<JavaRuntime>,
        orc: Option<OrcRuntime>,
    ) {
        let mut staging = None;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<()> {
            job.checkpoint()?;
            let owned = StagingDirectory::create(directory, &name)?;
            staging = Some(owned);
            let owned = staging.as_mut().expect("staging assigned");
            owned.validate()?;
            let written = (self.execute)(
                &spec,
                &owned.path,
                &owned.published,
                java.as_ref(),
                orc.as_ref(),
                job.as_ref(),
            )?;
            job.checkpoint()?;
            validate_written(&spec, &owned.path, &written)?;
            let mut state = lock(&job.inner);
            if !state.owner_alive || job.canceled.load(Ordering::Acquire) {
                return Err(canceled());
            }
            state.snapshot.phase = GenerationPhase::Finalizing;
            // Cancellation and Window destruction contend for this same claim.
            // Once the exclusive rename wins, the completed output is user-owned.
            owned.publish()?;
            state.targets.clear();
            state.snapshot.outputs = written
                .into_iter()
                .enumerate()
                .map(|(index, output)| {
                    let output_id = format!("{}/output-{index}", state.snapshot.job_id);
                    state.targets.insert(
                        output_id.clone(),
                        ResolvedGeneratedTarget {
                            format: output.format,
                            path: owned.published.join(output.open_relative_path),
                            output_root: owned.published.join(&output.relative_path),
                        },
                    );
                    GeneratedOutput {
                        output_id,
                        table: output.table,
                        format: output.format,
                        row_count: output.row_count,
                        bytes: output.byte_count,
                        display_path: owned
                            .published
                            .join(output.relative_path)
                            .display()
                            .to_string(),
                        target_kind: output.format.target_kind().to_owned(),
                    }
                })
                .collect();
            state.published_path = Some(owned.published.clone());
            state.snapshot.completed_outputs = state.snapshot.total_outputs;
            state.snapshot.phase = GenerationPhase::Completed;
            Ok(())
        }))
        .unwrap_or_else(|_| {
            Err(GenerationError::new(
                "writeFailed",
                "The generator stopped unexpectedly before publishing its output.",
            ))
        });

        if let Err(mut error) = result {
            if let Some(staging) = &staging
                && let Err(cleanup) = staging.cleanup()
            {
                error = GenerationError::new(
                    "cleanupFailed",
                    format!(
                        "{} Temporary output could not be removed: {}",
                        error.message, cleanup.message
                    ),
                );
            }
            let mut state = lock(&job.inner);
            state.snapshot.phase = if error.code == "canceled" {
                GenerationPhase::Canceled
            } else {
                GenerationPhase::Failed
            };
            state.snapshot.error =
                (state.snapshot.phase == GenerationPhase::Failed).then_some(error);
            state.snapshot.outputs.clear();
            state.targets.clear();
        }
        let job_id = lock(&job.inner).snapshot.job_id.clone();
        let mut registry = lock(&self.registry);
        if registry.active.as_deref() == Some(&job_id) {
            registry.active = None;
        }
    }
}

fn admit_owner(registry: &Registry, owner: &str) -> Result<()> {
    if registry.shutting_down {
        return Err(GenerationError::new(
            "busy",
            "Prisena is quitting. Generation is no longer available.",
        ));
    }
    if registry.closed_owners.contains(owner) {
        return Err(GenerationError::new(
            "notFound",
            "This Window is closing. Generation is no longer available.",
        ));
    }
    Ok(())
}

fn revoke_job(job: &Job) -> bool {
    let mut state = lock(&job.inner);
    state.owner_alive = false;
    if state.snapshot.phase.is_terminal() {
        return false;
    }
    job.canceled.store(true, Ordering::Release);
    state.snapshot.phase = GenerationPhase::Canceling;
    true
}

struct StagingDirectory {
    parent: OutputDirectoryAuthorization,
    name: String,
    path: PathBuf,
    published: PathBuf,
    published_name: String,
    identity: rustix::fs::Stat,
    handle: File,
    committed: bool,
}

impl StagingDirectory {
    fn create(parent: OutputDirectoryAuthorization, published_name: &str) -> Result<Self> {
        Self::create_with_open(parent, published_name, |parent, name| {
            rustix::fs::openat(
                parent,
                name,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map(File::from)
            .map_err(directory_error)
        })
    }

    fn create_with_open(
        parent: OutputDirectoryAuthorization,
        published_name: &str,
        open: impl FnOnce(&File, &str) -> Result<File>,
    ) -> Result<Self> {
        parent.validate()?;
        require_missing(&parent, published_name)?;
        let name = format!(".{}", random_id("prisena-generating")?);
        rustix::fs::mkdirat(
            parent.handle.as_ref(),
            name.as_str(),
            Mode::from_raw_mode(0o700),
        )
        .map_err(directory_error)?;
        let path = parent.path.join(&name);
        // statat does not allocate another descriptor. From this point every
        // fallible open/fstat either removes this still-empty owned directory
        // or explicitly reports cleanupFailed instead of forgetting creation.
        let identity = rustix::fs::statat(
            parent.handle.as_ref(),
            name.as_str(),
            AtFlags::SYMLINK_NOFOLLOW,
        )
        .map_err(|error| {
            GenerationError::new(
                "cleanupFailed",
                format!(
                    "Created temporary output at {} but could not verify it for cleanup: {error}",
                    path.display()
                ),
            )
        })?;
        let opened = open(parent.handle.as_ref(), name.as_str()).and_then(|handle| {
            let actual = rustix::fs::fstat(&handle).map_err(directory_error)?;
            if !same_directory(&identity, &actual) {
                return Err(changed_directory());
            }
            Ok(handle)
        });
        let handle = match opened {
            Ok(handle) => handle,
            Err(error) => {
                return match remove_matching_empty_directory(
                    parent.handle.as_ref(),
                    &name,
                    &identity,
                ) {
                    Ok(()) => Err(error),
                    Err(cleanup) => Err(GenerationError::new(
                        "cleanupFailed",
                        format!(
                            "{} Temporary output at {} could not be removed: {}",
                            error.message,
                            path.display(),
                            cleanup.message
                        ),
                    )),
                };
            }
        };
        Ok(Self {
            published: parent.path.join(published_name),
            parent,
            name,
            path,
            published_name: published_name.to_owned(),
            identity,
            handle,
            committed: false,
        })
    }

    fn validate(&self) -> Result<()> {
        self.parent.validate()?;
        let actual = rustix::fs::statat(
            self.parent.handle.as_ref(),
            self.name.as_str(),
            AtFlags::SYMLINK_NOFOLLOW,
        )
        .map_err(|_| changed_directory())?;
        if !same_directory(&self.identity, &actual) {
            return Err(changed_directory());
        }
        Ok(())
    }

    fn publish(&mut self) -> Result<()> {
        self.validate()?;
        rustix::fs::renameat_with(
            self.parent.handle.as_ref(),
            self.name.as_str(),
            self.parent.handle.as_ref(),
            self.published_name.as_str(),
            RenameFlags::NOREPLACE,
        )
        .map_err(|error| {
            if error == rustix::io::Errno::EXIST {
                name_conflict()
            } else {
                directory_error(error)
            }
        })?;
        self.committed = true;
        Ok(())
    }

    fn cleanup(&self) -> Result<()> {
        self.cleanup_after_validation(|| {})
    }

    fn cleanup_after_validation(&self, after_validation: impl FnOnce()) -> Result<()> {
        if self.committed {
            return Ok(());
        }
        self.validate()?;
        after_validation();
        // Walk the retained directory, never reopen the mutable staging path.
        // Replacing its name cannot redirect recursive deletion elsewhere.
        let mut remaining = 200_000;
        clean_directory_contents(&self.handle, 0, &mut remaining)?;
        remove_matching_empty_directory(self.parent.handle.as_ref(), &self.name, &self.identity)
    }
}

fn same_directory(expected: &rustix::fs::Stat, actual: &rustix::fs::Stat) -> bool {
    expected.st_dev == actual.st_dev
        && expected.st_ino == actual.st_ino
        && rustix::fs::FileType::from_raw_mode(actual.st_mode) == rustix::fs::FileType::Directory
}

fn remove_matching_empty_directory(
    parent: &File,
    name: impl rustix::path::Arg + Copy,
    expected: &rustix::fs::Stat,
) -> Result<()> {
    let current = rustix::fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)
        .map_err(|_| changed_directory())?;
    if !same_directory(expected, &current) {
        return Err(changed_directory());
    }
    // This operation removes only an empty directory entry; it never walks
    // a substituted name or follows a link to its target.
    rustix::fs::unlinkat(parent, name, AtFlags::REMOVEDIR).map_err(directory_error)
}

fn clean_directory_contents(directory: &File, depth: usize, remaining: &mut usize) -> Result<()> {
    if depth > 64 {
        return Err(GenerationError::new(
            "cleanupFailed",
            "Temporary output exceeded the cleanup depth bound.",
        ));
    }
    let mut entries = rustix::fs::Dir::read_from(directory).map_err(directory_error)?;
    while let Some(entry) = entries.read() {
        let entry = entry.map_err(directory_error)?;
        let name = entry.file_name();
        if name.to_bytes() == b"." || name.to_bytes() == b".." {
            continue;
        }
        *remaining = remaining.checked_sub(1).ok_or_else(|| {
            GenerationError::new(
                "cleanupFailed",
                "Temporary output exceeded the cleanup entry bound.",
            )
        })?;
        let observed = rustix::fs::statat(directory, name, AtFlags::SYMLINK_NOFOLLOW)
            .map_err(directory_error)?;
        if rustix::fs::FileType::from_raw_mode(observed.st_mode) == rustix::fs::FileType::Directory
        {
            let child = File::from(
                rustix::fs::openat(
                    directory,
                    name,
                    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(directory_error)?,
            );
            let held = rustix::fs::fstat(&child).map_err(directory_error)?;
            if !same_directory(&observed, &held) {
                return Err(changed_directory());
            }
            clean_directory_contents(&child, depth + 1, remaining)?;
            remove_matching_empty_directory(directory, name, &held)?;
        } else {
            rustix::fs::unlinkat(directory, name, AtFlags::empty()).map_err(directory_error)?;
        }
    }
    Ok(())
}

pub fn validate_directory_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > 80
        || !name.as_bytes()[0].is_ascii_alphanumeric()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(GenerationError::new(
            "invalidRequest",
            "Use 1–80 letters, digits, dots, underscores or hyphens, starting with a letter or digit.",
        ));
    }
    Ok(())
}

fn validate_written(spec: &GenerationSpec, root: &Path, written: &[WrittenTarget]) -> Result<()> {
    let expected: BTreeSet<_> = spec
        .tables
        .iter()
        .flat_map(|table| spec.formats.iter().map(move |format| (*table, *format)))
        .collect();
    let actual: BTreeSet<_> = written
        .iter()
        .map(|output| (output.table, output.format))
        .collect();
    if actual != expected || written.len() != expected.len() {
        return Err(GenerationError::new(
            "writeFailed",
            "The generator did not finish every selected table and format.",
        ));
    }
    for output in written {
        for path in [&output.relative_path, &output.open_relative_path] {
            if path.as_os_str().is_empty()
                || path
                    .components()
                    .any(|component| !matches!(component, Component::Normal(_)))
            {
                return Err(GenerationError::new(
                    "writeFailed",
                    "A writer returned an invalid output path.",
                ));
            }
            let path = root.join(path);
            let metadata = fs::symlink_metadata(&path).map_err(directory_error)?;
            if metadata.file_type().is_symlink()
                || !path
                    .canonicalize()
                    .map_err(directory_error)?
                    .starts_with(root)
            {
                return Err(GenerationError::new(
                    "writeFailed",
                    "A writer returned an output outside this generation.",
                ));
            }
        }
        if !output.open_relative_path.starts_with(&output.relative_path) {
            return Err(GenerationError::new(
                "writeFailed",
                "A writer returned an unrelated inspection target.",
            ));
        }
    }
    Ok(())
}

fn require_missing(parent: &OutputDirectoryAuthorization, name: &str) -> Result<()> {
    match rustix::fs::statat(parent.handle.as_ref(), name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => Err(name_conflict()),
        Err(rustix::io::Errno::NOENT) => Ok(()),
        Err(error) => Err(directory_error(error)),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn random_id(prefix: &str) -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| {
        GenerationError::new("writeFailed", "Could not allocate a generation identity.")
    })?;
    let suffix: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("{prefix}-{suffix}"))
}

fn directory_error(error: impl fmt::Display) -> GenerationError {
    GenerationError::new(
        "directoryUnavailable",
        format!("Could not access the output directory: {error}"),
    )
}
use std::fmt;

fn changed_directory() -> GenerationError {
    GenerationError::new(
        "destinationChanged",
        "The selected output directory changed. Select it again before generating.",
    )
}
fn name_conflict() -> GenerationError {
    GenerationError::new(
        "nameConflict",
        "That output name already exists. Choose a new name; existing data is never overwritten.",
    )
}
fn canceled() -> GenerationError {
    GenerationError::new("canceled", "Generation canceled.")
}
fn unpublished() -> GenerationError {
    GenerationError::new(
        "notFound",
        "This generated output is not available in the current completed generation.",
    )
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod cleanup_tests;

#[cfg(test)]
mod option_tests;
