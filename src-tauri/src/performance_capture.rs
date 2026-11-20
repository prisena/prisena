//! Native-only capture authority, typed segment ingress and native save panel.
use prisena_core::{
    performance_capture::*,
    performance_recorder::{MonotonicPerformanceClock, PerformanceRecorder},
};
use rustix::fs::{Mode, OFlags};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs::File,
    io::Write,
    path::Path,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tauri::{
    AppHandle, Emitter, Manager, Runtime, WebviewWindow,
    ipc::{InvokeBody, Request},
};
use tauri_plugin_dialog::DialogExt;
/// Only pending starts retain owner identities; retirement invalidates them under
/// the same lock as committing a start, so an awaited environment cannot resurrect it.
#[derive(Default)]
struct PendingStarts {
    next: u64,
    owners: BTreeMap<String, u64>,
}
impl PendingStarts {
    fn prepare(&mut self, owner: &str) -> Result<u64, &'static str> {
        if self.owners.len() >= 64 && !self.owners.contains_key(owner) {
            return Err("performanceCaptureUnavailable");
        }
        self.next = self
            .next
            .checked_add(1)
            .ok_or("performanceCaptureUnavailable")?;
        self.owners.insert(owner.to_owned(), self.next);
        Ok(self.next)
    }
    fn complete<T>(
        &mut self,
        owner: &str,
        token: u64,
        action: impl FnOnce() -> T,
    ) -> Result<T, &'static str> {
        if self.owners.get(owner) != Some(&token) {
            return Err("performanceCaptureOutOfScope");
        }
        self.owners.remove(owner);
        Ok(action())
    }
    fn retire(&mut self, owner: &str) {
        self.owners.remove(owner);
    }
}
type CaptureEnvironment = (
    PerformanceCaptureEnvironmentV1,
    Vec<PerformanceProviderIdentity>,
);
static PENDING_STARTS: OnceLock<Mutex<PendingStarts>> = OnceLock::new();
fn pending_starts() -> &'static Mutex<PendingStarts> {
    PENDING_STARTS.get_or_init(|| Mutex::new(PendingStarts::default()))
}
struct PendingCaptureStart {
    owner: String,
    token: u64,
}
impl PendingCaptureStart {
    fn prepare<R: Runtime>(app: &AppHandle<R>, owner: &str) -> Result<Self, String> {
        let mut pending = pending_starts()
            .lock()
            .map_err(|_| "performanceCaptureUnavailable")?;
        if app.get_webview_window(owner).is_none() {
            return Err("performanceCaptureOutOfScope".into());
        }
        let token = pending.prepare(owner).map_err(str::to_owned)?;
        Ok(Self {
            owner: owner.to_owned(),
            token,
        })
    }
    fn complete(
        self,
        request: PerformanceCaptureControlRequestV1,
        environment: CaptureEnvironment,
    ) -> Result<(), String> {
        let mut pending = pending_starts()
            .lock()
            .map_err(|_| "performanceCaptureUnavailable")?;
        pending
            .complete(&self.owner, self.token, || {
                recorder().control(&self.owner, request)?;
                recorder().set_environment(&self.owner, environment.0, environment.1);
                Ok(())
            })
            .map_err(str::to_owned)?
            .map_err(str::to_owned)
    }
}
impl Drop for PendingCaptureStart {
    fn drop(&mut self) {
        if let Ok(mut pending) = pending_starts().lock()
            && pending.owners.get(&self.owner) == Some(&self.token)
        {
            pending.retire(&self.owner);
        }
    }
}
pub(crate) fn retire_owner(owner: &str) {
    if let Ok(mut pending) = pending_starts().lock() {
        pending.retire(owner);
        recorder().retire_owner(owner);
    } else {
        recorder().retire_owner(owner);
    }
}
fn control_without_start<R: Runtime>(
    app: &AppHandle<R>,
    owner: &str,
    request: PerformanceCaptureControlRequestV1,
) -> Result<(), String> {
    let mut pending = pending_starts()
        .lock()
        .map_err(|_| "performanceCaptureUnavailable")?;
    if matches!(request, PerformanceCaptureControlRequestV1::Stop) {
        if recorder().worker_gate_view().1.is_some() {
            drain_worker_stream();
            recorder().note_worker_tail_unavailable();
        }
        pending.retire(owner);
    }
    let directory = app.state::<crate::editor_windows::EditorWindowDirectory>();
    let targets = app
        .webview_windows()
        .keys()
        .filter(|label| {
            *label == owner || directory.editor_window_owner(label).as_deref() == Some(owner)
        })
        .cloned()
        .collect::<Vec<_>>();
    recorder()
        .control_with_targets(owner, request, &targets)
        .map_err(str::to_owned)
}
fn starts_capture(request: &PerformanceCaptureControlRequestV1) -> bool {
    matches!(
        request,
        PerformanceCaptureControlRequestV1::Record { .. }
            | PerformanceCaptureControlRequestV1::Watch
    )
}
static EXPORTING: AtomicBool = AtomicBool::new(false);
static RECORDER: OnceLock<Arc<PerformanceRecorder>> = OnceLock::new();
static WAKE: OnceLock<Arc<tokio::sync::Notify>> = OnceLock::new();
pub(crate) fn recorder() -> &'static Arc<PerformanceRecorder> {
    RECORDER.get_or_init(|| {
        Arc::new(PerformanceRecorder::new(Arc::new(
            MonotonicPerformanceClock::default(),
        )))
    })
}
fn wake() -> &'static Arc<tokio::sync::Notify> {
    WAKE.get_or_init(|| Arc::new(tokio::sync::Notify::new()))
}
fn drain_worker_stream() {
    ingest_worker_inputs(prisena_format_plugin_host::drain_worker_diagnostics());
}
fn ingest_worker_inputs(inputs: Vec<prisena_format_plugin_host::WorkerDiagnosticObservation>) {
    if inputs.is_empty() {
        return;
    }
    let before = prisena_format_plugin_host::diagnostic_monotonic_ns();
    let recorder_us = recorder().now_us();
    let after = prisena_format_plugin_host::diagnostic_monotonic_ns();
    ingest_worker_inputs_at(recorder(), inputs, before, recorder_us, after);
}
fn ingest_worker_inputs_at(
    recorder: &PerformanceRecorder,
    inputs: Vec<prisena_format_plugin_host::WorkerDiagnosticObservation>,
    before: u64,
    recorder_us: u64,
    after: u64,
) {
    let anchor = before.saturating_add(after.saturating_sub(before) / 2);
    for mut input in inputs {
        if before == 0 || after < before {
            input.clock_proved = false;
        }
        if let Some(u) = &mut input.clock_uncertainty_us {
            *u = u.saturating_add(after.saturating_sub(before).div_ceil(1000));
        }
        recorder.ingest_worker_stream(input, anchor, recorder_us);
    }
}
fn refresh_worker_gate() {
    let (revision, active) = recorder().worker_gate_view();
    let (owner, generation) = active.map_or((None, 0), |(owner, g)| (Some(owner), g));
    let tail = prisena_format_plugin_host::set_worker_diagnostic_capture(
        owner.as_deref(),
        generation,
        revision,
    );
    ingest_worker_inputs(tail);
}
pub(crate) fn refresh_gates() {
    let collecting = recorder().collecting();
    crate::plugin_performance::set_collecting(collecting);
    prisena_format_plugin_host::set_wire_counting(
        collecting || crate::plugin_performance::stderr_enabled(),
    );
    refresh_worker_gate();
    wake().notify_one();
}
fn publish<R: Runtime>(app: &AppHandle<R>) {
    let directory = app.state::<crate::editor_windows::EditorWindowDirectory>();
    publish_for(
        app,
        recorder(),
        crate::plugin_performance::stderr_enabled(),
        |label| directory.editor_window_owner(label),
    );
}
fn publish_for<R: Runtime>(
    app: &AppHandle<R>,
    recorder: &PerformanceRecorder,
    stderr: bool,
    owner_of: impl Fn(&str) -> Option<String>,
) {
    for window in app.webview_windows().values() {
        let registered = owner_of(window.label());
        let owner = registered.as_deref().unwrap_or(window.label());
        let view = recorder.view(owner, stderr);
        let _ = window.emit_to(
            window.label(),
            "prisena://performance-capture/changed",
            view,
        );
    }
}
fn publish_flush_for<R: Runtime>(
    app: &AppHandle<R>,
    owner: &str,
    request: PerformanceCaptureFlushV1,
    owner_of: impl Fn(&str) -> Option<String>,
) {
    for window in app.webview_windows().values() {
        if window.label() == owner || owner_of(window.label()).as_deref() == Some(owner) {
            let _ = window.emit_to(
                window.label(),
                "prisena://performance-capture/flush",
                request.clone(),
            );
        }
    }
}
pub(crate) fn install<R: Runtime>(app: AppHandle<R>) {
    let _ = recorder();
    let _ = wake();
    refresh_gates();
    tauri::async_runtime::spawn(async move {
        let mut sequence = 0;
        loop {
            if !recorder().has_deadlines() {
                wake().notified().await
            } else {
                tokio::select! {_=wake().notified()=>{},_=tokio::time::sleep(Duration::from_millis(100))=>{}}
            }
            if recorder().collecting() {
                drain_worker_stream();
            }
            if recorder().has_deadlines() {
                let before = recorder().worker_gate_view().1;
                recorder().tick();
                if before.is_some() && recorder().worker_gate_view().1.is_none() {
                    recorder().note_worker_tail_unavailable();
                }
            }
            let next = recorder().sequence();
            if next != sequence {
                sequence = next;
                let collecting = recorder().collecting();
                crate::plugin_performance::set_collecting(collecting);
                prisena_format_plugin_host::set_wire_counting(
                    collecting || crate::plugin_performance::stderr_enabled(),
                );
                refresh_worker_gate();
                publish(&app)
            }
            if let Some((owner, request)) = recorder().take_flush() {
                let directory = app.state::<crate::editor_windows::EditorWindowDirectory>();
                publish_flush_for(&app, &owner, request, |label| {
                    directory.editor_window_owner(label)
                });
            }
        }
    });
}
#[tauri::command]
pub(crate) fn performance_capture_state<R: Runtime>(
    window: WebviewWindow<R>,
) -> PerformanceCaptureStateView {
    recorder().view(window.label(), crate::plugin_performance::stderr_enabled())
}
#[tauri::command]
pub(crate) async fn control_performance_capture<R: Runtime>(
    window: WebviewWindow<R>,
    request: Request<'_>,
) -> Result<PerformanceCaptureStateView, String> {
    let request = decode_request::<PerformanceCaptureControlRequestV1, R>(&window, &request, 512)?;
    if starts_capture(&request) {
        let pending = PendingCaptureStart::prepare(window.app_handle(), window.label())?;
        let environment = capture_environment(window.app_handle()).await?;
        pending.complete(request, environment)?;
    } else {
        control_without_start(window.app_handle(), window.label(), request)?;
    }
    refresh_gates();
    publish(window.app_handle());
    Ok(performance_capture_state(window))
}
fn decode_request<T: serde::de::DeserializeOwned, R: Runtime>(
    window: &WebviewWindow<R>,
    request: &Request<'_>,
    maximum: usize,
) -> Result<T, String> {
    let InvokeBody::Raw(bytes) = request.body() else {
        recorder().close_input(window.label());
        return Err("performanceSegmentInvalid".into());
    };
    if bytes.len() > maximum {
        recorder().close_input(window.label());
        return Err("performanceSegmentInvalid".into());
    }
    serde_json::from_slice(bytes).map_err(|_| {
        recorder().close_input(window.label());
        "performanceSegmentInvalid".into()
    })
}
fn presentation_label<R: Runtime>(
    window: &WebviewWindow<R>,
    presentation: &PerformancePresentationV1,
) -> Result<String, String> {
    match presentation {
        PerformancePresentationV1::Owner => Ok(window.label().to_owned()),
        PerformancePresentationV1::Editor { native_label } => {
            let directory = window.state::<crate::editor_windows::EditorWindowDirectory>();
            if directory.editor_window_owner(native_label).as_deref() != Some(window.label())
                || window
                    .app_handle()
                    .get_webview_window(native_label)
                    .is_none()
            {
                return Err("performanceCaptureOutOfScope".into());
            }
            Ok(native_label.clone())
        }
    }
}
#[tauri::command]
pub(crate) fn performance_clock_probe<R: Runtime>(
    window: WebviewWindow<R>,
    request: Request<'_>,
) -> Result<PerformanceClockProbeReplyV1, String> {
    let request = decode_request::<PerformanceClockProbeRequestV1, R>(&window, &request, 1024)?;
    if request.capture_generation == 0 && !crate::plugin_performance::stderr_enabled() {
        return Err("performanceClockUnavailable".into());
    }
    let label = presentation_label(&window, &request.presentation)?;
    recorder()
        .clock_probe(window.label(), &label, request)
        .ok_or_else(|| "performanceClockUnavailable".into())
}
/// Raw bytes let us reject actual ingress length before allocating any DTO
/// strings/lists. JSON-in-JSON and caller-selected output paths are not admitted.
#[tauri::command]
pub(crate) fn submit_performance_segment<R: Runtime>(
    window: WebviewWindow<R>,
    request: Request<'_>,
) -> PerformanceSegmentReceiptV1 {
    let invalid = || PerformanceSegmentReceiptV1 {
        disposition: PerformanceSegmentDispositionV1::Invalid,
        accepted_records: 0,
        dropped_records: 0,
    };
    let InvokeBody::Raw(bytes) = request.body() else {
        recorder().close_input(window.label());
        return invalid();
    };
    if bytes.len() > MAX_SEGMENT_BYTES {
        recorder().close_input(window.label());
        return invalid();
    }
    let Ok(segment) = serde_json::from_slice::<PerformanceSegmentRequestV1>(bytes) else {
        recorder().close_input(window.label());
        return invalid();
    };
    let label = match &segment.presentation {
        PerformancePresentationV1::Owner => window.label().to_owned(),
        PerformancePresentationV1::Editor { native_label } => {
            let directory = window.state::<crate::editor_windows::EditorWindowDirectory>();
            if directory.editor_window_owner(native_label).as_deref() != Some(window.label())
                || window
                    .app_handle()
                    .get_webview_window(native_label)
                    .is_none()
            {
                return PerformanceSegmentReceiptV1 {
                    disposition: PerformanceSegmentDispositionV1::OutOfScope,
                    accepted_records: 0,
                    dropped_records: segment.records.len() as u32,
                };
            };
            native_label.clone()
        }
    };
    let stderr = crate::plugin_performance::stderr_enabled();
    if segment.capture_generation == 0 && stderr {
        let count = segment.records.len() as u32;
        let disposition = recorder().stderr_segment(window.label(), &label, &segment);
        if disposition == PerformanceSegmentDispositionV1::Accepted {
            for record in &segment.records {
                crate::plugin_performance::emit_segment_record(record)
            }
        }
        return PerformanceSegmentReceiptV1 {
            disposition,
            accepted_records: if disposition == PerformanceSegmentDispositionV1::Accepted {
                count
            } else {
                0
            },
            dropped_records: if disposition == PerformanceSegmentDispositionV1::Accepted {
                0
            } else {
                count
            },
        };
    }
    let stderr_records = stderr.then(|| segment.records.clone());
    let receipt = recorder().segment(window.label(), &label, segment);
    if receipt.disposition == PerformanceSegmentDispositionV1::Accepted
        && let Some(records) = stderr_records
    {
        for record in &records {
            crate::plugin_performance::emit_segment_record(record)
        }
    }
    receipt
}
#[tauri::command]
pub(crate) fn preview_performance_capture<R: Runtime>(
    window: WebviewWindow<R>,
    request: Request<'_>,
) -> Result<PerformanceCapturePreviewV1, String> {
    let request = decode_request::<PerformanceCaptureTokenRequestV1, R>(&window, &request, 128)?;
    recorder()
        .frozen(window.label(), &request.capture_token)
        .map(|f| f.preview)
        .ok_or_else(|| "performanceCaptureExpired".into())
}
#[tauri::command]
pub(crate) async fn export_performance_capture<R: Runtime>(
    window: WebviewWindow<R>,
    request: Request<'_>,
) -> Result<PerformanceExportOutcomeV1, String> {
    let request = decode_request::<PerformanceCaptureTokenRequestV1, R>(&window, &request, 128)?;
    Ok(export_with_token(window, request.capture_token).await)
}
async fn export_with_token<R: Runtime>(
    window: WebviewWindow<R>,
    token: String,
) -> PerformanceExportOutcomeV1 {
    if EXPORTING.swap(true, Ordering::AcqRel) {
        return PerformanceExportOutcomeV1::Failed;
    }
    struct ExportGuard;
    impl Drop for ExportGuard {
        fn drop(&mut self) {
            EXPORTING.store(false, Ordering::Release)
        }
    }
    let _guard = ExportGuard;
    let owner = window.label().to_owned();
    if recorder().frozen(&owner, &token).is_none() {
        return PerformanceExportOutcomeV1::Expired;
    }
    let app = window.app_handle().clone();
    let path = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_parent(&window)
            .set_title(crate::native_shell_copy::PERFORMANCE_EXPORT)
            .set_file_name("prisena-performance.json")
            .add_filter(crate::native_shell_copy::PERFORMANCE, &["json"])
            .blocking_save_file()
    })
    .await;
    let path = match path {
        Ok(Some(path)) => match path.into_path() {
            Ok(path) => path,
            Err(_) => return PerformanceExportOutcomeV1::Failed,
        },
        Ok(None) => return PerformanceExportOutcomeV1::Canceled,
        Err(_) => return PerformanceExportOutcomeV1::Failed,
    };
    let Some(frozen) = recorder().frozen(&owner, &token) else {
        return PerformanceExportOutcomeV1::Expired;
    };
    tauri::async_runtime::spawn_blocking(move || {
        let Ok(bytes) = prisena_core::performance_capture_file::encode(
            &frozen.records,
            &frozen.preview,
            frozen.environment.clone(),
            frozen.clocks.clone(),
            frozen.facts,
        ) else {
            return PerformanceExportOutcomeV1::Failed;
        };
        if recorder().frozen(&owner, &token).is_none() {
            return PerformanceExportOutcomeV1::Expired;
        }
        if atomic_write(&path, &bytes).is_ok() {
            PerformanceExportOutcomeV1::Saved
        } else {
            PerformanceExportOutcomeV1::Failed
        }
    })
    .await
    .unwrap_or(PerformanceExportOutcomeV1::Failed)
}
/// Retain the selected parent descriptor, create an exclusive 0600 candidate,
/// sync and atomically replace the selected leaf. RAII cleans every failure.
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), ()> {
    if bytes.len() > MAX_EXPORT_BYTES {
        return Err(());
    }
    let (directory, target) = open_export_destination(path)?;
    atomic_write_at(&directory, target, bytes)
}

pub(crate) fn open_export_destination(path: &Path) -> Result<(File, &OsStr), ()> {
    let parent = path.parent().ok_or(())?;
    let target = path.file_name().ok_or(())?;
    let directory = File::from(
        rustix::fs::open(
            parent,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| ())?,
    );
    Ok((directory, target))
}

/// Atomically saves the caller's bounded bytes at a leaf in the held directory.
pub(crate) fn atomic_write_at(directory: &File, target: &OsStr, bytes: &[u8]) -> Result<(), ()> {
    struct Candidate<'a> {
        directory: &'a File,
        name: String,
        live: bool,
    }
    impl Drop for Candidate<'_> {
        fn drop(&mut self) {
            if self.live {
                let _ = rustix::fs::unlinkat(
                    self.directory,
                    self.name.as_str(),
                    rustix::fs::AtFlags::empty(),
                );
            }
        }
    }
    for _ in 0..16 {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|_| ())?;
        let name = format!(
            ".prisena-performance-{:032x}.tmp",
            u128::from_be_bytes(random)
        );
        let fd = match rustix::fs::openat(
            directory,
            name.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        ) {
            Ok(fd) => fd,
            Err(e) if e == rustix::io::Errno::EXIST => continue,
            Err(_) => return Err(()),
        };
        let mut candidate = Candidate {
            directory,
            name,
            live: true,
        };
        let mut file = File::from(fd);
        rustix::fs::fchmod(&file, Mode::RUSR | Mode::WUSR).map_err(|_| ())?;
        file.write_all(bytes).map_err(|_| ())?;
        file.sync_all().map_err(|_| ())?;
        rustix::fs::renameat(directory, candidate.name.as_str(), directory, target)
            .map_err(|_| ())?;
        candidate.live = false;
        return Ok(());
    }
    Err(())
}

async fn capture_environment<R: Runtime>(app: &AppHandle<R>) -> Result<CaptureEnvironment, String> {
    let settings = app
        .state::<crate::application_settings_runtime::ApplicationSettingsState>()
        .performance_settings()
        .await
        .map_err(|_| "performanceCaptureUnavailable".to_owned())?;
    let (plugins, identities) = app
        .state::<crate::format_plugin_runtime::FormatPluginRuntime>()
        .performance_plugins()?;
    let version = &app.package_info().version;
    Ok((
        PerformanceCaptureEnvironmentV1 {
            app_version: PerformanceAppVersionV1 {
                major: version.major,
                minor: version.minor,
                patch: version.patch,
                prerelease: !version.pre.is_empty(),
                build_metadata: !version.build.is_empty(),
            },
            build_profile: match option_env!("PRISENA_CAPTURE_PROFILE") {
                Some("debug") => PerformanceBuildProfileV1::Debug,
                Some("release") => PerformanceBuildProfileV1::Release,
                _ => PerformanceBuildProfileV1::Custom,
            },
            debug_assertions: cfg!(debug_assertions),
            os_version: {
                let version =
                    objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
                PerformanceOsVersionV1 {
                    major: version.majorVersion.try_into().unwrap_or(u16::MAX),
                    minor: version.minorVersion.try_into().unwrap_or(u16::MAX),
                    patch: version.patchVersion.try_into().unwrap_or(u16::MAX),
                }
            },
            selected_plugins: plugins,
            settings,
            device: capture_device(),
        },
        identities,
    ))
}

/// Read once per explicit Record/Watch start. No host/model names or system text.
fn capture_device() -> PerformanceDeviceV1 {
    let process = objc2_foundation::NSProcessInfo::processInfo();
    let bounded_cores = |n: usize| u16::try_from(n).ok().filter(|n| (1..=1024).contains(n));
    PerformanceDeviceV1 {
        chip_family: if cfg!(target_arch = "aarch64") {
            PerformanceChipFamilyV1::AppleSilicon
        } else {
            PerformanceChipFamilyV1::Unavailable
        },
        cpu_architecture: if cfg!(target_arch = "aarch64") {
            PerformanceCpuArchitectureV1::Arm64
        } else {
            PerformanceCpuArchitectureV1::Unavailable
        },
        processor_count: bounded_cores(process.processorCount()),
        active_processor_count: bounded_cores(process.activeProcessorCount()),
        physical_memory_bytes: Some(process.physicalMemory())
            .filter(|n| (1..=MAX_EXPORT_COUNT).contains(n)),
        thermal_state: match process.thermalState() {
            objc2_foundation::NSProcessInfoThermalState::Nominal => {
                PerformanceThermalStateV1::Nominal
            }
            objc2_foundation::NSProcessInfoThermalState::Fair => PerformanceThermalStateV1::Fair,
            objc2_foundation::NSProcessInfoThermalState::Serious => {
                PerformanceThermalStateV1::Serious
            }
            objc2_foundation::NSProcessInfoThermalState::Critical => {
                PerformanceThermalStateV1::Critical
            }
            _ => PerformanceThermalStateV1::Unavailable,
        },
        low_power_mode: if process.isLowPowerModeEnabled() {
            PerformanceLowPowerModeV1::Enabled
        } else {
            PerformanceLowPowerModeV1::Disabled
        },
        // A low-power flag does not establish AC/battery source; do not infer it.
        power_source: PerformancePowerSourceV1::Unavailable,
    }
}

pub(crate) fn dispatch_menu<R: Runtime>(
    app: &AppHandle<R>,
    mut request: PerformanceCaptureControlRequestV1,
) {
    let directory = app.state::<crate::editor_windows::EditorWindowDirectory>();
    let Some((_, owner)) = directory.focused_window_menu_target(app) else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if matches!(
            request,
            PerformanceCaptureControlRequestV1::SaveWatch { .. }
        ) {
            request = PerformanceCaptureControlRequestV1::SaveWatch {
                capture_generation: recorder()
                    .view(&owner, crate::plugin_performance::stderr_enabled())
                    .capture_generation,
            };
        }
        let applied = if starts_capture(&request) {
            let Ok(pending) = PendingCaptureStart::prepare(&app, &owner) else {
                return;
            };
            let Ok(environment) = capture_environment(&app).await else {
                return;
            };
            pending.complete(request, environment)
        } else {
            control_without_start(&app, &owner, request)
        };
        if applied.is_ok() {
            refresh_gates();
            publish(&app);
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn normal_and_stop_tail_use_the_same_bracketed_anchor_with_explicit_gap_error() {
        use prisena_format_plugin_host::contract::worker_diagnostics::{Edge, Record, Stage};
        use std::sync::atomic::AtomicU64;
        struct Clock(AtomicU64);
        impl prisena_core::performance_recorder::PerformanceClock for Clock {
            fn now_us(&self) -> u64 {
                self.0.load(Ordering::SeqCst)
            }
        }
        for invalid_bracket in [false, true] {
            let clock = Arc::new(Clock(AtomicU64::new(0)));
            let recorder = PerformanceRecorder::new(clock.clone());
            recorder
                .control(
                    "owner",
                    PerformanceCaptureControlRequestV1::Record {
                        extend_until_jobs_settle: false,
                    },
                )
                .unwrap();
            clock.0.store(1000, Ordering::SeqCst);
            let inputs = [(Edge::Begin, 1_500_000), (Edge::End, 2_500_000)]
                .into_iter()
                .map(
                    |(edge, tick)| prisena_format_plugin_host::WorkerDiagnosticObservation {
                        generation: 1,
                        owner: "owner".into(),
                        provider: "provider".into(),
                        epoch: "epoch".into(),
                        job: Some("host-job".into()),
                        operation: Some(
                            prisena_format_plugin_host::contract::OperationClassV1::EngineExecution,
                        ),
                        record: Record {
                            job: 1,
                            scope: 1,
                            tick,
                            value: 0,
                            auxiliary: 0,
                            stage: Stage::Finalize,
                            edge,
                            flags: 0,
                        },
                        clock_proved: true,
                        clock_uncertainty_us: Some(100),
                        dropped: 0,
                        endpoint_closed: false,
                        native_startup: None,
                    },
                )
                .collect();
            // The same helper feeds ordinary drain and acknowledged Stop tail.
            ingest_worker_inputs_at(
                &recorder,
                inputs,
                1_000_000,
                1000,
                if invalid_bracket { 500_000 } else { 3_000_000 },
            );
            clock.0.store(60_000_000, Ordering::SeqCst);
            recorder.tick();
            clock.0.store(61_000_000, Ordering::SeqCst);
            recorder.tick();
            let token = recorder.view("owner", false).capture_token.unwrap();
            let frozen = recorder.frozen("owner", &token).unwrap();
            if invalid_bracket {
                assert_eq!(frozen.records[0].start_us, None);
                assert!(frozen.clocks.is_empty());
            } else {
                assert_eq!(frozen.records[0].start_us, Some(500));
                assert_eq!(frozen.records[0].dur_us, 1000);
                assert_eq!(frozen.clocks[0].uncertainty_us, Some(2100));
                let json: serde_json::Value = serde_json::from_slice(
                    &prisena_core::performance_capture_file::encode(
                        &frozen.records,
                        &frozen.preview,
                        frozen.environment,
                        frozen.clocks,
                        frozen.facts,
                    )
                    .unwrap(),
                )
                .unwrap();
                assert_eq!(
                    json["prisena"]["manifest"]["clocks"][0]["uncertaintyUs"],
                    2100
                );
            }
        }
    }
    #[test]
    fn actual_native_emit_routes_state_and_flush_to_two_workspaces_and_owned_editor() {
        use std::sync::atomic::AtomicU64;
        use tauri::test::{mock_builder, mock_context, noop_assets};
        use tauri::{Listener, WebviewUrl, WebviewWindowBuilder};
        struct Clock(AtomicU64);
        impl prisena_core::performance_recorder::PerformanceClock for Clock {
            fn now_us(&self) -> u64 {
                self.0.load(Ordering::SeqCst)
            }
        }
        let clock = Arc::new(Clock(AtomicU64::new(0)));
        let recorder = PerformanceRecorder::new(clock.clone());
        recorder
            .control("a", PerformanceCaptureControlRequestV1::Watch)
            .unwrap();
        let app = mock_builder().build(mock_context(noop_assets())).unwrap();
        let mut state_events = Vec::new();
        let mut flush_events = Vec::new();
        for label in ["a", "b", "editor-a"] {
            let window = WebviewWindowBuilder::new(&app, label, WebviewUrl::default())
                .build()
                .unwrap();
            let states = Arc::new(Mutex::new(Vec::new()));
            let observed = states.clone();
            window.listen("prisena://performance-capture/changed", move |event| {
                observed
                    .lock()
                    .unwrap()
                    .push(serde_json::from_str::<serde_json::Value>(event.payload()).unwrap());
            });
            let flush = Arc::new(Mutex::new(Vec::new()));
            let observed = flush.clone();
            window.listen("prisena://performance-capture/flush", move |event| {
                observed.lock().unwrap().push(event.payload().to_owned());
            });
            state_events.push(states);
            flush_events.push(flush);
        }
        let owner_of = |label: &str| (label == "editor-a").then(|| "a".to_owned());
        publish_for(app.handle(), &recorder, false, owner_of);
        for (i, events) in state_events.iter().enumerate() {
            let events = events.lock().unwrap();
            assert_eq!(events.len(), 1);
            assert_eq!(events[0]["recordedHere"], i != 1);
        }
        recorder
            .control(
                "a",
                PerformanceCaptureControlRequestV1::SaveWatch {
                    capture_generation: 1,
                },
            )
            .unwrap();
        recorder.tick();
        publish_for(app.handle(), &recorder, false, owner_of);
        for (i, events) in state_events.iter().enumerate() {
            let events = events.lock().unwrap();
            assert_eq!(events.len(), 2);
            assert_eq!(events[1].get("captureToken").is_some(), i != 1);
        }
        publish_flush_for(
            app.handle(),
            "a",
            PerformanceCaptureFlushV1 {
                capture_generation: 1,
                snapshot_sequence: None,
            },
            owner_of,
        );
        for (i, events) in flush_events.iter().enumerate() {
            assert_eq!(events.lock().unwrap().len(), usize::from(i != 1));
        }
    }
    #[test]
    fn pending_command_and_menu_starts_cannot_resurrect_a_retired_owner() {
        for request in [
            PerformanceCaptureControlRequestV1::Record {
                extend_until_jobs_settle: false,
            },
            PerformanceCaptureControlRequestV1::Watch,
        ] {
            let recorder = PerformanceRecorder::new(Arc::new(MonotonicPerformanceClock::default()));
            let mut pending = PendingStarts::default();
            let token = pending.prepare("owner").unwrap();
            pending.retire("owner");
            recorder.retire_owner("owner");
            assert_eq!(
                pending
                    .complete("owner", token, || recorder.control("owner", request))
                    .unwrap_err(),
                "performanceCaptureOutOfScope"
            );
            assert!(!recorder.collecting());
            let replacement = pending.prepare("owner").unwrap();
            assert!(
                pending
                    .complete("owner", token, || panic!("old start cannot run"))
                    .is_err()
            );
            pending
                .complete("owner", replacement, || {
                    recorder.control("owner", PerformanceCaptureControlRequestV1::Watch)
                })
                .unwrap()
                .unwrap();
            assert!(recorder.collecting());
        }
    }
    #[test]
    fn pending_start_registry_is_bounded_and_latest_same_owner_request_wins() {
        let mut pending = PendingStarts::default();
        let first = pending.prepare("owner").unwrap();
        let latest = pending.prepare("owner").unwrap();
        assert!(
            pending
                .complete("owner", first, || panic!("superseded start cannot run"))
                .is_err()
        );
        for i in 0..63 {
            pending.prepare(&format!("owner-{i}")).unwrap();
        }
        assert!(pending.prepare("overflow").is_err());
        pending.complete("owner", latest, || ()).unwrap();
        pending.prepare("overflow").unwrap();
        assert_eq!(pending.owners.len(), 64);
    }

    use super::*;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn atomic_save_has_private_mode_and_replaces_symlink_without_following() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("capture.json");
        let victim = dir.path().join("victim");
        std::fs::write(&victim, b"private").unwrap();
        std::os::unix::fs::symlink(&victim, &target).unwrap();
        atomic_write(&target, b"{} ").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"{} ");
        assert_eq!(std::fs::read(&victim).unwrap(), b"private");
        assert_eq!(
            std::fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }
    #[test]
    fn failed_rename_and_oversize_leave_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("directory");
        std::fs::create_dir(&target).unwrap();
        assert!(atomic_write(&target, b"{}").is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        assert!(atomic_write(&dir.path().join("large"), &vec![0; MAX_EXPORT_BYTES + 1]).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
