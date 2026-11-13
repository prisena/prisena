//! Locate the one Worker binary and ask it, once, which plugins it hosts.
//!
//! The Worker lives beside the Host executable: `target/<profile>/` during
//! `tauri dev` and `Contents/MacOS/` in the bundle. `--describe` prints a
//! [`WorkerDescriptionV1`]; nothing is hashed. The Host accepts the answer only
//! from a binary built from the same contract sources ([`BUILD_ID`]) and the
//! same [`WORKER_PROTOCOL_VERSION`], then validates every plugin independently:
//! its identities, its Functions against its own format, its operation catalog
//! against the compiled operation contract and its declared recognition. The
//! Host compiles no plugin list or per-format table of its own.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::{
    BUILD_ID, BUILD_ID_HEX_LENGTH, InspectionTargetShapeV1, MAX_FUNCTION_IMPLEMENTATIONS,
    MAX_FUNCTIONS_PER_PLUGIN, MAX_WORKER_DESCRIPTION_BYTES, MAX_WORKER_PLUGINS,
    OperationAuthorityKindV1, OperationCatalogV1, OperationClassV1, PlatformIdentity, SourceMode,
    StartupAdmissionDiagnosticCode, WORKER_DESCRIBE_TIMEOUT_MILLIS, WORKER_EXECUTABLE_NAME,
    WORKER_PROTOCOL_VERSION, WorkerDescriptionV1, WorkerPluginDescriptionV1, function_format,
    managed_operation_contract_identity_v1, managed_operation_protocol_policy_v1,
    plugin_provider_id, valid_format_identifier, valid_plugin_id, validate_operation_catalog_v1,
};

use crate::recognition::{CompiledFormatRecognition, compile_plugin_recognition};

const MAX_STDERR_BYTES: u64 = 4 * 1024;

/// The Worker executable beside a Host executable. Symlinks in the Host path
/// are resolved first, so a linked launcher still finds its own sibling.
pub fn worker_executable_beside(host_executable: &Path) -> Option<PathBuf> {
    let host = std::fs::canonicalize(host_executable).ok()?;
    Some(host.parent()?.join(WORKER_EXECUTABLE_NAME))
}

/// One plugin admitted from the Worker's own description.
#[derive(Clone, Debug)]
pub(crate) struct DescribedPlugin {
    pub plugin_id: String,
    pub format_id: String,
    pub provider_id: String,
    pub target_shape: InspectionTargetShapeV1,
    /// The declaration's `open.order`, which ranks the format's plugins for
    /// its registered whole-plugin default.
    pub open_order: u16,
    pub functions: Vec<String>,
    pub operation_catalog: OperationCatalogV1,
    pub recognition: CompiledFormatRecognition,
}

/// A described plugin the Host refuses; its entry is published as failed and
/// requires repair. `provider_id` is derived from the plugin identity, never
/// taken from the refused description.
#[derive(Clone, Debug)]
pub(crate) struct RefusedPlugin {
    pub plugin_id: String,
    pub provider_id: Option<String>,
    pub expected_function_ids: Vec<String>,
    /// The `open.order` the refused description stated, so a Settings
    /// default keeps its rank while the plugin requires repair.
    pub open_order: u16,
    pub code: StartupAdmissionDiagnosticCode,
    pub subject: String,
}

impl RefusedPlugin {
    fn new(
        plugin_id: &str,
        expected_function_ids: Vec<String>,
        open_order: u16,
        code: StartupAdmissionDiagnosticCode,
        subject: String,
    ) -> Self {
        Self {
            plugin_id: plugin_id.to_owned(),
            provider_id: valid_plugin_id(plugin_id).then(|| plugin_provider_id(plugin_id)),
            expected_function_ids,
            open_order,
            code,
            subject,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum PluginEntry {
    Described(Box<DescribedPlugin>),
    Refused(RefusedPlugin),
}

impl PluginEntry {
    pub(crate) fn plugin_id(&self) -> &str {
        match self {
            Self::Described(plugin) => &plugin.plugin_id,
            Self::Refused(plugin) => &plugin.plugin_id,
        }
    }
}

/// The result of running `--describe` once at application start.
#[derive(Clone, Debug)]
pub struct WorkerDescription {
    pub(crate) outcome: DescriptionOutcome,
    message: String,
}

#[derive(Clone, Debug)]
pub(crate) enum DescriptionOutcome {
    /// One entry per described plugin; refused plugins publish as failed.
    Entries {
        executable: PathBuf,
        entries: Vec<PluginEntry>,
    },
    /// No plugin can be known: the binary is missing or did not describe
    /// itself. The directory root carries this installation-level failure.
    Unavailable {
        code: StartupAdmissionDiagnosticCode,
        subject: String,
    },
}

impl WorkerDescription {
    /// A human-readable, single-line summary for the Host's log. It names the
    /// executable path and the remedy; the capability directory itself carries
    /// only bounded diagnostic codes and subjects.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// True when every described plugin was admitted.
    pub fn is_usable(&self) -> bool {
        matches!(&self.outcome, DescriptionOutcome::Entries { entries, .. }
            if entries.iter().all(|entry| matches!(entry, PluginEntry::Described(_))))
    }

    /// The Host could not name its own executable, so no Worker can be
    /// located beside it.
    pub fn unlocated() -> Self {
        Self::unavailable(
            StartupAdmissionDiagnosticCode::MissingWorkerArtifact,
            WORKER_EXECUTABLE_NAME,
            "the Host could not locate its own executable, so the format Worker beside it is unknown".into(),
        )
    }

    pub(crate) fn unavailable(
        code: StartupAdmissionDiagnosticCode,
        subject: &str,
        message: String,
    ) -> Self {
        Self {
            outcome: DescriptionOutcome::Unavailable {
                code,
                subject: subject.into(),
            },
            message,
        }
    }
}

/// Run `<executable> --describe` with a cleared environment, `/` as working
/// directory, bounded output and a fixed deadline, then admit its plugins.
pub fn describe_worker_binary(executable: &Path, platform: &PlatformIdentity) -> WorkerDescription {
    let rebuild = "rebuild the application (`bun run dev` builds it, or run `bun run scripts/build-worker.ts`)";
    match std::fs::metadata(executable) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) | Err(_) => {
            return WorkerDescription::unavailable(
                StartupAdmissionDiagnosticCode::MissingWorkerArtifact,
                WORKER_EXECUTABLE_NAME,
                format!(
                    "format Worker binary not found at {}; {rebuild}",
                    executable.display()
                ),
            );
        }
    }
    let output = match run_describe(executable) {
        Ok(output) => output,
        Err(detail) => {
            return WorkerDescription::unavailable(
                StartupAdmissionDiagnosticCode::WorkerLaunchFailed,
                WORKER_EXECUTABLE_NAME,
                format!(
                    "format Worker binary at {} did not describe itself ({detail}); {rebuild}",
                    executable.display()
                ),
            );
        }
    };
    admit_description_bytes(executable, &output, platform)
}

/// Admit the bytes a Worker printed for `--describe`.
pub(crate) fn admit_description_bytes(
    executable: &Path,
    bytes: &[u8],
    platform: &PlatformIdentity,
) -> WorkerDescription {
    let description = match serde_json::from_slice::<WorkerDescriptionV1>(bytes) {
        Ok(description) => description,
        Err(_) => {
            return WorkerDescription::unavailable(
                StartupAdmissionDiagnosticCode::WorkerProtocolFailure,
                WORKER_EXECUTABLE_NAME,
                format!(
                    "format Worker binary at {} printed an unreadable description; it is probably from another build, so rebuild the application",
                    executable.display()
                ),
            );
        }
    };
    if description.plugins.len() > MAX_WORKER_PLUGINS {
        return WorkerDescription::unavailable(
            StartupAdmissionDiagnosticCode::DescriptionBoundsExceeded,
            WORKER_EXECUTABLE_NAME,
            format!(
                "format Worker binary at {} describes more than {MAX_WORKER_PLUGINS} plugins",
                executable.display()
            ),
        );
    }
    if description.build_id != BUILD_ID || description.protocol_version != WORKER_PROTOCOL_VERSION {
        let mismatch = BuildMismatch::new(&description.build_id);
        let entries = description
            .plugins
            .iter()
            .map(|plugin| {
                PluginEntry::Refused(RefusedPlugin::new(
                    &plugin.id,
                    known_functions(&plugin.functions),
                    plugin.open_order,
                    StartupAdmissionDiagnosticCode::WorkerIdentityMismatch,
                    mismatch.subject(),
                ))
            })
            .collect::<Vec<_>>();
        let message = format!("{} (binary {})", mismatch.message(), executable.display());
        return WorkerDescription {
            outcome: DescriptionOutcome::Entries {
                executable: executable.to_path_buf(),
                entries: unique_entries(entries),
            },
            message,
        };
    }

    let mut entries = description
        .plugins
        .iter()
        .map(|plugin| match admit_plugin(plugin, platform) {
            Ok(described) => PluginEntry::Described(Box::new(described)),
            Err(code) => PluginEntry::Refused(RefusedPlugin::new(
                &plugin.id,
                known_functions(&plugin.functions),
                plugin.open_order,
                code,
                plugin.id.clone(),
            )),
        })
        .collect::<Vec<_>>();
    refuse_conflicting_format_shapes(&mut entries);
    refuse_aggregate_overflow(&mut entries);
    let entries = unique_entries(entries);
    let admitted = entries
        .iter()
        .filter(|entry| matches!(entry, PluginEntry::Described(_)))
        .map(PluginEntry::plugin_id)
        .collect::<Vec<_>>();
    let refused = entries
        .iter()
        .filter_map(|entry| match entry {
            PluginEntry::Refused(plugin) => {
                Some(format!("{} ({:?})", plugin.plugin_id, plugin.code))
            }
            PluginEntry::Described(_) => None,
        })
        .collect::<Vec<_>>();
    let mut message = format!(
        "described format Worker {} (build {BUILD_ID}): plugins [{}]",
        executable.display(),
        admitted.join(", ")
    );
    if !refused.is_empty() {
        message.push_str(&format!("; refused [{}]", refused.join(", ")));
    }
    WorkerDescription {
        outcome: DescriptionOutcome::Entries {
            executable: executable.to_path_buf(),
            entries,
        },
        message,
    }
}

/// A Worker from another contract build: both identities, sanitized.
pub(crate) struct BuildMismatch {
    worker: Option<String>,
}

impl BuildMismatch {
    pub(crate) fn new(worker_build_id: &str) -> Self {
        let valid = worker_build_id.len() == BUILD_ID_HEX_LENGTH
            && worker_build_id
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        Self {
            worker: valid.then(|| worker_build_id.to_owned()),
        }
    }

    pub(crate) fn message(&self) -> String {
        format!(
            "Worker binary is from another build (worker {}, host {BUILD_ID}); rebuild the application",
            self.worker.as_deref().unwrap_or("unknown")
        )
    }

    /// A bounded diagnostic subject naming both builds.
    pub(crate) fn subject(&self) -> String {
        match &self.worker {
            Some(worker) => format!("worker-{worker}-host-{BUILD_ID}"),
            None => format!("worker-unknown-host-{BUILD_ID}"),
        }
    }
}

/// Admit one described plugin on its own facts. Nothing is looked up in a
/// Host table: the identities follow the shared grammars and the derived
/// provider, every Function belongs to the plugin's format, Open and its
/// recognition are present, the operation catalog validates against the
/// compiled operation contract and matches the Functions and the declared
/// target, and the declared recognition compiles within its bounds.
fn admit_plugin(
    plugin: &WorkerPluginDescriptionV1,
    platform: &PlatformIdentity,
) -> Result<DescribedPlugin, StartupAdmissionDiagnosticCode> {
    if !valid_plugin_id(&plugin.id)
        || plugin.provider_id != plugin_provider_id(&plugin.id)
        || !valid_format_identifier(&plugin.format_id)
    {
        return Err(StartupAdmissionDiagnosticCode::InvalidIdentifier);
    }
    if plugin.functions.is_empty()
        || plugin.functions.len() > MAX_FUNCTIONS_PER_PLUGIN
        || plugin.functions.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return Err(StartupAdmissionDiagnosticCode::DescriptionBoundsExceeded);
    }
    if plugin
        .functions
        .iter()
        .any(|function| function_format(function) != Some(plugin.format_id.as_str()))
    {
        return Err(StartupAdmissionDiagnosticCode::FunctionOwnerMismatch);
    }
    let function = |name: &str| format!("{}.{name}", plugin.format_id);
    let functions = plugin.functions.iter().collect::<BTreeSet<_>>();
    if !functions.contains(&function("open")) || !functions.contains(&function("recognize")) {
        return Err(StartupAdmissionDiagnosticCode::IncompleteFunctionClosure);
    }
    validate_operation_catalog_v1(
        &plugin.operation_catalog,
        &managed_operation_contract_identity_v1(platform),
        &managed_operation_protocol_policy_v1(),
    )
    .map_err(|_| StartupAdmissionDiagnosticCode::WorkerProtocolFailure)?;
    if plugin.operation_catalog.inspection_target_kinds != [plugin.target_kind.clone()] {
        return Err(StartupAdmissionDiagnosticCode::WorkerProtocolFailure);
    }
    let (query, generate) = (function("query"), function("generate"));
    for operation in &plugin.operation_catalog.operations {
        if !functions.contains(&operation.function_id) {
            return Err(StartupAdmissionDiagnosticCode::FunctionNotProvided);
        }
        if (operation.class == OperationClassV1::EngineExecution)
            != (operation.function_id == query)
            || (operation.class == OperationClassV1::Generation)
                != (operation.function_id == generate)
        {
            return Err(StartupAdmissionDiagnosticCode::WorkerProtocolFailure);
        }
    }
    if plugin.target_shape == InspectionTargetShapeV1::Directory
        && plugin
            .operation_catalog
            .operations
            .iter()
            .filter(|operation| operation.class == OperationClassV1::Open)
            .any(|operation| {
                operation
                    .required_authority
                    .contains(&OperationAuthorityKindV1::LocalFileRead)
                    && !operation
                        .required_authority
                        .contains(&OperationAuthorityKindV1::LocalDirectoryRead)
            })
    {
        return Err(StartupAdmissionDiagnosticCode::InvalidRecognitionRule);
    }
    // Captured copies (ADR-0242) and Reader ranges each describe one file;
    // a directory target cannot declare either authority.
    if plugin.target_shape == InspectionTargetShapeV1::Directory
        && plugin.operation_catalog.operations.iter().any(|operation| {
            operation.required_authority.iter().any(|authority| {
                matches!(
                    authority,
                    OperationAuthorityKindV1::CapturedCopyRead
                        | OperationAuthorityKindV1::ReaderRangeRead
                )
            })
        })
    {
        return Err(StartupAdmissionDiagnosticCode::InvalidRecognitionRule);
    }
    let recognition = compile_plugin_recognition(
        &plugin.format_id,
        source_modes(&plugin.operation_catalog, plugin.target_shape),
        &plugin.recognition,
        plugin.target_shape,
    )?;
    Ok(DescribedPlugin {
        plugin_id: plugin.id.clone(),
        format_id: plugin.format_id.clone(),
        provider_id: plugin.provider_id.clone(),
        target_shape: plugin.target_shape,
        open_order: plugin.open_order,
        functions: plugin.functions.clone(),
        operation_catalog: plugin.operation_catalog.clone(),
        recognition,
    })
}

/// How a recognized source can be opened, from the authority the plugin's
/// Open operations declare: local descriptors, the remote proxy and, for a
/// file target only, a Host-captured copy (ADR-0242).
fn source_modes(catalog: &OperationCatalogV1, shape: InspectionTargetShapeV1) -> Vec<SourceMode> {
    let authority = catalog
        .operations
        .iter()
        .filter(|operation| operation.class == OperationClassV1::Open)
        .flat_map(|operation| operation.required_authority.iter().copied())
        .collect::<BTreeSet<_>>();
    let mut modes = Vec::new();
    let local = match shape {
        InspectionTargetShapeV1::File => OperationAuthorityKindV1::LocalFileRead,
        InspectionTargetShapeV1::Directory => OperationAuthorityKindV1::LocalDirectoryRead,
    };
    if authority.contains(&local) {
        modes.push(SourceMode::LocalFd);
    }
    if authority.contains(&OperationAuthorityKindV1::RemoteRead) {
        modes.push(SourceMode::RemoteProxy);
    }
    if shape == InspectionTargetShapeV1::File
        && authority.contains(&OperationAuthorityKindV1::CapturedCopyRead)
    {
        modes.push(SourceMode::CapturedCopy);
    }
    if shape == InspectionTargetShapeV1::File
        && authority.contains(&OperationAuthorityKindV1::ReaderRangeRead)
    {
        modes.push(SourceMode::ReaderRange);
    }
    modes
}

fn refuse_conflicting_format_shapes(entries: &mut [PluginEntry]) {
    let mut formats = std::collections::BTreeMap::new();
    let mut conflicts = BTreeSet::new();
    for entry in entries.iter() {
        if let PluginEntry::Described(plugin) = entry {
            let shape = (
                plugin.target_shape,
                plugin.operation_catalog.inspection_target_kinds.clone(),
            );
            if let Some(previous) = formats.insert(plugin.format_id.clone(), shape.clone())
                && previous != shape
            {
                conflicts.insert(plugin.format_id.clone());
            }
        }
    }
    for entry in entries {
        if matches!(entry, PluginEntry::Described(plugin) if conflicts.contains(&plugin.format_id))
        {
            refuse(
                entry,
                StartupAdmissionDiagnosticCode::InvalidRecognitionRule,
            );
        }
    }
}

fn refuse_aggregate_overflow(entries: &mut [PluginEntry]) {
    let implementations = entries
        .iter()
        .filter_map(|entry| match entry {
            PluginEntry::Described(plugin) => Some(plugin.operation_catalog.operations.len()),
            PluginEntry::Refused(_) => None,
        })
        .sum::<usize>();
    if implementations > MAX_FUNCTION_IMPLEMENTATIONS {
        for entry in entries.iter_mut() {
            refuse(
                entry,
                StartupAdmissionDiagnosticCode::DescriptionBoundsExceeded,
            );
        }
    }
}

fn refuse(entry: &mut PluginEntry, code: StartupAdmissionDiagnosticCode) {
    if let PluginEntry::Described(plugin) = entry {
        *entry = PluginEntry::Refused(RefusedPlugin::new(
            &plugin.plugin_id,
            plugin.functions.clone(),
            plugin.open_order,
            code,
            plugin.plugin_id.clone(),
        ));
    }
}

/// Keep the first entry per valid plugin identity; a repeated or invalid
/// identity cannot name a stable directory entry.
fn unique_entries(entries: Vec<PluginEntry>) -> Vec<PluginEntry> {
    let mut seen = BTreeSet::new();
    let mut unique = entries
        .into_iter()
        .filter(|entry| {
            valid_plugin_id(entry.plugin_id()) && seen.insert(entry.plugin_id().to_owned())
        })
        .collect::<Vec<_>>();
    unique.sort_by(|left, right| left.plugin_id().cmp(right.plugin_id()));
    unique
}

/// The valid Function identities a refused description named, kept only to
/// explain which Functions its failure makes unavailable.
fn known_functions(functions: &[String]) -> Vec<String> {
    functions
        .iter()
        .filter(|function| function_format(function).is_some())
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn run_describe(executable: &Path) -> Result<Vec<u8>, String> {
    let mut child = crate::spawn_host_command(
        Command::new(executable)
            .arg("--describe")
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .map_err(|error| format!("could not start: {error}"))?;
    let stdout = child.stdout.take().ok_or("stdout unavailable")?;
    let stderr = child.stderr.take().ok_or("stderr unavailable")?;
    let stdout = std::thread::spawn(move || read_bounded(stdout, MAX_WORKER_DESCRIPTION_BYTES));
    let stderr = std::thread::spawn(move || read_bounded(stderr, MAX_STDERR_BYTES));
    let deadline = Instant::now() + Duration::from_millis(WORKER_DESCRIBE_TIMEOUT_MILLIS);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "no answer within {WORKER_DESCRIBE_TIMEOUT_MILLIS} ms"
                ));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("could not wait: {error}"));
            }
        }
    };
    let stdout = stdout
        .join()
        .map_err(|_| "stdout reader failed".to_owned())??;
    let stderr = stderr
        .join()
        .unwrap_or_else(|_| Ok(Vec::new()))
        .unwrap_or_default();
    if !status.success() {
        let detail = String::from_utf8_lossy(&stderr)
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .filter(|character| !character.is_control())
            .take(200)
            .collect::<String>();
        return Err(if detail.is_empty() {
            format!("exit status {status}")
        } else {
            format!("exit status {status}: {detail}")
        });
    }
    Ok(stdout)
}

fn read_bounded(reader: impl Read, maximum: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(maximum + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("could not read output: {error}"))?;
    if bytes.len() as u64 > maximum {
        return Err(format!("output exceeds {maximum} bytes"));
    }
    Ok(bytes)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeMap;
    use std::os::unix::fs::PermissionsExt;

    use prisena_format_plugin_contract::{
        InspectionTargetKindV1, PluginRecognitionV1, lifecycle_test_operation_catalog_v1,
    };

    use super::*;

    pub(crate) fn platform() -> PlatformIdentity {
        PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        }
    }

    /// A description of `id` with its derived provider, a Parquet-like
    /// recognition and the shared lifecycle operation catalog.
    pub(crate) fn plugin_description(id: &str) -> WorkerPluginDescriptionV1 {
        let operation_catalog = lifecycle_test_operation_catalog_v1(&platform());
        let mut functions = operation_catalog
            .operations
            .iter()
            .map(|operation| operation.function_id.clone())
            .chain(["parquet.open".to_owned()])
            .collect::<Vec<_>>();
        functions.sort();
        functions.dedup();
        WorkerPluginDescriptionV1 {
            id: id.into(),
            format_id: "parquet".into(),
            provider_id: plugin_provider_id(id),
            target_kind: operation_catalog.inspection_target_kinds[0].clone(),
            target_shape: InspectionTargetShapeV1::File,
            open_order: 10,
            recognition: PluginRecognitionV1 {
                directory: None,
                extensions: vec![".parquet".into(), ".pq".into()],
                magic_start_hex: Some("50415231".into()),
                magic_end_hex: Some("50415231".into()),
                magic_extensionless: false,
            },
            functions,
            operation_catalog,
        }
    }

    pub(crate) fn description(plugins: Vec<WorkerPluginDescriptionV1>) -> WorkerDescriptionV1 {
        WorkerDescriptionV1 {
            build_id: BUILD_ID.into(),
            protocol_version: WORKER_PROTOCOL_VERSION.into(),
            plugins,
        }
    }

    /// One admitted plugin, as the supervisor receives it.
    pub(crate) fn described_plugin(id: &str) -> DescribedPlugin {
        admit_plugin(&plugin_description(id), &platform()).unwrap()
    }

    pub(crate) fn fake_worker(directory: &Path, output: &str, exit: i32) -> PathBuf {
        let path = directory.join(WORKER_EXECUTABLE_NAME);
        let script = format!(
            "#!/bin/sh\n[ \"$1\" = --describe ] || exit 64\n[ -z \"$HOME\" ] || exit 65\ncat <<'PRISENA_JSON'\n{output}\nPRISENA_JSON\nexit {exit}\n"
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn entries(description: &WorkerDescription) -> &[PluginEntry] {
        match &description.outcome {
            DescriptionOutcome::Entries { entries, .. } => entries,
            DescriptionOutcome::Unavailable { code, .. } => panic!("unavailable: {code:?}"),
        }
    }

    fn codes(
        description: &WorkerDescription,
    ) -> BTreeMap<String, Option<StartupAdmissionDiagnosticCode>> {
        entries(description)
            .iter()
            .map(|entry| match entry {
                PluginEntry::Described(plugin) => (plugin.plugin_id.clone(), None),
                PluginEntry::Refused(plugin) => (plugin.plugin_id.clone(), Some(plugin.code)),
            })
            .collect()
    }

    fn admit(plugins: Vec<WorkerPluginDescriptionV1>) -> WorkerDescription {
        admit_description_bytes(
            Path::new("/fake/prisena-default-worker"),
            &serde_json::to_vec(&description(plugins)).unwrap(),
            &platform(),
        )
    }

    #[test]
    fn worker_beside_host_resolves_the_host_symlink() {
        let tree = tempfile::tempdir().unwrap();
        let real = tree.path().join("real");
        std::fs::create_dir(&real).unwrap();
        std::fs::write(real.join("prisena"), b"host").unwrap();
        std::os::unix::fs::symlink(real.join("prisena"), tree.path().join("launcher")).unwrap();
        assert_eq!(
            worker_executable_beside(&tree.path().join("launcher")).unwrap(),
            std::fs::canonicalize(&real)
                .unwrap()
                .join(WORKER_EXECUTABLE_NAME)
        );
    }

    #[test]
    fn describe_output_round_trips_through_a_real_process() {
        let tree = tempfile::tempdir().unwrap();
        let json = serde_json::to_string(&description(vec![
            plugin_description("parquet"),
            plugin_description("parquet-second"),
        ]))
        .unwrap();
        let executable = fake_worker(tree.path(), &json, 0);
        let described = describe_worker_binary(&executable, &platform());
        assert!(described.is_usable(), "{}", described.message());
        let ids = entries(&described)
            .iter()
            .map(PluginEntry::plugin_id)
            .collect::<Vec<_>>();
        assert_eq!(ids, ["parquet", "parquet-second"]);
        let PluginEntry::Described(plugin) = &entries(&described)[0] else {
            panic!("parquet was refused");
        };
        assert_eq!(plugin.provider_id, "prisena.plugin.parquet.v1");
        assert_eq!(
            plugin.operation_catalog,
            plugin_description("parquet").operation_catalog
        );
        assert_eq!(plugin.recognition.extensions, [".parquet", ".pq"]);
        assert_eq!(
            plugin.recognition.source_modes,
            [SourceMode::LocalFd, SourceMode::RemoteProxy]
        );
        assert_eq!(plugin.target_shape, InspectionTargetShapeV1::File);
        assert!(described.message().contains(BUILD_ID));
    }

    #[test]
    fn missing_binary_names_the_expected_path_and_the_rebuild() {
        let tree = tempfile::tempdir().unwrap();
        let executable = tree.path().join(WORKER_EXECUTABLE_NAME);
        let described = describe_worker_binary(&executable, &platform());
        assert!(matches!(
            described.outcome,
            DescriptionOutcome::Unavailable {
                code: StartupAdmissionDiagnosticCode::MissingWorkerArtifact,
                ..
            }
        ));
        assert!(!described.is_usable());
        assert!(
            described
                .message()
                .contains(&executable.display().to_string())
        );
        assert!(described.message().contains("rebuild"));
    }

    #[test]
    fn failing_or_unreadable_describe_is_an_installation_failure() {
        let tree = tempfile::tempdir().unwrap();
        let failing = fake_worker(tree.path(), "not a description", 3);
        let described = describe_worker_binary(&failing, &platform());
        assert!(matches!(
            described.outcome,
            DescriptionOutcome::Unavailable {
                code: StartupAdmissionDiagnosticCode::WorkerLaunchFailed,
                ..
            }
        ));
        assert!(described.message().contains("exit status"));

        let unreadable = tempfile::tempdir().unwrap();
        let garbage = fake_worker(unreadable.path(), "{\"buildId\":1}", 0);
        assert!(matches!(
            describe_worker_binary(&garbage, &platform()).outcome,
            DescriptionOutcome::Unavailable {
                code: StartupAdmissionDiagnosticCode::WorkerProtocolFailure,
                ..
            }
        ));
    }

    #[test]
    fn another_build_is_refused_per_plugin_with_both_identities() {
        let mut other = description(vec![plugin_description("parquet")]);
        other.build_id = "0123456789abcdef".into();
        let described = admit_description_bytes(
            Path::new("/fake/prisena-default-worker"),
            &serde_json::to_vec(&other).unwrap(),
            &platform(),
        );
        assert!(!described.is_usable());
        let [PluginEntry::Refused(refused)] = entries(&described) else {
            panic!("the stale plugin must be refused");
        };
        assert_eq!(
            refused.code,
            StartupAdmissionDiagnosticCode::WorkerIdentityMismatch
        );
        assert_eq!(
            refused.subject,
            format!("worker-0123456789abcdef-host-{BUILD_ID}")
        );
        // The provider is derived from the plugin identity.
        assert_eq!(
            refused.provider_id.as_deref(),
            Some("prisena.plugin.parquet.v1")
        );
        assert!(described.message().contains(&format!(
            "Worker binary is from another build (worker 0123456789abcdef, host {BUILD_ID}); rebuild the application"
        )));
    }

    #[test]
    fn invalid_plugins_are_refused_without_hiding_valid_peers() {
        let mut foreign_function = plugin_description("parquet-foreign");
        foreign_function.functions.push("csvProbe.open".into());
        foreign_function.functions.sort();
        let mut incomplete = plugin_description("parquet-incomplete");
        incomplete.functions.retain(|id| id != "parquet.open");
        let mut drifted = plugin_description("parquet-drifted");
        drifted.provider_id = "prisena.plugin.other.v1".into();
        let mut lifecycle = plugin_description("lifecycle-test");
        lifecycle.provider_id = "prisena.default-worker.v1".into();
        let mut unrecognizable = plugin_description("csv-probe");
        unrecognizable.recognition.extensions.clear();
        let mut bad_magic = plugin_description("probe-magic");
        bad_magic.recognition.magic_start_hex = Some("PAR1".into());
        let described = admit(vec![
            plugin_description("parquet"),
            foreign_function,
            incomplete,
            drifted,
            lifecycle,
            unrecognizable,
            bad_magic,
        ]);
        let codes = codes(&described);
        assert_eq!(codes["parquet"], None);
        assert_eq!(
            codes["parquet-foreign"],
            Some(StartupAdmissionDiagnosticCode::FunctionOwnerMismatch)
        );
        assert_eq!(
            codes["parquet-incomplete"],
            Some(StartupAdmissionDiagnosticCode::IncompleteFunctionClosure)
        );
        assert_eq!(
            codes["parquet-drifted"],
            Some(StartupAdmissionDiagnosticCode::InvalidIdentifier)
        );
        assert_eq!(
            codes["lifecycle-test"],
            Some(StartupAdmissionDiagnosticCode::InvalidIdentifier)
        );
        assert_eq!(
            codes["csv-probe"],
            Some(StartupAdmissionDiagnosticCode::MissingRecognitionRule)
        );
        assert_eq!(
            codes["probe-magic"],
            Some(StartupAdmissionDiagnosticCode::InvalidRecognitionRule)
        );
        assert!(!described.is_usable());
        assert!(described.message().contains("refused"));
    }

    #[test]
    fn operation_catalog_must_validate_and_match_the_functions_and_target() {
        let mut wrong_contract = plugin_description("parquet");
        wrong_contract
            .operation_catalog
            .operation_contract
            .operation_contract_version = "prisena-format-operation-contract-v0".into();
        let mut undeclared = plugin_description("parquet-narrowed");
        undeclared.functions = vec!["parquet.open".into(), "parquet.recognize".into()];
        let mut other_target = plugin_description("parquet-retargeted");
        other_target.target_kind = InspectionTargetKindV1::from_static("csvProbeFile");
        let codes = codes(&admit(vec![wrong_contract, undeclared, other_target]));
        assert_eq!(
            codes["parquet"],
            Some(StartupAdmissionDiagnosticCode::WorkerProtocolFailure)
        );
        // An operation for a Function the plugin does not provide.
        assert_eq!(
            codes["parquet-narrowed"],
            Some(StartupAdmissionDiagnosticCode::FunctionNotProvided)
        );
        assert_eq!(
            codes["parquet-retargeted"],
            Some(StartupAdmissionDiagnosticCode::WorkerProtocolFailure)
        );
    }

    #[test]
    fn source_modes_follow_the_declared_open_authority() {
        let mut local_only = plugin_description("parquet");
        for operation in &mut local_only.operation_catalog.operations {
            if operation.class == OperationClassV1::Open {
                operation.required_authority = vec![OperationAuthorityKindV1::LocalFileRead];
            }
        }
        let described = admit(vec![local_only]);
        let PluginEntry::Described(plugin) = &entries(&described)[0] else {
            panic!("the local-only plugin was refused");
        };
        assert_eq!(plugin.recognition.source_modes, [SourceMode::LocalFd]);
    }

    #[test]
    fn reader_range_mode_requires_a_declared_file_open_and_refuses_directory_targets() {
        let mut plugin = plugin_description("reader-neutral");
        for operation in &mut plugin.operation_catalog.operations {
            if operation.class == OperationClassV1::Open {
                operation
                    .required_authority
                    .push(OperationAuthorityKindV1::ReaderRangeRead);
            }
        }
        let described = admit_plugin(&plugin, &platform()).unwrap();
        assert_eq!(
            described.recognition.source_modes,
            [
                SourceMode::LocalFd,
                SourceMode::RemoteProxy,
                SourceMode::ReaderRange
            ]
        );
        let ordinary = admit_plugin(&plugin_description("ordinary-neutral"), &platform()).unwrap();
        assert!(
            !ordinary
                .recognition
                .source_modes
                .contains(&SourceMode::ReaderRange)
        );
        plugin.target_shape = InspectionTargetShapeV1::Directory;
        plugin.recognition = PluginRecognitionV1 {
            extensions: Vec::new(),
            magic_start_hex: None,
            magic_end_hex: None,
            magic_extensionless: false,
            directory: Some(prisena_format_plugin_contract::DirectoryRecognitionV1 {
                markers: vec![prisena_format_plugin_contract::RecognitionMarkerV1 {
                    path: "meta".into(),
                    kind: prisena_format_plugin_contract::RecognitionMarkerKindV1::Directory,
                }],
            }),
        };
        for operation in &mut plugin.operation_catalog.operations {
            if operation.class == OperationClassV1::Open {
                operation.required_authority = vec![
                    OperationAuthorityKindV1::LocalDirectoryRead,
                    OperationAuthorityKindV1::ReaderRangeRead,
                ];
            }
        }
        assert_eq!(
            admit_plugin(&plugin, &platform()).unwrap_err(),
            StartupAdmissionDiagnosticCode::InvalidRecognitionRule
        );
    }

    /// A plugin whose Open declares `capturedCopy` gains the captured-copy
    /// mode for its file targets; a directory target's plugin that declares
    /// it for any operation is refused at admission (ADR-0242).
    #[test]
    fn a_captured_copy_mode_needs_a_declared_file_target() {
        use prisena_format_plugin_contract::{
            DirectoryRecognitionV1, RecognitionMarkerKindV1, RecognitionMarkerV1,
        };
        let declaring = |id: &str| {
            let mut plugin = plugin_description(id);
            for operation in &mut plugin.operation_catalog.operations {
                if matches!(
                    operation.class,
                    OperationClassV1::Open
                        | OperationClassV1::LiveRead
                        | OperationClassV1::EngineExecution
                ) {
                    operation
                        .required_authority
                        .push(OperationAuthorityKindV1::CapturedCopyRead);
                }
            }
            plugin
        };
        let copy = admit_plugin(&declaring("parquet"), &platform()).unwrap();
        assert_eq!(
            copy.recognition.source_modes,
            [
                SourceMode::LocalFd,
                SourceMode::RemoteProxy,
                SourceMode::CapturedCopy
            ]
        );
        // Only the copy itself: no local or remote source is implied.
        let mut copy_only = declaring("parquet-copy");
        for operation in &mut copy_only.operation_catalog.operations {
            if !operation.required_authority.is_empty()
                && operation.class != OperationClassV1::Generation
            {
                operation.required_authority = vec![OperationAuthorityKindV1::CapturedCopyRead];
            }
        }
        assert_eq!(
            admit_plugin(&copy_only, &platform())
                .unwrap()
                .recognition
                .source_modes,
            [SourceMode::CapturedCopy]
        );
        let undeclared = admit_plugin(&plugin_description("parquet-plain"), &platform()).unwrap();
        assert!(
            !undeclared
                .recognition
                .source_modes
                .contains(&SourceMode::CapturedCopy)
        );
        let mut directory = declaring("directory-copy");
        directory.target_shape = InspectionTargetShapeV1::Directory;
        directory.recognition = PluginRecognitionV1 {
            extensions: Vec::new(),
            magic_start_hex: None,
            magic_end_hex: None,
            magic_extensionless: false,
            directory: Some(DirectoryRecognitionV1 {
                markers: vec![RecognitionMarkerV1 {
                    path: "meta".into(),
                    kind: RecognitionMarkerKindV1::Directory,
                }],
            }),
        };
        for operation in &mut directory.operation_catalog.operations {
            if operation.class == OperationClassV1::Open {
                operation.required_authority = vec![
                    OperationAuthorityKindV1::LocalDirectoryRead,
                    OperationAuthorityKindV1::CapturedCopyRead,
                ];
            }
        }
        assert!(matches!(
            admit_plugin(&directory, &platform()),
            Err(StartupAdmissionDiagnosticCode::InvalidRecognitionRule)
        ));
        // The same directory plugin without the copy is admitted.
        for operation in &mut directory.operation_catalog.operations {
            operation
                .required_authority
                .retain(|authority| *authority != OperationAuthorityKindV1::CapturedCopyRead);
        }
        admit_plugin(&directory, &platform()).unwrap();
        // Recognition offers copies of declaring plugins' files only.
        let undeclared =
            crate::recognition::RecognitionCatalog::new(vec![undeclared.recognition.clone()]);
        assert!(
            undeclared
                .extensions_for_source_mode(SourceMode::CapturedCopy)
                .is_empty()
        );
        let declared = crate::recognition::RecognitionCatalog::new(vec![copy.recognition]);
        let extensions = declared.extensions_for_source_mode(SourceMode::CapturedCopy);
        assert_eq!(
            extensions["parquet"].iter().collect::<Vec<_>>(),
            [".parquet", ".pq"]
        );
    }

    #[test]
    fn another_format_is_admitted_on_its_own_described_facts() {
        let target = InspectionTargetKindV1::from_static("csvProbeFile");
        let mut probe = plugin_description("csv-probe");
        probe.format_id = "csvProbe".into();
        probe.target_kind = target.clone();
        probe.recognition = PluginRecognitionV1 {
            directory: None,
            extensions: vec![".csv".into()],
            magic_start_hex: None,
            magic_end_hex: None,
            magic_extensionless: false,
        };
        probe.functions = vec!["csvProbe.open".into(), "csvProbe.recognize".into()];
        let catalog = &mut probe.operation_catalog;
        catalog.inspection_target_kinds = vec![target.clone()];
        catalog.operations.retain(|operation| {
            !matches!(
                operation.class,
                OperationClassV1::EngineExecution | OperationClassV1::Generation
            )
        });
        for operation in &mut catalog.operations {
            operation.function_id = if operation.class == OperationClassV1::Open {
                "csvProbe.open".into()
            } else {
                "csvProbe.recognize".into()
            };
            if operation.opened_target_kind.is_some() {
                operation.opened_target_kind = Some(target.clone());
            }
        }
        let described = admit(vec![plugin_description("parquet"), probe]);
        assert!(described.is_usable(), "{}", described.message());
        let PluginEntry::Described(probe) = &entries(&described)[0] else {
            panic!("the probe was refused");
        };
        assert_eq!(probe.plugin_id, "csv-probe");
        assert_eq!(probe.provider_id, "prisena.plugin.csv-probe.v1");
        assert_eq!(probe.recognition.format_id, "csvProbe");
        assert_eq!(probe.recognition.extensions, [".csv"]);
    }

    #[test]
    fn repeated_plugin_identities_publish_one_entry() {
        let described = admit(vec![
            plugin_description("parquet"),
            plugin_description("parquet"),
        ]);
        assert_eq!(entries(&described).len(), 1);
    }

    #[test]
    fn described_directory_recognition_matches_shape_and_local_open_authority() {
        use prisena_format_plugin_contract::{
            DirectoryRecognitionV1, RecognitionMarkerKindV1, RecognitionMarkerV1,
        };
        let mut plugin = plugin_description("directory-probe");
        // The native target identity stays opaque; shape and declared authority
        // determine filesystem mechanics, never a format-name switch.
        plugin.target_shape = InspectionTargetShapeV1::Directory;
        plugin.recognition = PluginRecognitionV1 {
            extensions: Vec::new(),
            magic_start_hex: None,
            magic_end_hex: None,
            magic_extensionless: false,
            directory: Some(DirectoryRecognitionV1 {
                markers: vec![RecognitionMarkerV1 {
                    path: "meta".into(),
                    kind: RecognitionMarkerKindV1::Directory,
                }],
            }),
        };
        assert!(matches!(
            admit_plugin(&plugin, &platform()),
            Err(StartupAdmissionDiagnosticCode::InvalidRecognitionRule)
        ));
        for operation in &mut plugin.operation_catalog.operations {
            if operation.class == OperationClassV1::Open {
                operation.required_authority = vec![OperationAuthorityKindV1::LocalDirectoryRead];
            }
        }
        let directory = admit_plugin(&plugin, &platform()).unwrap();
        assert_eq!(directory.recognition.source_modes, [SourceMode::LocalFd]);
        let mut file = plugin_description("file-probe");
        // Parquet-like file declarations retain directory-member access.
        for operation in &mut file.operation_catalog.operations {
            if operation.class == OperationClassV1::Open {
                operation
                    .required_authority
                    .push(OperationAuthorityKindV1::LocalDirectoryRead);
            }
        }
        let file = admit_plugin(&file, &platform()).unwrap();
        assert!(file.recognition.source_modes.contains(&SourceMode::LocalFd));
        let mut peers = vec![
            PluginEntry::Described(Box::new(directory)),
            PluginEntry::Described(Box::new(file)),
        ];
        refuse_conflicting_format_shapes(&mut peers);
        assert!(peers.iter().all(|entry| matches!(entry, PluginEntry::Refused(plugin) if plugin.code == StartupAdmissionDiagnosticCode::InvalidRecognitionRule)));
    }
}
