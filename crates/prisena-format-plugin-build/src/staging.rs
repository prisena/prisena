//! The orchestrator: one selected plan, one closed source manifest, one atomic
//! active tree, phase-complete receipts and archived reports (ADR-0144).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use prisena_format_plugin_contract::{
    INVENTORY_SCHEMA_V1, MAX_ARTIFACT_FILE_BYTES, PluginInventoryV1, Sha256Digest,
};
use sha2::{Digest, Sha256};

use crate::application::assemble_application;
use crate::executor::{
    AdmissionRequest, BuildExecutor, BuildTrace, BunScriptRequest, CargoBuildRequest, DevServer,
    NativeExecutor,
};
use crate::host_graph::classify_cargo_units;
use crate::identity::{
    digest_json, frontend_inputs_identity, hex_digest, pretty_json, receipt_identity,
    update_length_prefixed, workspace_identity,
};
use crate::model::{
    APPLICATION_BUILD_RECEIPT_SCHEMA_V4, APPLICATION_BUILD_REPORT_SCHEMA_V4,
    ApplicationBuildPlanV4, ApplicationBuildReceiptV4, ArtifactSizeReportV2, BuildArtifactRoleV2,
    BuildArtifactV2, BuildCacheObservationV2, BuildCacheStateV2, BuildExecutionReportV4,
    BuildFailure, BuildFailureCode, BuildPhaseV2, BuildRequest, BuildResourceUsageV2,
    BuildWorkReportV2, BuildWorkStateV2, PreparedFile, PreparedFileContent, PreparedTree,
    ReceiptIdentitiesV4, SourceManifestV2,
};
use crate::plan::{
    FRONTEND_CATALOG_CARGO_PACKAGE, FRONTEND_CATALOG_EXECUTABLE, platform_directory,
    resolve_build_plan,
};
use crate::source_manifest::{collect_source_manifest, plan_inputs};
use crate::tree::{
    ensure_workspace_directory, measure_regular_file, measure_tree, read_small_regular_file,
    remove_path_without_following, replace_active_tree, replace_file, validate_prepared_tree,
    validate_relative_path, verify_macho_architecture, write_new_file, write_or_verify,
    write_prepared_file,
};
use crate::worker::{FORMAT_TREE, RenderedWorkerPackage, build_worker_package};

pub(crate) const ACTIVE_RECEIPT_FILE: &str = "receipt.json";
const MAX_RECEIPT_BYTES: u64 = 32 * 1024 * 1024;
static NEXT_STAGE: AtomicU64 = AtomicU64::new(1);
static NEXT_REPORT: AtomicU64 = AtomicU64::new(1);

/// `staging/active`, the assembled application and their receipts are shared
/// by every build selection in one worktree. Keep a complete phase stable
/// across source collection, activation and application assembly.
struct BuildLock(File);

impl BuildLock {
    fn acquire(repository_root: &Path) -> Result<Self, BuildFailure> {
        let relative = Path::new(".scratch/format-build");
        ensure_workspace_directory(repository_root, relative)?;
        let path = repository_root.join(relative).join(".build.lock");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
            .open(&path)
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "build-lock"))?;
        let metadata = file
            .metadata()
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "build-lock"))?;
        if !metadata.is_file() || metadata.permissions().mode() & 0o7777 != 0o600 {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                "build-lock-type",
            ));
        }
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                "build-lock-acquire",
            ));
        }
        Ok(Self(file))
    }
}

impl Drop for BuildLock {
    fn drop(&mut self) {
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

fn validate_config_source(
    plan: &ApplicationBuildPlanV4,
    source: &SourceManifestV2,
) -> Result<(), BuildFailure> {
    let entry = source
        .entries
        .iter()
        .find(|entry| entry.path == plan.build_config_path)
        .ok_or_else(|| {
            BuildFailure::new(
                BuildFailureCode::SourceInputInvalid,
                "config-not-in-source-manifest",
            )
        })?;
    if entry.sha256 != plan.input_identities.build_config_sha256 {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceChanged,
            "build-config",
        ));
    }
    Ok(())
}

pub(crate) fn next_stage_number() -> u64 {
    NEXT_STAGE.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Copy)]
struct UsageSnapshot {
    user_microseconds: u64,
    system_microseconds: u64,
    maximum_resident_set_size_bytes: u64,
}

/// Everything one operation observes before its report is archived.
struct Run {
    started: Instant,
    usage_before: UsageSnapshot,
    trace: BuildTrace,
    cache_observations: Vec<BuildCacheObservationV2>,
    work: Vec<BuildWorkReportV2>,
}

impl Run {
    fn start() -> Result<Self, BuildFailure> {
        Ok(Self {
            started: Instant::now(),
            usage_before: usage_snapshot()?,
            trace: BuildTrace::default(),
            cache_observations: Vec::new(),
            work: Vec::new(),
        })
    }

    fn record_work(&mut self, role: impl Into<String>, state: BuildWorkStateV2) {
        self.work.push(BuildWorkReportV2 {
            role: role.into(),
            state,
        });
    }
}

struct PreparedPhase {
    plan: ApplicationBuildPlanV4,
    source_manifest: SourceManifestV2,
    receipt: ApplicationBuildReceiptV4,
}

struct HostBuild {
    executable: PathBuf,
    artifact: BuildArtifactV2,
}

/// A development receipt plus the running frontend server and the host
/// executable the caller launches with it.
pub struct DevelopmentLaunch {
    pub receipt: ApplicationBuildReceiptV4,
    pub executable: PathBuf,
    server: Box<dyn DevServer>,
    /// Keep the active package and selected frontend server paired until the
    /// development host exits; another build cannot replace either meanwhile.
    _build_lock: BuildLock,
}

#[derive(Clone)]
pub struct FormatBuildWorkspace {
    repository_root: PathBuf,
    executor: Arc<dyn BuildExecutor>,
}

impl FormatBuildWorkspace {
    pub fn open(repository_root: impl AsRef<Path>) -> Result<Self, BuildFailure> {
        Self::open_with_executor(repository_root, Arc::new(NativeExecutor))
    }

    /// Open one canonical Git worktree root with the given tool executor.
    pub fn open_with_executor(
        repository_root: impl AsRef<Path>,
        executor: Arc<dyn BuildExecutor>,
    ) -> Result<Self, BuildFailure> {
        let candidate = repository_root
            .as_ref()
            .canonicalize()
            .map_err(|_| BuildFailure::new(BuildFailureCode::InvalidWorkspace, "root"))?;
        let output = Command::new("git")
            .arg("-C")
            .arg(&candidate)
            .args(["rev-parse", "--show-toplevel"])
            .output()
            .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "git-root"))?;
        if !output.status.success() || !output.stderr.is_empty() {
            return Err(BuildFailure::new(
                BuildFailureCode::InvalidWorkspace,
                "git-root",
            ));
        }
        let git_root = std::str::from_utf8(&output.stdout)
            .ok()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .and_then(|value| Path::new(value).canonicalize().ok())
            .ok_or_else(|| BuildFailure::new(BuildFailureCode::InvalidWorkspace, "git-root"))?;
        if git_root != candidate {
            return Err(BuildFailure::new(
                BuildFailureCode::InvalidWorkspace,
                "repository-root",
            ));
        }
        Ok(Self {
            repository_root: candidate,
            executor,
        })
    }

    pub fn repository_root(&self) -> &Path {
        &self.repository_root
    }

    pub fn plan(&self, request: BuildRequest) -> Result<ApplicationBuildPlanV4, BuildFailure> {
        validate_build_environment(&self.repository_root)?;
        let inputs = plan_inputs(&self.repository_root, &request.config_path)?;
        resolve_build_plan(request, &inputs)
    }

    /// Build the Worker package, stage it atomically and return
    /// the `prepared` receipt.
    pub fn prepare(
        &self,
        request: BuildRequest,
    ) -> Result<ApplicationBuildReceiptV4, BuildFailure> {
        let _lock = BuildLock::acquire(&self.repository_root)?;
        Ok(self.prepare_phase(request)?.receipt)
    }

    /// Verify the active tree against the current plan and source without
    /// building anything.
    pub fn verify(&self, request: BuildRequest) -> Result<ApplicationBuildReceiptV4, BuildFailure> {
        let _lock = BuildLock::acquire(&self.repository_root)?;
        let plan = self.plan(request)?;
        let source_manifest =
            collect_source_manifest(&self.repository_root, &plan.source_input_roots)?;
        validate_config_source(&plan, &source_manifest)?;
        self.verify_active_tree(&plan, &source_manifest, None)
    }

    fn compile_icon(
        &self,
        plan: &ApplicationBuildPlanV4,
        run: &mut Run,
    ) -> Result<(), BuildFailure> {
        self.executor.bun_script(
            &self.repository_root,
            &BunScriptRequest {
                role: "icon".into(),
                script: plan.application.icon_script.clone(),
                build_config: None,
            },
            &mut run.trace,
        )?;
        run.record_work("icon", BuildWorkStateV2::Built);
        Ok(())
    }

    /// Prepare, compile the icon, start the frontend server, build the host and
    /// write the `development` receipt. The returned launch runs the host.
    pub fn develop(&self, request: BuildRequest) -> Result<DevelopmentLaunch, BuildFailure> {
        let build_lock = BuildLock::acquire(&self.repository_root)?;
        let prepared = self.prepare_phase(request)?;
        let plan = &prepared.plan;
        let mut run = Run::start()?;
        create_cache_directories(
            &self.repository_root,
            plan,
            &mut run,
            BuildPhaseV2::Development,
        )?;
        self.compile_icon(plan, &mut run)?;
        let mut server = self.executor.frontend_dev_server(
            &self.repository_root,
            &plan.frontend.dev_script,
            &self.repository_root.join(&plan.build_config_path),
            &mut run.trace,
        )?;
        let result = (|| {
            let host = self.build_host(plan, &mut run, BuildPhaseV2::Development)?;
            self.require_unchanged_source(plan, &prepared.source_manifest)?;
            let receipt = phase_receipt(
                &self.repository_root,
                BuildPhaseV2::Development,
                plan,
                &prepared.source_manifest,
                &prepared.receipt,
                vec![host.artifact.clone()],
            )?;
            let receipt_path = self
                .repository_root
                .join(&plan.cache.development_root)
                .join(ACTIVE_RECEIPT_FILE);
            replace_file(&receipt_path, &bounded_receipt(&receipt)?, 0o644)?;
            run.record_work("frontend", BuildWorkStateV2::DevServer);
            run.record_work("host", BuildWorkStateV2::Built);
            let report = execution_report(
                "dev",
                BuildPhaseV2::Development,
                plan,
                &prepared.source_manifest,
                &receipt,
                run,
            )?;
            archive_build_records(&self.repository_root, &report)?;
            Ok((receipt, host.executable))
        })();
        match result {
            Ok((receipt, executable)) => Ok(DevelopmentLaunch {
                receipt,
                executable,
                server,
                _build_lock: build_lock,
            }),
            Err(failure) => {
                server.stop();
                Err(failure)
            }
        }
    }

    /// Run the development host until it exits, then stop the server.
    pub fn run_development(
        &self,
        mut launch: DevelopmentLaunch,
        arguments: &[OsString],
    ) -> Result<(), BuildFailure> {
        let mut trace = BuildTrace::default();
        let result = self.executor.run_executable(
            &self.repository_root,
            "host:run",
            &launch.executable,
            arguments,
            &mut trace,
        );
        launch.server.stop();
        result
    }

    /// Prepare, compile the icon and frontend, build the host, assemble the
    /// application and write the `application` receipt.
    pub fn build(&self, request: BuildRequest) -> Result<ApplicationBuildReceiptV4, BuildFailure> {
        let _lock = BuildLock::acquire(&self.repository_root)?;
        let prepared = self.prepare_phase(request)?;
        let plan = &prepared.plan;
        let mut run = Run::start()?;
        create_cache_directories(
            &self.repository_root,
            plan,
            &mut run,
            BuildPhaseV2::Application,
        )?;
        // Tauri codegen reads the icon even when its bundler is disabled.
        // Generation preserves identical ICNS/PNG files for host cache reuse.
        self.compile_icon(plan, &mut run)?;
        let receipt_path = self
            .repository_root
            .join(&plan.cache.application_root)
            .join(ACTIVE_RECEIPT_FILE);
        // The frontend bundle is rebuilt unless the previous application
        // receipt of this plan recorded the same frontend input identity and
        // the current output re-hashes to exactly its recorded artifacts. A
        // reused bundle keeps `dist` untouched, so the host's embedded-asset
        // build script stays fresh for a private Worker edit (ADR-0144).
        let reusable = self.reusable_frontend_output(plan, &prepared, &receipt_path)?;
        let frontend_artifacts = match reusable {
            Some(artifacts) => {
                run.record_work("frontend", BuildWorkStateV2::ReusedAndVerified);
                artifacts
            }
            None => {
                self.executor.bun_script(
                    &self.repository_root,
                    &BunScriptRequest {
                        role: "frontend:build".into(),
                        script: plan.frontend.build_script.clone(),
                        build_config: Some(self.repository_root.join(&plan.build_config_path)),
                    },
                    &mut run.trace,
                )?;
                run.record_work("frontend", BuildWorkStateV2::Built);
                self.frontend_output_artifacts(plan)?
            }
        };
        let host = self.build_host(plan, &mut run, BuildPhaseV2::Application)?;
        run.record_work("host", BuildWorkStateV2::Built);
        self.require_unchanged_source(plan, &prepared.source_manifest)?;
        let active_root = self.repository_root.join(&plan.cache.active_staging_root);
        let assembled =
            assemble_application(&self.repository_root, plan, &active_root, &host.executable)?;
        run.record_work("application", BuildWorkStateV2::Built);
        self.require_unchanged_source(plan, &prepared.source_manifest)?;
        let mut extra = vec![host.artifact];
        extra.extend(frontend_artifacts);
        extra.extend(assembled.artifacts);
        let receipt = phase_receipt(
            &self.repository_root,
            BuildPhaseV2::Application,
            plan,
            &prepared.source_manifest,
            &prepared.receipt,
            extra,
        )?;
        replace_file(&receipt_path, &bounded_receipt(&receipt)?, 0o644)?;
        let report = execution_report(
            "build",
            BuildPhaseV2::Application,
            plan,
            &prepared.source_manifest,
            &receipt,
            run,
        )?;
        archive_build_records(&self.repository_root, &report)?;
        Ok(receipt)
    }

    fn frontend_output_artifacts(
        &self,
        plan: &ApplicationBuildPlanV4,
    ) -> Result<Vec<BuildArtifactV2>, BuildFailure> {
        validate_relative_path(Path::new(&plan.frontend.output_root))?;
        Ok(
            measure_tree(&self.repository_root.join(&plan.frontend.output_root))
                .map_err(|failure| BuildFailure::new(failure.code, "frontend-output"))?
                .into_iter()
                .map(|file| BuildArtifactV2 {
                    role: BuildArtifactRoleV2::FrontendOutput,
                    path: Path::new(&plan.frontend.output_root)
                        .join(file.relative_path)
                        .to_string_lossy()
                        .into_owned(),
                    bytes: file.measurement.bytes.to_string(),
                    unix_mode: format!("{:04o}", file.measurement.unix_mode & 0o7777),
                    sha256: file.measurement.sha256,
                })
                .collect(),
        )
    }

    /// The previous application receipt's frontend output, when it was built
    /// from the same plan and frontend inputs and still exists byte for byte.
    fn reusable_frontend_output(
        &self,
        plan: &ApplicationBuildPlanV4,
        prepared: &PreparedPhase,
        receipt_path: &Path,
    ) -> Result<Option<Vec<BuildArtifactV2>>, BuildFailure> {
        let Ok(bytes) = read_small_regular_file(receipt_path, MAX_RECEIPT_BYTES) else {
            return Ok(None);
        };
        let Ok(previous) = serde_json::from_slice::<ApplicationBuildReceiptV4>(&bytes) else {
            return Ok(None);
        };
        if previous.schema_version != APPLICATION_BUILD_RECEIPT_SCHEMA_V4
            || previous.phase != BuildPhaseV2::Application
            || previous.receipt_id != receipt_identity(&previous)
            || previous.workspace_sha256 != workspace_identity(&self.repository_root)
            || previous.plan_sha256 != digest_json(plan)?
            || previous.identities.frontend_inputs_sha256
                != prepared.receipt.identities.frontend_inputs_sha256
        {
            return Ok(None);
        }
        let recorded = previous
            .artifacts
            .into_iter()
            .filter(|artifact| artifact.role == BuildArtifactRoleV2::FrontendOutput)
            .collect::<Vec<_>>();
        if recorded.is_empty() {
            return Ok(None);
        }
        let Ok(current) = self.frontend_output_artifacts(plan) else {
            return Ok(None);
        };
        Ok((current == recorded).then_some(current))
    }

    fn prepare_phase(&self, request: BuildRequest) -> Result<PreparedPhase, BuildFailure> {
        let mut run = Run::start()?;
        let plan = self.plan(request)?;
        if plan.workers.len() != plan.cache.worker_targets.len() {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                "worker-cache-count",
            ));
        }
        create_cache_directories(
            &self.repository_root,
            &plan,
            &mut run,
            BuildPhaseV2::Prepared,
        )?;
        let source_manifest =
            collect_source_manifest(&self.repository_root, &plan.source_input_roots)?;
        validate_config_source(&plan, &source_manifest)?;
        self.check_frontend_catalog(&plan, &mut run.trace)?;
        let mut packages = Vec::with_capacity(plan.workers.len());
        for (worker, target) in plan.workers.iter().zip(&plan.cache.worker_targets) {
            packages.push(build_worker_package(
                &self.repository_root,
                &plan,
                worker,
                target,
                self.executor.as_ref(),
                &mut run.trace,
            )?);
            run.record_work(
                format!("worker:{}", worker.worker_group_id),
                BuildWorkStateV2::Built,
            );
        }
        let identities = ReceiptIdentitiesV4 {
            build_config_path: plan.build_config_path.clone(),
            build_config_sha256: plan.input_identities.build_config_sha256.clone(),
            startup_contract: plan.input_identities.startup_contract.clone(),
            function_catalog_sha256: plan.input_identities.function_catalog_sha256.clone(),
            operation_contract: plan.input_identities.operation_contract.clone(),
            worker_operation_catalog_sha256: packages
                .iter()
                .map(|package| package.operation_catalog_sha256.clone())
                .collect(),
            frontend_constants_sha256: measure_regular_file(
                &self
                    .repository_root
                    .join(&plan.frontend.generated_constants),
                MAX_ARTIFACT_FILE_BYTES,
            )?
            .sha256,
            frontend_inputs_sha256: frontend_inputs_identity(
                &source_manifest,
                &plan.frontend.input_roots,
            ),
        };
        let tree = self.render_active_tree(&plan, &packages)?;
        let receipt =
            self.stage_complete_tree(&plan, &source_manifest, tree, identities, &mut run.trace)?;
        let verified = self.verify_active_tree(&plan, &source_manifest, Some(&mut run.trace))?;
        if verified != receipt {
            return Err(BuildFailure::new(
                BuildFailureCode::ReceiptMismatch,
                "post-activation",
            ));
        }
        run.record_work("frontend", BuildWorkStateV2::NotRun);
        run.record_work("host", BuildWorkStateV2::NotRun);
        let report = execution_report(
            "prepare",
            BuildPhaseV2::Prepared,
            &plan,
            &source_manifest,
            &receipt,
            run,
        )?;
        archive_build_records(&self.repository_root, &report)?;
        Ok(PreparedPhase {
            plan,
            source_manifest,
            receipt,
        })
    }

    /// The tracked generated frontend constants must match the catalog the
    /// Worker declares; the host's asset generator performs that check.
    fn check_frontend_catalog(
        &self,
        plan: &ApplicationBuildPlanV4,
        trace: &mut BuildTrace,
    ) -> Result<(), BuildFailure> {
        let target = self.repository_root.join(&plan.cache.host_target);
        self.executor.cargo_build(
            &self.repository_root,
            &CargoBuildRequest {
                plugin_id: None,
                role: "frontend-catalog".into(),
                package: FRONTEND_CATALOG_CARGO_PACKAGE.into(),
                executable: FRONTEND_CATALOG_EXECUTABLE.into(),
                default_features: true,
                features: Vec::new(),
                profile: plan.profile,
                target_directory: target.clone(),
                extra_arguments: Vec::new(),
            },
            trace,
        )?;
        let executable = target
            .join(plan.profile.cargo_directory())
            .join(FRONTEND_CATALOG_EXECUTABLE);
        self.executor.run_executable(
            &self.repository_root,
            "frontend-catalog:check",
            &executable,
            &[OsString::from("check")],
            trace,
        )
    }

    fn build_host(
        &self,
        plan: &ApplicationBuildPlanV4,
        run: &mut Run,
        phase: BuildPhaseV2,
    ) -> Result<HostBuild, BuildFailure> {
        let target = self.repository_root.join(&plan.cache.host_target);
        let units_before = run.trace.cargo_units.len();
        let features = match phase {
            BuildPhaseV2::Application => plan.host.application_cargo_features.clone(),
            BuildPhaseV2::Prepared | BuildPhaseV2::Development => plan.host.cargo_features.clone(),
        };
        self.executor.cargo_build(
            &self.repository_root,
            &CargoBuildRequest {
                plugin_id: None,
                role: "host".into(),
                package: plan.host.cargo_package.clone(),
                executable: plan.host.executable.clone(),
                default_features: false,
                features,
                profile: plan.profile,
                target_directory: target,
                extra_arguments: Vec::new(),
            },
            &mut run.trace,
        )?;
        let violations = classify_cargo_units(
            &run.trace.cargo_units[units_before..]
                .iter()
                .filter(|unit| unit.role == "host")
                .cloned()
                .collect::<Vec<_>>(),
        );
        if let Some(violation) = violations.first() {
            return Err(BuildFailure::new(
                BuildFailureCode::HostGraphViolation,
                violation.package.as_str(),
            ));
        }
        let relative = Path::new(&plan.cache.host_target)
            .join(plan.profile.cargo_directory())
            .join(&plan.host.executable);
        let executable = self.repository_root.join(&relative);
        verify_macho_architecture(&executable, &plan.platform)?;
        let measurement = measure_regular_file(&executable, MAX_ARTIFACT_FILE_BYTES)?;
        Ok(HostBuild {
            executable,
            artifact: BuildArtifactV2 {
                role: BuildArtifactRoleV2::HostExecutable,
                path: relative.to_string_lossy().into_owned(),
                bytes: measurement.bytes.to_string(),
                unix_mode: format!("{:04o}", measurement.unix_mode & 0o7777),
                sha256: measurement.sha256,
            },
        })
    }

    fn require_unchanged_source(
        &self,
        plan: &ApplicationBuildPlanV4,
        source_manifest: &SourceManifestV2,
    ) -> Result<(), BuildFailure> {
        let current = collect_source_manifest(&self.repository_root, &plan.source_input_roots)?;
        validate_config_source(plan, &current)?;
        if current != *source_manifest {
            return Err(BuildFailure::new(
                BuildFailureCode::SourceChanged,
                "source-manifest",
            ));
        }
        Ok(())
    }

    fn render_active_tree(
        &self,
        plan: &ApplicationBuildPlanV4,
        packages: &[RenderedWorkerPackage],
    ) -> Result<PreparedTree, BuildFailure> {
        let platform_root = Path::new(FORMAT_TREE).join(platform_directory(&plan.platform)?);
        let inventory = PluginInventoryV1 {
            schema_version: INVENTORY_SCHEMA_V1.into(),
            startup_contract: plan.input_identities.startup_contract.clone(),
            function_catalog_sha256: plan.input_identities.function_catalog_sha256.clone(),
            packages: packages
                .iter()
                .map(|package| package.package.clone())
                .collect(),
        };
        let mut files = vec![PreparedFile {
            relative_path: platform_root.join("inventory.json"),
            role: BuildArtifactRoleV2::Inventory,
            content: PreparedFileContent::Bytes(pretty_json(&inventory)?),
            unix_mode: 0o644,
        }];
        for package in packages {
            files.extend(package.files.iter().map(|file| PreparedFile {
                relative_path: file.relative_path.clone(),
                role: file.role,
                content: match &file.content {
                    PreparedFileContent::Bytes(bytes) => PreparedFileContent::Bytes(bytes.clone()),
                    PreparedFileContent::Copy(path) => PreparedFileContent::Copy(path.clone()),
                },
                unix_mode: file.unix_mode,
            }));
        }
        let constants = Path::new(&plan.frontend.generated_constants);
        let constants_name = constants.file_name().ok_or_else(|| {
            BuildFailure::new(BuildFailureCode::StagingFailed, "frontend-constants")
        })?;
        files.push(PreparedFile {
            relative_path: Path::new(FORMAT_TREE).join(constants_name),
            role: BuildArtifactRoleV2::FrontendConstants,
            content: PreparedFileContent::Copy(self.repository_root.join(constants)),
            unix_mode: 0o644,
        });
        Ok(PreparedTree { files })
    }

    fn stage_complete_tree(
        &self,
        plan: &ApplicationBuildPlanV4,
        source_manifest: &SourceManifestV2,
        tree: PreparedTree,
        identities: ReceiptIdentitiesV4,
        trace: &mut BuildTrace,
    ) -> Result<ApplicationBuildReceiptV4, BuildFailure> {
        validate_prepared_tree(&tree)?;
        let active_relative = Path::new(&plan.cache.active_staging_root);
        let active_root = self.repository_root.join(active_relative);
        let parent_relative = active_relative
            .parent()
            .ok_or_else(|| BuildFailure::new(BuildFailureCode::StagingFailed, "staging-parent"))?;
        ensure_workspace_directory(&self.repository_root, parent_relative)?;
        let staging = self.repository_root.join(parent_relative).join(format!(
            ".active-stage-{}-{}",
            std::process::id(),
            next_stage_number()
        ));
        fs::create_dir(&staging)
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "staging-create"))?;

        let result = (|| {
            let mut artifacts = Vec::with_capacity(tree.files.len());
            for file in &tree.files {
                validate_relative_path(&file.relative_path)?;
                let destination = staging.join(&file.relative_path);
                let parent = destination.parent().ok_or_else(|| {
                    BuildFailure::new(BuildFailureCode::StagingFailed, "artifact-parent")
                })?;
                fs::create_dir_all(parent).map_err(|_| {
                    BuildFailure::new(BuildFailureCode::StagingFailed, "artifact-parent")
                })?;
                write_prepared_file(&destination, file)?;
                let measurement = measure_regular_file(&destination, MAX_ARTIFACT_FILE_BYTES)?;
                artifacts.push(BuildArtifactV2 {
                    role: file.role,
                    path: active_relative
                        .join(&file.relative_path)
                        .to_string_lossy()
                        .into_owned(),
                    bytes: measurement.bytes.to_string(),
                    unix_mode: format!("{:04o}", measurement.unix_mode & 0o7777),
                    sha256: measurement.sha256,
                });
            }
            artifacts.sort_by(|left, right| left.path.cmp(&right.path));
            let mut receipt = ApplicationBuildReceiptV4 {
                schema_version: APPLICATION_BUILD_RECEIPT_SCHEMA_V4.into(),
                phase: BuildPhaseV2::Prepared,
                receipt_id: Sha256Digest("0".repeat(64)),
                workspace_sha256: workspace_identity(&self.repository_root),
                plan_sha256: digest_json(plan)?,
                source_manifest_sha256: source_manifest.content_sha256.clone(),
                identities,
                artifacts,
            };
            receipt.receipt_id = receipt_identity(&receipt);
            write_new_file(
                &staging.join(ACTIVE_RECEIPT_FILE),
                &bounded_receipt(&receipt)?,
                0o644,
            )?;
            self.executor.admit(
                &AdmissionRequest {
                    platform_root: staging
                        .join(FORMAT_TREE)
                        .join(platform_directory(&plan.platform)?),
                    platform: plan.platform.clone(),
                },
                trace,
            )?;
            self.require_unchanged_source(plan, source_manifest)?;
            replace_active_tree(&staging, &active_root)?;
            Ok(receipt)
        })();

        if result.is_err() && fs::symlink_metadata(&staging).is_ok() {
            let _ = remove_path_without_following(&staging);
        }
        result
    }

    fn verify_active_tree(
        &self,
        plan: &ApplicationBuildPlanV4,
        source_manifest: &SourceManifestV2,
        trace: Option<&mut BuildTrace>,
    ) -> Result<ApplicationBuildReceiptV4, BuildFailure> {
        let active_relative = Path::new(&plan.cache.active_staging_root);
        let active_root = self.repository_root.join(active_relative);
        let receipt_path = active_root.join(ACTIVE_RECEIPT_FILE);
        let receipt_metadata = fs::symlink_metadata(&receipt_path).map_err(|_| {
            BuildFailure::new(BuildFailureCode::ReceiptUnavailable, ACTIVE_RECEIPT_FILE)
        })?;
        if !receipt_metadata.is_file()
            || receipt_metadata.file_type().is_symlink()
            || receipt_metadata.permissions().mode() & 0o7777 != 0o644
        {
            return Err(BuildFailure::new(
                BuildFailureCode::ReceiptMismatch,
                ACTIVE_RECEIPT_FILE,
            ));
        }
        let receipt_bytes = read_small_regular_file(&receipt_path, MAX_RECEIPT_BYTES)?;
        let receipt: ApplicationBuildReceiptV4 =
            serde_json::from_slice(&receipt_bytes).map_err(|_| {
                BuildFailure::new(BuildFailureCode::ReceiptMismatch, ACTIVE_RECEIPT_FILE)
            })?;
        if receipt.schema_version != APPLICATION_BUILD_RECEIPT_SCHEMA_V4 {
            return Err(BuildFailure::new(
                BuildFailureCode::ReceiptMismatch,
                "receipt-schema",
            ));
        }
        if receipt.receipt_id != receipt_identity(&receipt) {
            return Err(BuildFailure::new(
                BuildFailureCode::ReceiptMismatch,
                "receipt-identity",
            ));
        }
        if receipt.phase != BuildPhaseV2::Prepared {
            return Err(BuildFailure::new(
                BuildFailureCode::WrongPhase,
                receipt.phase.name(),
            ));
        }
        if receipt.workspace_sha256 != workspace_identity(&self.repository_root)
            || receipt.plan_sha256 != digest_json(plan)?
            || receipt.source_manifest_sha256 != source_manifest.content_sha256
            || receipt.identities.build_config_path != plan.build_config_path
            || receipt.identities.build_config_sha256 != plan.input_identities.build_config_sha256
            || receipt.identities.startup_contract != plan.input_identities.startup_contract
            || receipt.identities.function_catalog_sha256
                != plan.input_identities.function_catalog_sha256
            || receipt.identities.operation_contract != plan.input_identities.operation_contract
        {
            return Err(BuildFailure::new(
                BuildFailureCode::ReceiptMismatch,
                "active-receipt",
            ));
        }
        let expected = receipt
            .artifacts
            .iter()
            .map(|artifact| {
                let relative = Path::new(&artifact.path)
                    .strip_prefix(active_relative)
                    .map_err(|_| {
                        BuildFailure::new(BuildFailureCode::ReceiptMismatch, "artifact-root")
                    })?;
                Ok((
                    relative.to_path_buf(),
                    artifact.bytes.clone(),
                    artifact.unix_mode.clone(),
                    artifact.sha256.clone(),
                ))
            })
            .collect::<Result<Vec<_>, BuildFailure>>()?;
        let mut actual = measure_tree(&active_root)?
            .into_iter()
            .filter(|file| file.relative_path != Path::new(ACTIVE_RECEIPT_FILE))
            .map(|file| {
                (
                    file.relative_path,
                    file.measurement.bytes.to_string(),
                    format!("{:04o}", file.measurement.unix_mode & 0o7777),
                    file.measurement.sha256,
                )
            })
            .collect::<Vec<_>>();
        actual.sort();
        let mut expected = expected;
        expected.sort();
        if actual != expected {
            return Err(BuildFailure::new(
                BuildFailureCode::ActiveTreeMismatch,
                FORMAT_TREE,
            ));
        }
        let mut scratch = BuildTrace::default();
        let trace = trace.unwrap_or(&mut scratch);
        self.executor.admit(
            &AdmissionRequest {
                platform_root: active_root
                    .join(FORMAT_TREE)
                    .join(platform_directory(&plan.platform)?),
                platform: plan.platform.clone(),
            },
            trace,
        )?;
        Ok(receipt)
    }
}

fn bounded_receipt(receipt: &ApplicationBuildReceiptV4) -> Result<Vec<u8>, BuildFailure> {
    let bytes = pretty_json(receipt)?;
    if bytes.len() as u64 > MAX_RECEIPT_BYTES {
        return Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "receipt-size",
        ));
    }
    Ok(bytes)
}

/// A later phase's receipt carries every prepared artifact plus its own.
fn phase_receipt(
    repository_root: &Path,
    phase: BuildPhaseV2,
    plan: &ApplicationBuildPlanV4,
    source_manifest: &SourceManifestV2,
    prepared: &ApplicationBuildReceiptV4,
    extra: Vec<BuildArtifactV2>,
) -> Result<ApplicationBuildReceiptV4, BuildFailure> {
    if prepared.phase != BuildPhaseV2::Prepared {
        return Err(BuildFailure::new(
            BuildFailureCode::WrongPhase,
            prepared.phase.name(),
        ));
    }
    let mut artifacts = prepared.artifacts.clone();
    artifacts.extend(extra);
    artifacts.sort_by(|left, right| left.path.cmp(&right.path));
    let paths = artifacts
        .iter()
        .map(|artifact| artifact.path.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    if paths.len() != artifacts.len() {
        return Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "duplicate-artifact",
        ));
    }
    let mut receipt = ApplicationBuildReceiptV4 {
        schema_version: APPLICATION_BUILD_RECEIPT_SCHEMA_V4.into(),
        phase,
        receipt_id: Sha256Digest("0".repeat(64)),
        workspace_sha256: workspace_identity(repository_root),
        plan_sha256: digest_json(plan)?,
        source_manifest_sha256: source_manifest.content_sha256.clone(),
        identities: prepared.identities.clone(),
        artifacts,
    };
    receipt.receipt_id = receipt_identity(&receipt);
    Ok(receipt)
}

fn execution_report(
    operation: &str,
    phase: BuildPhaseV2,
    plan: &ApplicationBuildPlanV4,
    source_manifest: &SourceManifestV2,
    receipt: &ApplicationBuildReceiptV4,
    mut run: Run,
) -> Result<BuildExecutionReportV4, BuildFailure> {
    let usage_after = usage_snapshot()?;
    run.work.sort_by(|left, right| left.role.cmp(&right.role));
    run.cache_observations
        .sort_by(|left, right| left.role.cmp(&right.role));
    Ok(BuildExecutionReportV4 {
        schema_version: APPLICATION_BUILD_REPORT_SCHEMA_V4.into(),
        report_id: report_identity(receipt),
        operation: operation.into(),
        phase,
        environment_allowlist: Vec::new(),
        plan: plan.clone(),
        source_manifest: source_manifest.clone(),
        receipt: receipt.clone(),
        cache_observations: run.cache_observations,
        commands: run.trace.commands,
        cargo_units: run.trace.cargo_units,
        cargo_timing_units: run.trace.cargo_timing_units,
        work: run.work,
        artifact_sizes: artifact_sizes(plan, receipt),
        resource_usage: BuildResourceUsageV2 {
            wall_milliseconds: duration_milliseconds(run.started.elapsed()),
            user_cpu_microseconds: usage_after
                .user_microseconds
                .saturating_sub(run.usage_before.user_microseconds)
                .to_string(),
            system_cpu_microseconds: usage_after
                .system_microseconds
                .saturating_sub(run.usage_before.system_microseconds)
                .to_string(),
            maximum_resident_set_size_bytes: usage_after
                .maximum_resident_set_size_bytes
                .to_string(),
        },
    })
}

/// Logical sizes per artifact group: one Worker package, the host executable,
/// the frontend output and the whole application.
fn artifact_sizes(
    plan: &ApplicationBuildPlanV4,
    receipt: &ApplicationBuildReceiptV4,
) -> Vec<ArtifactSizeReportV2> {
    let active = Path::new(&plan.cache.active_staging_root);
    let mut groups: BTreeMap<(String, String), (u64, u64)> = BTreeMap::new();
    for artifact in &receipt.artifacts {
        let path = Path::new(&artifact.path);
        let (role, root) = match artifact.role {
            BuildArtifactRoleV2::Inventory => {
                ("inventory", path.parent().unwrap_or(path).to_path_buf())
            }
            BuildArtifactRoleV2::WorkerPackage => (
                "workerPackage",
                plan.workers
                    .iter()
                    .filter_map(|worker| {
                        platform_directory(&plan.platform).ok().map(|platform| {
                            active
                                .join(FORMAT_TREE)
                                .join(platform)
                                .join(&worker.package_directory)
                        })
                    })
                    .find(|root| path.starts_with(root))
                    .unwrap_or_else(|| path.to_path_buf()),
            ),
            BuildArtifactRoleV2::FrontendConstants => ("frontendConstants", path.to_path_buf()),
            BuildArtifactRoleV2::HostExecutable => ("hostExecutable", path.to_path_buf()),
            BuildArtifactRoleV2::FrontendOutput => {
                ("frontendOutput", PathBuf::from(&plan.frontend.output_root))
            }
            BuildArtifactRoleV2::Application => (
                "application",
                Path::new(&plan.cache.application_root).join(&plan.application.bundle_name),
            ),
        };
        let entry = groups
            .entry((role.to_owned(), root.to_string_lossy().into_owned()))
            .or_insert((0, 0));
        entry.0 = entry
            .0
            .saturating_add(artifact.bytes.parse::<u64>().unwrap_or(u64::MAX));
        entry.1 += 1;
    }
    groups
        .into_iter()
        .map(|((role, path), (bytes, count))| ArtifactSizeReportV2 {
            role,
            path,
            logical_bytes: bytes.to_string(),
            file_count: count.to_string(),
        })
        .collect()
}

fn report_identity(receipt: &ApplicationBuildReceiptV4) -> Sha256Digest {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut material = Sha256::new();
    material.update(b"prisena-application-build-report-run-v3\0");
    update_length_prefixed(&mut material, receipt.receipt_id.0.as_bytes());
    material.update(timestamp.to_be_bytes());
    material.update(std::process::id().to_be_bytes());
    material.update(NEXT_REPORT.fetch_add(1, Ordering::Relaxed).to_be_bytes());
    hex_digest(&material.finalize())
}

fn duration_milliseconds(duration: Duration) -> String {
    duration.as_millis().to_string()
}

fn usage_snapshot() -> Result<UsageSnapshot, BuildFailure> {
    fn read(who: libc::c_int) -> Result<libc::rusage, BuildFailure> {
        let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
        let result = unsafe { libc::getrusage(who, usage.as_mut_ptr()) };
        if result == 0 {
            Ok(unsafe { usage.assume_init() })
        } else {
            Err(BuildFailure::new(
                BuildFailureCode::CommandFailed,
                "resource-usage",
            ))
        }
    }
    fn timeval_microseconds(value: libc::timeval) -> u64 {
        let seconds = u64::try_from(value.tv_sec).unwrap_or(0);
        let microseconds = u64::try_from(value.tv_usec).unwrap_or(0);
        seconds
            .saturating_mul(1_000_000)
            .saturating_add(microseconds)
    }
    let process = read(libc::RUSAGE_SELF)?;
    let children = read(libc::RUSAGE_CHILDREN)?;
    let rss = u64::try_from(process.ru_maxrss.max(children.ru_maxrss)).unwrap_or(0);
    #[cfg(not(target_os = "macos"))]
    let rss = rss.saturating_mul(1024);
    Ok(UsageSnapshot {
        user_microseconds: timeval_microseconds(process.ru_utime)
            .saturating_add(timeval_microseconds(children.ru_utime)),
        system_microseconds: timeval_microseconds(process.ru_stime)
            .saturating_add(timeval_microseconds(children.ru_stime)),
        maximum_resident_set_size_bytes: rss,
    })
}

fn validate_build_environment(repository_root: &Path) -> Result<(), BuildFailure> {
    let mut overrides = std::env::vars_os()
        .filter_map(|(key, _)| key.into_string().ok())
        .filter(|key| is_build_environment_override(key))
        .collect::<Vec<_>>();
    overrides.sort();
    if let Some(key) = overrides.first() {
        Err(BuildFailure::new(BuildFailureCode::InvalidArguments, key))
    } else {
        validate_pinned_toolchain(repository_root)
    }
}

fn validate_pinned_toolchain(repository_root: &Path) -> Result<(), BuildFailure> {
    let path = repository_root.join("rust-toolchain.toml");
    let metadata = fs::symlink_metadata(&path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::InvalidWorkspace, "toolchain"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > 64 * 1024 {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidWorkspace,
            "toolchain",
        ));
    }
    let contents = fs::read_to_string(path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::InvalidWorkspace, "toolchain"))?;
    let expected = pinned_toolchain_channel(&contents)
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::InvalidWorkspace, "toolchain"))?;
    let output = Command::new("rustc")
        .args(["--version", "--verbose"])
        .output()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "rustc-version"))?;
    let actual = std::str::from_utf8(&output.stdout)
        .ok()
        .and_then(rustc_release);
    if !output.status.success() || !output.stderr.is_empty() || actual != Some(expected) {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidWorkspace,
            "toolchain-mismatch",
        ));
    }
    Ok(())
}

fn pinned_toolchain_channel(contents: &str) -> Option<&str> {
    let mut channels = contents.lines().filter_map(|line| {
        line.trim()
            .strip_prefix("channel = \"")
            .and_then(|value| value.strip_suffix('"'))
    });
    let channel = channels.next()?;
    if channels.next().is_none()
        && !channel.is_empty()
        && channel
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        Some(channel)
    } else {
        None
    }
}

fn rustc_release(output: &str) -> Option<&str> {
    let mut releases = output
        .lines()
        .filter_map(|line| line.strip_prefix("release: "));
    let release = releases.next()?;
    if releases.next().is_none() && !release.is_empty() {
        Some(release)
    } else {
        None
    }
}

/// Ambient compiler or target overrides would silently change the identity
/// of every unit without appearing in the plan; they are rejected by name.
fn is_build_environment_override(key: &str) -> bool {
    matches!(
        key,
        "MACOSX_DEPLOYMENT_TARGET"
            | "CARGO_TARGET_DIR"
            | "CARGO_BUILD_JOBS"
            | "CARGO_BUILD_TARGET"
            | "CARGO_INCREMENTAL"
            | "PRISENA_PLUGIN_ID"
            | "RUSTFLAGS"
            | "RUSTDOCFLAGS"
            | "CARGO_ENCODED_RUSTFLAGS"
            | "RUSTC"
            | "RUSTC_BOOTSTRAP"
            | "RUSTC_WRAPPER"
            | "RUSTC_WORKSPACE_WRAPPER"
            | "CC"
            | "CXX"
            | "CFLAGS"
            | "CXXFLAGS"
            | "LDFLAGS"
            | "CPPFLAGS"
            | "CPATH"
            | "LIBRARY_PATH"
            | "CMAKE_PREFIX_PATH"
            | "CMAKE_TOOLCHAIN_FILE"
            | "TAURI_CONFIG"
    ) || key.starts_with("CARGO_PROFILE_")
        || key.starts_with("CARGO_TARGET_")
        || key.starts_with("CARGO_BUILD_")
}

fn archive_build_records(
    repository_root: &Path,
    report: &BuildExecutionReportV4,
) -> Result<(), BuildFailure> {
    let receipts = repository_root.join(&report.plan.cache.receipts_root);
    let reports = repository_root
        .join(&report.plan.cache.reports_root)
        .join(&report.report_id.0);
    fs::create_dir_all(&receipts)
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "receipts"))?;
    fs::create_dir_all(&reports)
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "reports"))?;
    write_or_verify(
        &receipts.join(format!("{}.json", report.receipt.receipt_id.0)),
        &pretty_json(&report.receipt)?,
    )?;
    write_or_verify(&reports.join("plan.json"), &pretty_json(&report.plan)?)?;
    write_or_verify(
        &reports.join("source-manifest.json"),
        &pretty_json(&report.source_manifest)?,
    )?;
    write_or_verify(
        &reports.join("receipt.json"),
        &pretty_json(&report.receipt)?,
    )?;
    write_or_verify(&reports.join("report.json"), &pretty_json(report)?)?;
    Ok(())
}

fn create_cache_directories(
    repository_root: &Path,
    plan: &ApplicationBuildPlanV4,
    run: &mut Run,
    phase: BuildPhaseV2,
) -> Result<(), BuildFailure> {
    let mut paths = vec![
        ("host".to_owned(), &plan.cache.host_target),
        ("receipts".to_owned(), &plan.cache.receipts_root),
        ("reports".to_owned(), &plan.cache.reports_root),
    ];
    paths.extend(
        plan.cache
            .worker_targets
            .iter()
            .zip(&plan.workers)
            .map(|(path, worker)| (format!("worker:{}", worker.worker_group_id), path)),
    );
    match phase {
        BuildPhaseV2::Prepared => {}
        BuildPhaseV2::Development => {
            paths.push(("development".to_owned(), &plan.cache.development_root));
        }
        BuildPhaseV2::Application => {
            paths.push(("application".to_owned(), &plan.cache.application_root));
        }
    }
    for (role, path) in paths {
        let absolute = repository_root.join(path);
        let state = if fs::symlink_metadata(&absolute).is_ok() {
            BuildCacheStateV2::Existing
        } else {
            BuildCacheStateV2::Created
        };
        ensure_workspace_directory(repository_root, Path::new(path))?;
        let metadata = fs::symlink_metadata(&absolute)
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "cache"))?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                "cache-type",
            ));
        }
        run.cache_observations.push(BuildCacheObservationV2 {
            role,
            path: path.clone(),
            state,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::executor::{BunScriptRequest, DevServer};
    use crate::model::BuildProfileV2;
    use crate::tree::macho_header;
    use prisena_format_plugin_contract::{
        CoarseBuildGroup, PlatformIdentity, WORKER_PACKAGE_DECLARATION_SCHEMA_V1,
        WorkerPackageDeclarationV1, lifecycle_test_operation_catalog_v1,
        managed_function_catalog_sha256, managed_function_catalog_v1,
        managed_startup_contract_identity_v1,
    };
    use prisena_format_plugin_host::{ExplicitInventoryProvider, HostCatalog, verify_inventory};
    use std::collections::BTreeSet;
    use std::os::unix::fs::symlink;
    use std::sync::Mutex;

    /// Deterministic tool fakes that write the same artifact shapes the real
    /// tools produce, plus real host admission of the rendered inventory.
    #[derive(Default)]
    struct FakeExecutor {
        calls: Mutex<Vec<String>>,
        worker_features: Mutex<Vec<String>>,
        worker_plugin: Mutex<Option<String>>,
        worker_functions: Mutex<Option<Vec<String>>>,
        mutate_declaration: Option<fn(&mut WorkerPackageDeclarationV1)>,
        fail_admission: bool,
        wrong_architecture: Option<&'static str>,
        generation: Mutex<u64>,
    }

    impl FakeExecutor {
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }

        fn record(&self, call: impl Into<String>) {
            self.calls.lock().unwrap().push(call.into());
        }
    }

    struct NoServer;

    impl DevServer for NoServer {
        fn stop(&mut self) {}
    }

    fn current_platform() -> PlatformIdentity {
        BuildRequest::for_current_platform(BuildProfileV2::Dev).platform
    }

    fn other_platform() -> PlatformIdentity {
        let mut platform = current_platform();
        platform.architecture = if platform.architecture == "aarch64" {
            "x86_64".into()
        } else {
            "aarch64".into()
        };
        platform
    }

    impl BuildExecutor for FakeExecutor {
        fn cargo_build(
            &self,
            repository_root: &Path,
            request: &CargoBuildRequest,
            trace: &mut BuildTrace,
        ) -> Result<(), BuildFailure> {
            self.record(format!("cargo:{}", request.role));
            self.record(format!(
                "features:{}={}",
                request.role,
                request.features.join(",")
            ));
            if request.package == "prisena-default-worker" {
                *self.worker_features.lock().unwrap() = request.features.clone();
                *self.worker_plugin.lock().unwrap() = request.plugin_id.clone();
                *self.worker_functions.lock().unwrap() = request.plugin_id.as_ref().map(|id| {
                    prisena_format_plugin_host::plugin_source::read_plugin_source_catalog(
                        repository_root,
                    )
                    .unwrap()
                    .into_iter()
                    .find(|plugin| &plugin.id == id)
                    .unwrap()
                    .functions
                });
            }
            let directory = request
                .target_directory
                .join(request.profile.cargo_directory());
            fs::create_dir_all(&directory).unwrap();
            let platform = if self.wrong_architecture == Some(request.role.as_str()) {
                other_platform()
            } else {
                current_platform()
            };
            let mut bytes = macho_header(&platform).to_vec();
            bytes.extend_from_slice(request.role.as_bytes());
            let generation = {
                let mut generation = self.generation.lock().unwrap();
                *generation += 1;
                *generation
            };
            bytes.extend_from_slice(&generation.to_be_bytes());
            let executable = directory.join(&request.executable);
            let _ = fs::remove_file(&executable);
            fs::write(&executable, bytes).unwrap();
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
            trace.cargo_units.push(crate::model::CargoUnitReportV2 {
                role: request.role.clone(),
                package_id: format!("path+file:///fixture/crates/{}#0.1.0", request.package),
                target_name: request.executable.clone(),
                target_kinds: vec!["bin".into()],
                fresh: false,
            });
            Ok(())
        }

        fn worker_declaration(
            &self,
            executable: &Path,
            _trace: &mut BuildTrace,
        ) -> Result<Vec<u8>, BuildFailure> {
            self.record("declaration");
            assert!(executable.is_file());
            let platform = current_platform();
            let catalog = managed_function_catalog_v1();
            let features = self.worker_features.lock().unwrap().clone();
            let formats = features
                .iter()
                .filter_map(|feature| feature.strip_prefix("format-"))
                .collect::<BTreeSet<_>>();
            let generate = features
                .iter()
                .filter_map(|feature| feature.strip_prefix("generate-"))
                .collect::<BTreeSet<_>>();
            let query = features.iter().any(|feature| feature == "query");
            let plugin_functions = self.worker_functions.lock().unwrap().clone();
            let mut format_ids = catalog
                .formats
                .iter()
                .filter(|format| formats.contains(format.format_id.as_str()))
                .map(|format| format.format_id.clone())
                .collect::<Vec<_>>();
            format_ids.sort();
            let mut provided = catalog
                .functions
                .iter()
                .filter(|function| {
                    formats.contains(function.owner_format_id.as_str())
                        && plugin_functions
                            .as_ref()
                            .is_none_or(|functions| functions.contains(&function.function_id))
                        && match function.build_group {
                            prisena_format_plugin_contract::CoarseBuildGroupKind::Inspect => true,
                            prisena_format_plugin_contract::CoarseBuildGroupKind::Query => query,
                            prisena_format_plugin_contract::CoarseBuildGroupKind::Generate => {
                                generate.contains(function.owner_format_id.as_str())
                            }
                        }
                })
                .map(|function| function.function_id.clone())
                .collect::<Vec<_>>();
            provided.sort();
            let compiled_private_roles = catalog
                .functions
                .iter()
                .filter(|function| provided.contains(&function.function_id))
                .flat_map(|function| function.uses.iter().cloned())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            let build_groups = catalog
                .functions
                .iter()
                .filter(|function| provided.contains(&function.function_id))
                .map(|function| CoarseBuildGroup {
                    format_id: function.owner_format_id.clone(),
                    kind: function.build_group,
                })
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            let mut operation_catalog = lifecycle_test_operation_catalog_v1(&platform);
            operation_catalog
                .operations
                .retain(|operation| provided.contains(&operation.function_id));
            let mut declaration = WorkerPackageDeclarationV1 {
                schema_version: WORKER_PACKAGE_DECLARATION_SCHEMA_V1.into(),
                startup_contract: managed_startup_contract_identity_v1(&platform),
                function_catalog_sha256: managed_function_catalog_sha256(),
                operation_catalog,
                platform,
                worker_group_id: self.worker_plugin.lock().unwrap().as_ref().map_or_else(
                    || "prisena.default-worker.v1".to_owned(),
                    |id| format!("prisena.plugin.{id}.v1"),
                ),
                format_ids,
                provided_function_ids: provided,
                compiled_private_roles,
                build_groups,
            };
            if let Some(mutate) = self.mutate_declaration {
                mutate(&mut declaration);
            }
            Ok(serde_json::to_vec_pretty(&declaration).unwrap())
        }

        fn bun_script(
            &self,
            repository_root: &Path,
            request: &BunScriptRequest,
            _trace: &mut BuildTrace,
        ) -> Result<(), BuildFailure> {
            self.record(format!("bun:{}", request.script));
            match request.script.as_str() {
                "icon" => {
                    let icons = repository_root.join("src-tauri/icons");
                    fs::create_dir_all(&icons).unwrap();
                    fs::write(icons.join("AppIcon.icns"), b"icns").unwrap();
                    fs::write(icons.join("Assets.car"), b"car").unwrap();
                }
                "build:native" => {
                    let dist = repository_root.join("dist");
                    let _ = fs::remove_dir_all(&dist);
                    fs::create_dir_all(dist.join("assets")).unwrap();
                    fs::write(dist.join("index.html"), b"<html></html>").unwrap();
                    fs::write(dist.join("assets/app.js"), b"console.log(1)").unwrap();
                }
                other => panic!("unexpected script {other}"),
            }
            Ok(())
        }

        fn frontend_dev_server(
            &self,
            _repository_root: &Path,
            script: &str,
            _build_config: &Path,
            _trace: &mut BuildTrace,
        ) -> Result<Box<dyn DevServer>, BuildFailure> {
            self.record(format!("dev-server:{script}"));
            Ok(Box::new(NoServer))
        }

        fn admit(
            &self,
            request: &AdmissionRequest,
            _trace: &mut BuildTrace,
        ) -> Result<(), BuildFailure> {
            self.record("admit");
            if self.fail_admission {
                return Err(BuildFailure::new(BuildFailureCode::StagingFailed, "admit"));
            }
            let catalog = HostCatalog::managed().unwrap();
            let provider = ExplicitInventoryProvider::new(
                request.platform_root.clone(),
                "inventory.json".into(),
                managed_startup_contract_identity_v1(&request.platform),
                catalog.sha256().clone(),
                request.platform.clone(),
            );
            match verify_inventory(&provider, &catalog) {
                Ok(()) => Ok(()),
                Err(blocked) => Err(BuildFailure::new(
                    BuildFailureCode::StagingFailed,
                    format!(
                        "startup-admission:{}",
                        blocked
                            .diagnostics
                            .iter()
                            .map(|diagnostic| format!(
                                "{:?}/{}",
                                diagnostic.code, diagnostic.subject
                            ))
                            .collect::<Vec<_>>()
                            .join(",")
                    ),
                )),
            }
        }

        fn run_executable(
            &self,
            _repository_root: &Path,
            role: &str,
            executable: &Path,
            _arguments: &[OsString],
            _trace: &mut BuildTrace,
        ) -> Result<(), BuildFailure> {
            self.record(format!("run:{role}"));
            assert!(executable.is_file(), "{}", executable.display());
            Ok(())
        }
    }

    fn open(root: &Path, executor: FakeExecutor) -> (FormatBuildWorkspace, Arc<FakeExecutor>) {
        let executor = Arc::new(executor);
        let workspace = FormatBuildWorkspace::open_with_executor(root, executor.clone()).unwrap();
        (workspace, executor)
    }

    fn request() -> BuildRequest {
        BuildRequest::for_current_platform(BuildProfileV2::Dev)
    }

    fn active_root(workspace: &FormatBuildWorkspace) -> PathBuf {
        workspace
            .repository_root()
            .join(workspace.plan(request()).unwrap().cache.active_staging_root)
    }

    fn platform_dir() -> String {
        platform_directory(&current_platform()).unwrap()
    }

    #[test]
    fn prepare_stages_an_admitted_package_tree_and_verify_reproduces_the_receipt() {
        let root = fixture_repository();
        let (workspace, executor) = open(root.path(), FakeExecutor::default());
        let receipt = workspace.prepare(request()).unwrap();
        assert_eq!(receipt.phase, BuildPhaseV2::Prepared);
        assert_eq!(receipt.schema_version, APPLICATION_BUILD_RECEIPT_SCHEMA_V4);
        let roles = receipt
            .artifacts
            .iter()
            .map(|artifact| artifact.role)
            .collect::<BTreeSet<_>>();
        assert_eq!(
            roles,
            BTreeSet::from([
                BuildArtifactRoleV2::Inventory,
                BuildArtifactRoleV2::WorkerPackage,
                BuildArtifactRoleV2::FrontendConstants,
            ])
        );
        let package_files = receipt
            .artifacts
            .iter()
            .filter(|artifact| artifact.role == BuildArtifactRoleV2::WorkerPackage)
            .map(|artifact| artifact.path.rsplit('/').next().unwrap().to_owned())
            .collect::<BTreeSet<_>>();
        assert_eq!(
            package_files,
            BTreeSet::from([
                "prisena-default-worker".to_owned(),
                "operation-catalog.json".to_owned(),
                "manifest.json".to_owned(),
            ])
        );
        assert!(receipt.artifacts.iter().all(|artifact| {
            !artifact.path.contains("orc-generator") && !artifact.path.contains("generator-runtime")
        }));
        assert_eq!(receipt.identities.worker_operation_catalog_sha256.len(), 1);
        assert_eq!(workspace.verify(request()).unwrap(), receipt);
        let calls = executor.calls();
        assert!(calls.contains(&"cargo:frontend-catalog".to_owned()));
        assert!(calls.contains(&"run:frontend-catalog:check".to_owned()));
        assert!(calls.contains(&"cargo:worker:prisena.plugin.parquet.v1".to_owned()));
        assert!(!calls.iter().any(|call| call == "cargo:host"));
        let active = active_root(&workspace);
        assert!(active.join("receipt.json").is_file());
        assert!(
            active
                .join("format-plugins")
                .join(platform_dir())
                .join("packages/plugin-parquet/prisena-default-worker")
                .is_file()
        );
        let plan = workspace.plan(request()).unwrap();
        let reports = root.path().join(&plan.cache.reports_root);
        let report_paths = fs::read_dir(reports)
            .unwrap()
            .map(|entry| entry.unwrap().path().join("report.json"))
            .filter(|path| path.is_file())
            .collect::<Vec<_>>();
        assert_eq!(report_paths.len(), 1);
        let report: BuildExecutionReportV4 =
            serde_json::from_slice(&fs::read(&report_paths[0]).unwrap()).unwrap();
        assert_eq!(report.phase, BuildPhaseV2::Prepared);
        assert_eq!(report.operation, "prepare");
        assert_eq!(report.receipt, receipt);
        assert!(
            report
                .work
                .iter()
                .any(|work| work.role == "worker:prisena.plugin.parquet.v1"
                    && work.state == BuildWorkStateV2::Built)
        );
        assert!(
            report
                .work
                .iter()
                .any(|work| work.role == "host" && work.state == BuildWorkStateV2::NotRun)
        );
        assert!(
            report
                .cache_observations
                .iter()
                .any(|cache| cache.role == "worker:prisena.plugin.parquet.v1"
                    && cache.state == BuildCacheStateV2::Created)
        );
        assert!(
            report
                .artifact_sizes
                .iter()
                .any(|size| size.role == "workerPackage" && size.file_count == "3")
        );
        assert_eq!(report.cargo_units.len(), 2);
        assert_eq!(
            fs::read(
                root.path()
                    .join("src-tauri/resources/format-plugins/formatPluginStartup.generated.ts")
            )
            .unwrap(),
            b"generated"
        );
    }

    #[test]
    fn active_tree_or_source_drift_invalidates_the_receipt() {
        let root = fixture_repository();
        let (workspace, _) = open(root.path(), FakeExecutor::default());
        workspace.prepare(request()).unwrap();
        let plan = workspace.plan(request()).unwrap();
        let active = active_root(&workspace);
        fs::write(
            active
                .join("format-plugins")
                .join(platform_dir())
                .join("inventory.json"),
            b"{}",
        )
        .unwrap();
        assert_eq!(
            workspace.verify(request()).unwrap_err().code,
            BuildFailureCode::ActiveTreeMismatch
        );
        workspace.prepare(request()).unwrap();
        fs::create_dir(root.path().join("docs")).unwrap();
        fs::write(root.path().join("docs/irrelevant.md"), b"irrelevant").unwrap();
        assert!(workspace.verify(request()).is_ok());
        fs::write(root.path().join("src/input.ts"), b"changed").unwrap();
        assert_eq!(plan.cache, workspace.plan(request()).unwrap().cache);
        assert_eq!(
            workspace.verify(request()).unwrap_err().code,
            BuildFailureCode::ReceiptMismatch
        );
        workspace.prepare(request()).unwrap();
        fs::create_dir(active.join("format-plugins/empty")).unwrap();
        assert_eq!(
            workspace.verify(request()).unwrap_err().code,
            BuildFailureCode::ActiveTreeMismatch
        );
        workspace.prepare(request()).unwrap();
        symlink(
            "inventory.json",
            active
                .join("format-plugins")
                .join(platform_dir())
                .join("inventory-link"),
        )
        .unwrap();
        assert_eq!(
            workspace.verify(request()).unwrap_err().code,
            BuildFailureCode::ActiveTreeMismatch
        );
    }

    #[test]
    fn build_config_content_is_bound_to_the_active_receipt() {
        let root = fixture_repository();
        let (workspace, _) = open(root.path(), FakeExecutor::default());
        let first = workspace.prepare(request()).unwrap();
        assert_eq!(
            first.identities.build_config_path,
            "build-configs/default.json"
        );
        assert_eq!(workspace.verify(request()).unwrap(), first);
        let config = root.path().join("build-configs/default.json");
        let mut bytes = fs::read(&config).unwrap();
        bytes.push(b' ');
        fs::write(&config, bytes).unwrap();
        assert_eq!(
            workspace.verify(request()).unwrap_err().code,
            BuildFailureCode::ReceiptMismatch
        );
    }

    #[test]
    fn plugin_selection_stages_two_packages_and_removal_replaces_the_active_tree() {
        let root = fixture_repository();
        fs::write(root.path().join("build-configs/two-plugins.json"),
            br#"{"schemaVersion":"prisena-build-selection-v2","formats":[],"plugins":["parquet","parquet-basic"],"query":true,"generate":["parquet"]}"#).unwrap();
        let (workspace, _) = open(root.path(), FakeExecutor::default());
        let mut two = request();
        two.config_path = "build-configs/two-plugins.json".into();
        let both = workspace.prepare(two.clone()).unwrap();
        assert_eq!(workspace.verify(two.clone()).unwrap(), both);
        let platform = active_root(&workspace)
            .join("format-plugins")
            .join(platform_dir());
        let inventory: PluginInventoryV1 =
            serde_json::from_slice(&fs::read(platform.join("inventory.json")).unwrap()).unwrap();
        assert_eq!(inventory.packages.len(), 2);
        assert!(
            platform
                .join("packages/plugin-parquet-basic/prisena-default-worker")
                .is_file()
        );
        let single = workspace.prepare(request()).unwrap();
        assert_eq!(workspace.verify(request()).unwrap(), single);
        assert!(!platform.join("packages/plugin-parquet-basic").exists());
        assert_ne!(single.plan_sha256, both.plan_sha256);
        assert!(workspace.verify(two).is_err());
    }

    #[test]
    fn switching_to_a_reduced_config_replaces_the_whole_active_package() {
        let root = fixture_repository();
        fs::write(
            root.path().join("build-configs/default.json"),
            serde_json::to_vec(&crate::plan::test_inputs().selection).unwrap(),
        )
        .unwrap();
        let (workspace, _) = open(root.path(), FakeExecutor::default());
        let full = workspace.prepare(request()).unwrap();
        let minimal_config = root.path().join("build-configs/minimal.json");
        fs::write(&minimal_config, br#"{"schemaVersion":"prisena-build-selection-v1","formats":["parquet"],"query":false,"generate":[]}"#).unwrap();
        let mut minimal = request();
        minimal.config_path = "build-configs/minimal.json".into();
        let reduced = workspace.prepare(minimal.clone()).unwrap();
        assert_ne!(full.plan_sha256, reduced.plan_sha256);
        assert_eq!(reduced.identities.build_config_path, minimal.config_path);
        assert_eq!(workspace.verify(minimal).unwrap(), reduced);
        assert_eq!(
            workspace.verify(request()).unwrap_err().code,
            BuildFailureCode::ReceiptMismatch
        );
        let platform = active_root(&workspace)
            .join("format-plugins")
            .join(platform_dir());
        let inventory: PluginInventoryV1 =
            serde_json::from_slice(&fs::read(platform.join("inventory.json")).unwrap()).unwrap();
        let selected = &inventory.packages[0];
        assert!(
            selected
                .selected_functions
                .iter()
                .all(|function| function.starts_with("parquet."))
        );
        assert!(
            !selected
                .selected_functions
                .iter()
                .any(|function| function.ends_with(".query") || function.ends_with(".generate"))
        );
    }

    #[test]
    fn a_receipt_of_another_phase_or_worktree_never_verifies_the_active_tree() {
        let root = fixture_repository();
        let (workspace, _) = open(root.path(), FakeExecutor::default());
        let receipt = workspace.prepare(request()).unwrap();
        let active = active_root(&workspace);
        let mut development = receipt.clone();
        development.phase = BuildPhaseV2::Development;
        development.receipt_id = receipt_identity(&development);
        replace_file(
            &active.join(ACTIVE_RECEIPT_FILE),
            &pretty_json(&development).unwrap(),
            0o644,
        )
        .unwrap();
        assert_eq!(
            workspace.verify(request()).unwrap_err().code,
            BuildFailureCode::WrongPhase
        );
        let mut tampered = receipt.clone();
        tampered.artifacts.pop();
        replace_file(
            &active.join(ACTIVE_RECEIPT_FILE),
            &pretty_json(&tampered).unwrap(),
            0o644,
        )
        .unwrap();
        assert_eq!(
            workspace.verify(request()).unwrap_err().code,
            BuildFailureCode::ReceiptMismatch
        );
        replace_file(
            &active.join(ACTIVE_RECEIPT_FILE),
            &pretty_json(&receipt).unwrap(),
            0o600,
        )
        .unwrap();
        assert_eq!(
            workspace.verify(request()).unwrap_err().code,
            BuildFailureCode::ReceiptMismatch
        );
        replace_file(
            &active.join(ACTIVE_RECEIPT_FILE),
            &pretty_json(&receipt).unwrap(),
            0o644,
        )
        .unwrap();
        assert_eq!(workspace.verify(request()).unwrap(), receipt);

        let second_root = fixture_repository();
        let (second, _) = open(second_root.path(), FakeExecutor::default());
        let second_active = active_root(&second);
        copy_regular_tree(&active, &second_active);
        assert_eq!(
            second.verify(request()).unwrap_err().code,
            BuildFailureCode::ReceiptMismatch
        );
    }

    #[test]
    fn atomic_replacement_drops_extra_files_and_a_failed_stage_keeps_the_active_tree() {
        let root = fixture_repository();
        let (workspace, _) = open(root.path(), FakeExecutor::default());
        let first = workspace.prepare(request()).unwrap();
        let active = active_root(&workspace);
        fs::write(active.join("format-plugins/extra"), b"extra").unwrap();
        // A rebuild also drops helper resources left by the previous plan.
        fs::create_dir_all(active.join("orc-generator")).unwrap();
        fs::create_dir_all(active.join("generator-runtime")).unwrap();
        let second = workspace.prepare(request()).unwrap();
        assert_ne!(
            first.receipt_id, second.receipt_id,
            "the rebuilt executable differs"
        );
        assert!(!active.join("format-plugins/extra").exists());
        assert!(!active.join("orc-generator").exists());
        assert!(!active.join("generator-runtime").exists());
        assert_eq!(workspace.verify(request()).unwrap(), second);

        let (failing, _) = open(
            root.path(),
            FakeExecutor {
                fail_admission: true,
                ..FakeExecutor::default()
            },
        );
        let failure = failing.prepare(request()).unwrap_err();
        assert_eq!(failure.code, BuildFailureCode::StagingFailed);
        assert_eq!(workspace.verify(request()).unwrap(), second);
        let leftovers = fs::read_dir(active.parent().unwrap())
            .unwrap()
            .filter(|entry| entry.as_ref().unwrap().file_name() != "active")
            .count();
        assert_eq!(leftovers, 0);
    }

    #[test]
    fn a_worker_declaration_that_differs_from_the_plan_never_activates() {
        let root = fixture_repository();
        let (workspace, _) = open(
            root.path(),
            FakeExecutor {
                mutate_declaration: Some(|declaration| {
                    declaration.format_ids.pop();
                }),
                ..FakeExecutor::default()
            },
        );
        let failure = workspace.prepare(request()).unwrap_err();
        assert_eq!(failure.code, BuildFailureCode::WorkerDeclarationInvalid);
        assert_eq!(failure.subject, "declaration-formats");
        assert!(!active_root(&workspace).exists());
        let (wrong_contract, _) = open(
            root.path(),
            FakeExecutor {
                mutate_declaration: Some(|declaration| {
                    declaration.operation_catalog.operations.clear();
                    declaration.operation_catalog.schema_version = "other".into();
                }),
                ..FakeExecutor::default()
            },
        );
        assert_eq!(
            wrong_contract.prepare(request()).unwrap_err().subject,
            "declaration-operation-catalog"
        );
        let (wrong_architecture, _) = open(
            root.path(),
            FakeExecutor {
                wrong_architecture: Some("worker:prisena.plugin.parquet.v1"),
                ..FakeExecutor::default()
            },
        );
        assert_eq!(
            wrong_architecture.prepare(request()).unwrap_err().subject,
            "executable-architecture"
        );
        assert!(!active_root(&workspace).exists());
    }

    #[test]
    fn dev_and_build_compile_icons_before_the_host_on_a_clean_checkout() {
        for development in [true, false] {
            let root = fixture_repository();
            let (workspace, executor) = open(root.path(), FakeExecutor::default());
            assert!(!root.path().join("src-tauri/icons").exists());
            if development {
                workspace.develop(request()).unwrap();
            } else {
                workspace.build(request()).unwrap();
            }
            let calls = executor.calls();
            let icon = calls
                .iter()
                .position(|call| call == "bun:icon")
                .expect("compile the tracked Icon Composer document");
            let host = calls.iter().position(|call| call == "cargo:host").unwrap();
            assert!(
                icon < host,
                "Tauri codegen must see current icon bytes: {calls:?}"
            );
        }
    }

    #[test]
    fn develop_writes_a_development_receipt_that_covers_the_host_executable() {
        let root = fixture_repository();
        let (workspace, executor) = open(root.path(), FakeExecutor::default());
        let launch = workspace.develop(request()).unwrap();
        let plan = workspace.plan(request()).unwrap();
        assert_eq!(launch.receipt.phase, BuildPhaseV2::Development);
        let host = launch
            .receipt
            .artifacts
            .iter()
            .filter(|artifact| artifact.role == BuildArtifactRoleV2::HostExecutable)
            .collect::<Vec<_>>();
        assert_eq!(host.len(), 1);
        assert!(host[0].path.starts_with(&plan.cache.host_target));
        assert_eq!(host[0].unix_mode, "0755");
        assert_eq!(
            launch.executable,
            workspace.repository_root().join(&host[0].path)
        );
        let stored: ApplicationBuildReceiptV4 = serde_json::from_slice(
            &fs::read(
                root.path()
                    .join(&plan.cache.development_root)
                    .join("receipt.json"),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(stored, launch.receipt);
        assert_eq!(stored.receipt_id, receipt_identity(&stored));
        assert!(stored.artifacts.len() > 1);
        workspace
            .run_development(launch, &[OsString::from("--flag")])
            .unwrap();
        let calls = executor.calls();
        assert!(calls.contains(&"dev-server:dev:browser".to_owned()));
        assert!(calls.contains(&"cargo:host".to_owned()));
        assert!(calls.contains(&"features:host=".to_owned()));
        assert!(calls.last().unwrap() == "run:host:run");
        assert!(calls.contains(&"bun:icon".to_owned()));
        assert!(!calls.contains(&"bun:build:native".to_owned()));
        // The active tree still verifies as prepared: a development receipt
        // never replaces the prepared one.
        assert_eq!(
            workspace.verify(request()).unwrap().phase,
            BuildPhaseV2::Prepared
        );
    }

    #[test]
    fn build_assembles_exactly_one_platform_tree_and_writes_the_application_receipt() {
        let root = fixture_repository();
        let (workspace, executor) = open(root.path(), FakeExecutor::default());
        let plan = workspace.plan(request()).unwrap();
        let bundle = root
            .path()
            .join(&plan.cache.application_root)
            .join("Prisena.app");
        fs::create_dir_all(bundle.join("Contents")).unwrap();
        fs::write(bundle.join("Contents/stale"), b"stale").unwrap();
        let receipt = workspace.build(request()).unwrap();
        assert_eq!(receipt.phase, BuildPhaseV2::Application);
        assert!(!bundle.join("Contents/stale").exists());
        for expected in [
            "Contents/Info.plist",
            "Contents/PkgInfo",
            "Contents/MacOS/prisena",
            "Contents/Resources/AppIcon.icns",
            "Contents/Resources/Assets.car",
            &format!(
                "Contents/Resources/format-plugins/{}/inventory.json",
                platform_dir()
            ),
            &format!(
                "Contents/Resources/format-plugins/{}/packages/plugin-parquet/prisena-default-worker",
                platform_dir()
            ),
        ] {
            assert!(bundle.join(expected).is_file(), "{expected}");
        }
        assert!(
            !bundle
                .join("Contents/Resources/format-plugins/formatPluginStartup.generated.ts")
                .exists()
        );
        assert!(
            !bundle
                .join("Contents/Resources/format-plugins")
                .join(platform_directory(&other_platform()).unwrap())
                .exists()
        );
        assert_eq!(
            fs::metadata(bundle.join("Contents/MacOS/prisena"))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777,
            0o755
        );
        let plist = fs::read_to_string(bundle.join("Contents/Info.plist")).unwrap();
        assert!(plist.contains("<string>app.prisena.desktop</string>"));
        assert!(plist.contains("<key>CFBundleIconName</key>"));
        let application = receipt
            .artifacts
            .iter()
            .filter(|artifact| artifact.role == BuildArtifactRoleV2::Application)
            .count();
        assert_eq!(application, measure_tree(&bundle).unwrap().len());
        assert!(receipt.artifacts.iter().any(|artifact| artifact.role
            == BuildArtifactRoleV2::FrontendOutput
            && artifact.path == "dist/index.html"));
        assert_eq!(
            receipt
                .artifacts
                .iter()
                .filter(|artifact| artifact.role == BuildArtifactRoleV2::HostExecutable)
                .count(),
            1
        );
        let stored: ApplicationBuildReceiptV4 = serde_json::from_slice(
            &fs::read(
                root.path()
                    .join(&plan.cache.application_root)
                    .join("receipt.json"),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(stored, receipt);
        let calls = executor.calls();
        assert!(calls.contains(&"bun:icon".to_owned()));
        assert!(calls.contains(&"bun:build:native".to_owned()));
        assert!(calls.contains(&"features:host=tauri/custom-protocol".to_owned()));
        assert!(!bundle.join("Contents/Resources/orc-generator").exists());
        assert!(!bundle.join("Contents/Resources/generator-runtime").exists());
        let bundle_paths = receipt
            .artifacts
            .iter()
            .filter(|artifact| artifact.role == BuildArtifactRoleV2::Application)
            .map(|artifact| artifact.path.clone())
            .collect::<Vec<_>>();
        assert!(bundle_paths.iter().all(|path| {
            path.starts_with(&format!("{}/Prisena.app/", plan.cache.application_root))
        }));
        let report_dirs = fs::read_dir(root.path().join(&plan.cache.reports_root))
            .unwrap()
            .count();
        assert_eq!(report_dirs, 2);

        let (wrong_host, _) = open(
            root.path(),
            FakeExecutor {
                wrong_architecture: Some("host"),
                ..FakeExecutor::default()
            },
        );
        assert_eq!(
            wrong_host.build(request()).unwrap_err().subject,
            "executable-architecture"
        );
        assert_eq!(
            workspace.verify(request()).unwrap().phase,
            BuildPhaseV2::Prepared
        );

        // Unchanged frontend inputs reuse the exact previous bundle; touched
        // output or a frontend source edit rebuilds it.
        let (again, executor) = open(root.path(), FakeExecutor::default());
        let second = again.build(request()).unwrap();
        assert!(!executor.calls().contains(&"bun:build:native".to_owned()));
        let frontend = |receipt: &ApplicationBuildReceiptV4| {
            receipt
                .artifacts
                .iter()
                .filter(|artifact| artifact.role == BuildArtifactRoleV2::FrontendOutput)
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(frontend(&second), frontend(&receipt));
        let calls = executor.calls();
        let icon_index = calls.iter().position(|call| call == "bun:icon").unwrap();
        let host_index = calls.iter().position(|call| call == "cargo:host").unwrap();
        assert!(icon_index < host_index);
        fs::write(root.path().join("dist/index.html"), b"tampered").unwrap();
        let (tampered, executor) = open(root.path(), FakeExecutor::default());
        tampered.build(request()).unwrap();
        assert!(executor.calls().contains(&"bun:build:native".to_owned()));
        fs::write(root.path().join("src/input.ts"), b"edited frontend").unwrap();
        let (edited, executor) = open(root.path(), FakeExecutor::default());
        let third = edited.build(request()).unwrap();
        assert!(executor.calls().contains(&"bun:build:native".to_owned()));
        assert_ne!(
            third.identities.frontend_inputs_sha256,
            second.identities.frontend_inputs_sha256
        );
    }

    #[test]
    fn package_tree_rejects_contained_symlinks_after_helper_removal() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("legal")).unwrap();
        fs::write(root.path().join("license"), b"license").unwrap();
        symlink("../license", root.path().join("legal/LICENSE")).unwrap();
        assert_eq!(
            crate::tree::collect_tree_sources(root.path())
                .err()
                .unwrap()
                .code,
            BuildFailureCode::ActiveTreeMismatch
        );
    }

    #[test]
    fn only_declared_build_environment_keys_are_treated_as_overrides() {
        for key in [
            "CARGO_TARGET_DIR",
            "CARGO_PROFILE_DEV_DEBUG",
            "CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER",
            "CARGO_BUILD_RUSTC",
            "RUSTFLAGS",
            "RUSTC",
            "RUSTC_WRAPPER",
            "MACOSX_DEPLOYMENT_TARGET",
            "CMAKE_TOOLCHAIN_FILE",
            "TAURI_CONFIG",
        ] {
            assert!(is_build_environment_override(key), "{key}");
        }
        for key in [
            "RUST_LOG",
            "PATH",
            "HOME",
            "AWS_SECRET_ACCESS_KEY",
            "PROTOC",
        ] {
            assert!(!is_build_environment_override(key), "{key}");
        }
        assert_eq!(
            pinned_toolchain_channel("[toolchain]\nchannel = \"1.94.0\"\n"),
            Some("1.94.0")
        );
        assert_eq!(
            rustc_release("rustc 1.94.0\nrelease: 1.94.0\n"),
            Some("1.94.0")
        );
    }

    #[test]
    fn cache_paths_cannot_escape_through_a_worktree_symlink() {
        let root = fixture_repository();
        let outside = tempfile::tempdir().unwrap();
        symlink(outside.path(), root.path().join(".scratch")).unwrap();
        let (workspace, _) = open(root.path(), FakeExecutor::default());
        let failure = workspace.prepare(request()).unwrap_err();
        assert_eq!(failure.code, BuildFailureCode::StagingFailed);
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    fn copy_regular_tree(source: &Path, destination: &Path) {
        fs::create_dir_all(destination).unwrap();
        for entry in fs::read_dir(source).unwrap() {
            let entry = entry.unwrap();
            let source_path = entry.path();
            let destination_path = destination.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_regular_tree(&source_path, &destination_path);
            } else {
                fs::copy(&source_path, &destination_path).unwrap();
                fs::set_permissions(
                    &destination_path,
                    fs::metadata(&source_path).unwrap().permissions(),
                )
                .unwrap();
            }
        }
    }

    fn fixture_repository() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        let rustc = Command::new("rustc")
            .args(["--version", "--verbose"])
            .output()
            .unwrap();
        let release = rustc_release(std::str::from_utf8(&rustc.stdout).unwrap())
            .unwrap()
            .to_owned();
        let toolchain = format!("[toolchain]\nchannel = \"{release}\"\n");
        let tauri_config = r#"{"productName":"Prisena","version":"0.1.0","identifier":"app.prisena.desktop","bundle":{"macOS":{"minimumSystemVersion":"26.0"}}}"#;
        let info_plist = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n  <key>CFBundleIconFile</key>\n  <string>AppIcon</string>\n  <key>CFBundleIconName</key>\n  <string>AppIcon</string>\n</dict>\n</plist>\n";
        let files = [
            (
                ".gitignore",
                b"/.scratch/\n/dist/\n/src-tauri/icons/\n".as_slice(),
            ),
            ("Cargo.toml", b"[workspace]\n".as_slice()),
            ("Cargo.lock", b"lock".as_slice()),
            ("rust-toolchain.toml", toolchain.as_bytes()),
            ("bun.lock", b"bun".as_slice()),
            (
                "build-configs/default.json",
                include_bytes!("../../../build-configs/default.json").as_slice(),
            ),
            (
                "package.json",
                br#"{"packageManager":"bun@1.4.0"}"#.as_slice(),
            ),
            ("src-tauri/tauri.conf.json", tauri_config.as_bytes()),
            ("src-tauri/Info.plist", info_plist.as_bytes()),
            (
                "src-tauri/resources/format-plugins/formatPluginStartup.generated.ts",
                b"generated".as_slice(),
            ),
            ("src/input.ts", b"source".as_slice()),
        ];
        for (path, bytes) in files {
            let path = root.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        let repository = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let sources =
            prisena_format_plugin_host::plugin_source::read_plugin_source_catalog(repository)
                .unwrap();
        for source in sources {
            let manifest = format!("plugins/formats/{}/plugin.json", source.id);
            let mut paths = vec![manifest, source.frontend.entry];
            paths.extend(source.frontend_capabilities.map(|entry| entry.entry));
            paths.extend(source.generator.map(|entry| entry.entry));
            paths.extend(source.native.adapter.map(|entry| entry.entry));
            for relative in paths {
                let destination = root.path().join(&relative);
                fs::create_dir_all(destination.parent().unwrap()).unwrap();
                fs::copy(repository.join(&relative), destination).unwrap();
            }
        }
        let status = Command::new("git")
            .arg("-C")
            .arg(root.path())
            .args(["init", "--quiet"])
            .status()
            .unwrap();
        assert!(status.success());
        root
    }
}
