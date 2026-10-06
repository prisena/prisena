//! Export projection contains only closed vocabulary, dense ordinals and numbers.
use crate::host_api::{
    PluginPerformanceOperation as Operation, PluginPerformanceOutcome as Outcome,
    PluginPerformanceRealm as Realm, PluginPerformanceStage as Stage,
};
use crate::performance_capture::*;
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceCaptureManifestV1 {
    pub schema_version: PerformanceFileSchemaV1,
    pub capture: PerformanceCaptureFactsV1,
    pub unavailable: Vec<PerformanceUnavailableV1>,
    pub definitions: Vec<PerformanceMetricDefinitionV1>,
    pub frontend_build: PerformanceFrontendBuildV1,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<PerformanceCaptureEnvironmentV1>,
    #[schemars(length(max = 129))]
    pub clocks: Vec<PerformanceClockWindowV1>,
    pub os_version_available: bool,
    pub build_id: String,
    pub app_version: String,
    pub platform: PerformancePlatformV1,
    pub architecture: PerformanceArchitectureV1,
    pub precision: PerformancePrecisionV1,
    pub worker_terminal_timing_always_enabled: bool,
    pub recording_limit_seconds: u16,
    pub extension_limit_seconds: u16,
    pub watching_window_seconds: u16,
    pub record_capacity: u32,
    pub export_byte_capacity: u32,
    pub coverage: PerformanceCoverageV1,
    /// Native exports have no artifact/fixture proof. Local benchmark tooling
    /// may attach a validated context after measuring the exact artifacts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparison_context: Option<
        prisena_format_plugin_contract::performance_baseline::PerformanceComparisonContextV1,
    >,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
pub enum PerformanceFileSchemaV1 {
    #[serde(rename = "prisena-performance-capture-v1")]
    V1,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformancePlatformV1 {
    Macos,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceArchitectureV1 {
    Arm64,
    X86_64,
    Unknown,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformancePrecisionV1 {
    StructuralExact,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
pub enum PerformanceTracePhaseV1 {
    X,
    C,
    M,
    #[serde(rename = "i")]
    Instant,
}
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceTraceArgsV1 {
    pub seq: u32,
    pub window: u16,
    pub attempt: u32,
    pub job: u32,
    pub epoch: u16,
    pub provider: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_EXPORT_COUNT"))]
    pub value: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<PerformanceTraceLaneNameV1>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_EXPORT_COUNT"))]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_EXPORT_COUNT"))]
    pub calls: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = 64))]
    pub bytes_log2: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = 64))]
    pub calls_log2: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<PluginPerformanceCode>,
}
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PerformanceTraceEventV1 {
    pub name: PerformanceTraceNameV1,
    pub ph: PerformanceTracePhaseV1,
    pub pid: u8,
    pub tid: u32,
    pub ts: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dur: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub s: Option<PerformanceTraceScopeV1>,
    pub args: PerformanceTraceArgsV1,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
pub enum PerformanceTraceScopeV1 {
    #[serde(rename = "t")]
    Thread,
}
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceCaptureBodyV1 {
    pub manifest: PerformanceCaptureManifestV1,
    #[schemars(length(max = 512))]
    pub report: Vec<PerformanceReportRowV1>,
    pub records: Vec<PerformanceCaptureRecordV1>,
}
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceCaptureFileV1 {
    pub display_time_unit: PerformanceDisplayTimeUnitV1,
    pub trace_events: Vec<PerformanceTraceEventV1>,
    pub prisena: PerformanceCaptureBodyV1,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
pub enum PerformanceDisplayTimeUnitV1 {
    #[serde(rename = "ms")]
    Milliseconds,
}

pub fn preview(
    records: &[PerformanceCaptureRecordV1],
    coverage: PerformanceCoverageV1,
) -> PerformanceCapturePreviewV1 {
    preview_with_clocks(records, coverage, &[])
}
pub fn preview_with_clocks(
    records: &[PerformanceCaptureRecordV1],
    mut coverage: PerformanceCoverageV1,
    clocks: &[PerformanceClockWindowV1],
) -> PerformanceCapturePreviewV1 {
    #[derive(Default)]
    struct Group {
        durations: Vec<u64>,
        failed: u32,
        canceled: u32,
        count: u32,
        partial: u32,
        max_bytes: Option<u64>,
        max_calls: Option<u64>,
        max_calls_log2: Option<u8>,
    }
    let vault_jobs: std::collections::BTreeSet<_> = records
        .iter()
        .filter(|r| r.stage == Stage::VaultWait && r.job != 0)
        .map(|r| (r.window, r.job))
        .collect();
    let mut groups: BTreeMap<
        (Realm, Operation, Stage, bool, Option<PluginPerformanceCode>),
        Group,
    > = BTreeMap::new();
    for r in records {
        if !matches!(r.kind, PerformanceKind::Span | PerformanceKind::Summary)
            && !matches!(
                r.stage,
                Stage::QueryReservationPeak
                    | Stage::WorkerCohortReservationPeak
                    | Stage::QuerySpill
                    | Stage::QuerySpilledRows
                    | Stage::WorkerQueueReasons
                    | Stage::WorkerDiagnosticUnavailable
            )
        {
            continue;
        }
        let key = (
            r.realm,
            r.operation,
            r.stage,
            r.stage == Stage::NativeDispatch
                && r.job != 0
                && vault_jobs.contains(&(r.window, r.job)),
            if distinguishes_codes(r.stage) {
                r.code
            } else {
                None
            },
        );
        let group = groups.entry(key).or_default();
        if !matches!(r.outcome, Some(Outcome::Failed | Outcome::Canceled)) {
            group.count += 1;
        }
        group.max_bytes = group.max_bytes.max(r.bytes);
        group.max_calls = group.max_calls.max(r.calls);
        group.max_calls_log2 = group.max_calls_log2.max(r.calls_log2);
        match r.outcome {
            Some(Outcome::Failed) => group.failed += 1,
            Some(Outcome::Canceled) => group.canceled += 1,
            _ => {}
        }
        if matches!(
            r.code,
            Some(
                PluginPerformanceCode::NotObserved
                    | PluginPerformanceCode::Partial
                    | PluginPerformanceCode::StillRunningAtCutoff
                    | PluginPerformanceCode::MissingBegin
                    | PluginPerformanceCode::MissingEnd
            )
        ) || r.lane_partial == Some(true)
        {
            group.partial += 1;
            continue;
        }
        match r.outcome {
            Some(Outcome::Failed | Outcome::Canceled) => {}
            _ if matches!(r.kind, PerformanceKind::Span | PerformanceKind::Summary) => {
                group.durations.push(r.dur_us)
            }
            _ => {}
        }
    }
    let mut report = Vec::new();
    let mut summary = String::from(
        "Prisena local performance capture\nDurations are observed boundaries, not CPU time. Worker terminal timings have no observed start.\nEvent Timing: threshold 16 ms, duration quantum 8 ms; timestamp-to-registered-handler input delay is a separate distribution, neither is INP.\nMain-thread delay: lower-bound samples from 100 ms heartbeat, not LongTask counts; ambiguous suspension gaps excluded.\nReact actual/base: render elapsed/estimate, not CPU or commit duration; normal builds unavailable.\nRetained counts: logical ownership proxies, not physical WebContent memory. Editor projection spans are realm-local; cross-realm clocks require authenticated four-timestamp alignment with reported uncertainty.\nRefresh interval: observed visible/focused rAF opportunities, not advertised screen rate.\nWorker streams: genuine begin/end or partial lower bounds; missing begins remain unplaced. Native shared monotonic clock requires a subprocess round-trip proof.\nQueue reasons: observed set at scheduler decisions, not additive times. Query/cohort reservation peaks are ledger bytes, not RSS; exact executed Arc spill bytes/counts, row cardinality buckets. Open read/decode and aggregate two-call Query planning are summaries.\n",
    );
    let summary_group_limit = 120_usize.saturating_sub(summary.lines().count() + 4);
    let mut summary_groups = 0;
    for ((realm, operation, stage, vault, code), mut group) in groups {
        group.durations.sort_unstable();
        let n = group.durations.len();
        let median = if n == 0 {
            None
        } else if n % 2 == 1 {
            Some(group.durations[n / 2])
        } else {
            Some((group.durations[n / 2 - 1] + group.durations[n / 2]) / 2)
        };
        let p95 = if n < 20 {
            None
        } else {
            Some(group.durations[(n * 95).div_ceil(100) - 1])
        };
        let max = group.durations.last().copied();
        let row = PerformanceReportRowV1 {
            realm,
            operation,
            stage,
            variant: if vault {
                PerformanceReportVariantV1::WithVaultWait
            } else {
                PerformanceReportVariantV1::Ordinary
            },
            code,
            count: group.count,
            partial: (group.partial > 0).then_some(group.partial),
            max_bytes: group.max_bytes,
            max_calls: group.max_calls,
            max_calls_log2: group.max_calls_log2,
            failed: group.failed,
            canceled: group.canceled,
            median_us: median,
            p95_us: p95,
            max_us: max,
        };
        if summary_groups < summary_group_limit {
            let name = format!("{}/{}/{}", wire(&realm), wire(&operation), wire(&stage));
            let line = format!(
                "{name}{}{}: n={}, medianUs={}, p95Us={}, maxUs={}, failed={}, canceled={}\n",
                code.map_or_else(String::new, |code| format!(" · {}", wire(&code))),
                if vault { " · withVaultWait" } else { "" },
                group.count,
                optional(median),
                optional(p95),
                optional(max),
                group.failed,
                group.canceled
            );
            let line = if matches!(
                stage,
                Stage::QueryReservationPeak
                    | Stage::WorkerCohortReservationPeak
                    | Stage::QuerySpill
                    | Stage::QuerySpilledRows
            ) {
                format!(
                    "{name}: n={}, maxBytes={}, maxCalls={}, cardinalityLog2={}, partial={}\n",
                    group.count,
                    optional(group.max_bytes),
                    optional(group.max_calls),
                    optional(group.max_calls_log2),
                    group.partial
                )
            } else {
                line
            };
            if summary.len() + line.len() <= 16384 - 1024 {
                summary.push_str(&line);
                summary_groups += 1
            }
        }
        report.push(row);
    }
    let omitted = report.len().saturating_sub(512);
    coverage.report_omitted_rows = omitted as u32;
    coverage.summary_omitted_rows = report.len().saturating_sub(summary_groups) as u32;
    report.truncate(512);
    let notice = format!(
        "Skipped uninspected Event Timing entries: {}{} (entries, not records).\nReport omitted rows: {omitted}; summary omitted rows: {}; summary lists {summary_groups} groups; export report is capped at 512 rows.\nUnavailable: {}\n",
        coverage.skipped_entries,
        if coverage.skipped_entries_saturated {
            " (lower bound: counter saturated)"
        } else {
            ""
        },
        coverage.summary_omitted_rows,
        unavailable(records, clocks)
            .iter()
            .map(wire)
            .collect::<Vec<_>>()
            .join(", ")
    );
    if summary.len() + notice.len() <= 16384 {
        summary.push_str(&notice);
    }
    PerformanceCapturePreviewV1 {
        definitions: Some(definitions()),
        unavailable: Some(unavailable(records, clocks)),
        record_count: records.len() as u32,
        unplaced_count: records
            .iter()
            .filter(|r| r.placement == PerformancePlacementV1::Unplaced)
            .count() as u32,
        before_capture_count: records
            .iter()
            .filter(|r| r.placement == PerformancePlacementV1::BeforeCapture)
            .count() as u32,
        unaligned_count: records
            .iter()
            .filter(|r| r.placement == PerformancePlacementV1::Unaligned)
            .count() as u32,
        coverage,
        report,
        summary,
    }
}
fn project(
    records: &[PerformanceCaptureRecordV1],
    coverage: &mut PerformanceCoverageV1,
) -> Vec<PerformanceTraceEventV1> {
    let mut events = Vec::new();
    type AxisLanes = BTreeMap<(u8, u16), Vec<Vec<(i64, i64)>>>;
    let mut lanes: AxisLanes = BTreeMap::new();
    let mut worker_axes: BTreeMap<(u16, u16), u16> = BTreeMap::new();
    let mut ordered: Vec<_> = records.iter().collect();
    ordered.sort_by_key(|r| (r.start_us.unwrap_or(i64::MAX), std::cmp::Reverse(r.dur_us)));
    for r in ordered {
        if r.placement != PerformancePlacementV1::Placed
            && r.placement != PerformancePlacementV1::Unaligned
        {
            continue;
        }
        let Some(start) = r.start_us.filter(|s| *s >= 0) else {
            continue;
        };
        let pid = match (r.realm, r.placement) {
            (Realm::NativeHost, _) => 1,
            (Realm::Webview, PerformancePlacementV1::Unaligned) => 3,
            (Realm::Webview, _) => 2,
            (Realm::Worker, _) => 4,
        };
        let (ph, dur, scope) = match r.kind {
            PerformanceKind::Summary => continue,
            PerformanceKind::Span => (PerformanceTracePhaseV1::X, Some(r.dur_us), None),
            PerformanceKind::Sample
                if r.bytes.is_some()
                    || r.calls.is_some()
                    || r.bytes_log2.is_some()
                    || r.calls_log2.is_some() =>
            {
                (PerformanceTracePhaseV1::C, None, None)
            }
            PerformanceKind::Sample => continue,
            PerformanceKind::Instant => (
                PerformanceTracePhaseV1::Instant,
                None,
                Some(PerformanceTraceScopeV1::Thread),
            ),
        };
        let axis = if pid == 4 {
            let next = worker_axes.len() as u16 + 1;
            *worker_axes.entry((r.window, r.epoch)).or_insert(next)
        } else if pid == 3 {
            r.clock
        } else {
            r.window
        };
        let end = start.saturating_add(r.dur_us as i64);
        let slots = lanes.entry((pid, axis)).or_default();
        let lane = if r.kind == PerformanceKind::Span {
            for stack in slots.iter_mut() {
                while stack.last().is_some_and(|(_, e)| *e <= start) {
                    stack.pop();
                }
            }
            if let Some(i) = slots
                .iter()
                .position(|stack| stack.last().is_none_or(|(s, e)| start >= *s && end <= *e))
            {
                slots[i].push((start, end));
                i
            } else if slots.len() < 64 {
                slots.push(vec![(start, end)]);
                slots.len() - 1
            } else {
                coverage.projection_omitted += 1;
                continue;
            }
        } else {
            0
        };
        events.push(PerformanceTraceEventV1 {
            name: PerformanceTraceNameV1::Stage(r.stage),
            ph,
            pid,
            tid: axis as u32 * 64 + lane as u32,
            ts: start,
            dur,
            s: scope,
            args: PerformanceTraceArgsV1 {
                seq: r.seq,
                window: r.window,
                attempt: r.attempt,
                job: r.job,
                epoch: r.epoch,
                provider: r.provider,
                value: if r.kind == PerformanceKind::Sample {
                    r.bytes
                        .or(r.calls)
                        .or(r.bytes_log2.map(u64::from))
                        .or(r.calls_log2.map(u64::from))
                } else {
                    None
                },
                name: None,
                bytes: r.bytes,
                calls: r.calls,
                bytes_log2: r.bytes_log2,
                calls_log2: r.calls_log2,
                code: r.code,
            },
        });
    }
    events
}
/// The caller supplies no paths or metadata strings. Immutable build constants
/// are the sole free strings in the manifest.
pub fn encode(
    records: &[PerformanceCaptureRecordV1],
    preview: &PerformanceCapturePreviewV1,
    environment: Option<PerformanceCaptureEnvironmentV1>,
    clocks: Vec<PerformanceClockWindowV1>,
    facts: PerformanceCaptureFactsV1,
) -> Result<Vec<u8>, &'static str> {
    let mut coverage = preview.coverage;
    let events = project(records, &mut coverage);
    let os_version_available = environment.is_some();
    let manifest = PerformanceCaptureManifestV1 {
        schema_version: PerformanceFileSchemaV1::V1,
        capture: facts,
        unavailable: unavailable(records, &clocks),
        definitions: definitions(),
        frontend_build: frontend_build(&clocks),
        environment,
        clocks,
        os_version_available,
        build_id: prisena_format_plugin_contract::BUILD_ID.into(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        platform: PerformancePlatformV1::Macos,
        architecture: if cfg!(target_arch = "aarch64") {
            PerformanceArchitectureV1::Arm64
        } else if cfg!(target_arch = "x86_64") {
            PerformanceArchitectureV1::X86_64
        } else {
            PerformanceArchitectureV1::Unknown
        },
        precision: PerformancePrecisionV1::StructuralExact,
        worker_terminal_timing_always_enabled: true,
        recording_limit_seconds: 60,
        extension_limit_seconds: 600,
        watching_window_seconds: 30,
        record_capacity: 40000,
        export_byte_capacity: MAX_EXPORT_BYTES as u32,
        coverage,
        comparison_context: None,
    };
    let mut file = PerformanceCaptureFileV1 {
        display_time_unit: PerformanceDisplayTimeUnitV1::Milliseconds,
        trace_events: metadata(),
        prisena: PerformanceCaptureBodyV1 {
            manifest,
            report: preview.report.clone(),
            records: Vec::new(),
        },
    };
    let fixed = serialized_len(&file)?;
    let mut remaining = MAX_EXPORT_BYTES
        .checked_sub(fixed.saturating_add(1024))
        .ok_or("performanceExportTooLarge")?;
    let mut retained = std::collections::BTreeSet::new();
    for bulk in [false, true] {
        for r in records.iter().filter(|r| {
            plugin_performance_stage_profile(r.stage)
                .is_some_and(|p| (p.class == PerformanceClass::Bulk) == bulk)
        }) {
            let size = serialized_len(r)?.saturating_add(1);
            if size <= remaining {
                remaining -= size;
                retained.insert(r.seq);
                file.prisena.records.push(r.clone());
            } else {
                file.prisena.manifest.coverage.export_omitted += 1;
            }
        }
        for event in events.iter().filter(|e| {
            e.name
                .stage()
                .and_then(plugin_performance_stage_profile)
                .is_some_and(|p| (p.class == PerformanceClass::Bulk) == bulk)
        }) {
            let size = serialized_len(event)?.saturating_add(1);
            if retained.contains(&event.args.seq) && size <= remaining {
                remaining -= size;
                file.trace_events.push(event.clone());
            } else {
                file.prisena.manifest.coverage.projection_omitted += 1;
            }
        }
    }
    let length = serialized_len(&file)?;
    if length > MAX_EXPORT_BYTES {
        return Err("performanceExportTooLarge");
    }
    let mut writer = BoundedWriter {
        bytes: Vec::with_capacity(length),
        maximum: MAX_EXPORT_BYTES,
    };
    serde_json::to_writer(&mut writer, &file).map_err(|_| "performanceExportFailed")?;
    Ok(writer.bytes)
}
struct CountingWriter(usize);
impl std::io::Write for CountingWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .ok_or_else(|| std::io::Error::other("length overflow"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn serialized_len<T: Serialize>(value: &T) -> Result<usize, &'static str> {
    let mut writer = CountingWriter(0);
    serde_json::to_writer(&mut writer, value).map_err(|_| "performanceExportFailed")?;
    Ok(writer.0)
}
struct BoundedWriter {
    bytes: Vec<u8>,
    maximum: usize,
}
impl std::io::Write for BoundedWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.maximum.saturating_sub(self.bytes.len()) {
            return Err(std::io::Error::other("export capacity"));
        };
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceUnavailableV1 {
    WorkerStarts,
    CpuTime,
    MemoryPeaks,
    SpillMetrics,
    QueueReasons,
    InProgressWorkerStages,
    EventTiming,
    InputHandlerTiming,
    ReactRenderDuration,
    PhysicalWebContentMemory,
    WindowOcclusion,
    RefreshInterval,
    ChipModel,
    PowerSource,
}

#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum PerformanceTraceNameV1 {
    Stage(Stage),
    Metadata(PerformanceTraceMetadataNameV1),
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
pub enum PerformanceTraceMetadataNameV1 {
    #[serde(rename = "process_name")]
    ProcessName,
}
impl PerformanceTraceNameV1 {
    fn stage(self) -> Option<Stage> {
        match self {
            Self::Stage(s) => Some(s),
            Self::Metadata(_) => None,
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceTraceLaneNameV1 {
    NativeHost,
    AlignedWebview,
    UnalignedWebview,
    Worker,
}
fn metadata() -> Vec<PerformanceTraceEventV1> {
    [
        (1, PerformanceTraceLaneNameV1::NativeHost),
        (2, PerformanceTraceLaneNameV1::AlignedWebview),
        (3, PerformanceTraceLaneNameV1::UnalignedWebview),
        (4, PerformanceTraceLaneNameV1::Worker),
    ]
    .into_iter()
    .map(|(pid, name)| PerformanceTraceEventV1 {
        name: PerformanceTraceNameV1::Metadata(PerformanceTraceMetadataNameV1::ProcessName),
        ph: PerformanceTracePhaseV1::M,
        pid,
        tid: 0,
        ts: 0,
        dur: None,
        s: None,
        args: PerformanceTraceArgsV1 {
            seq: 0,
            window: 0,
            attempt: 0,
            job: 0,
            epoch: 0,
            provider: 0,
            value: None,
            name: Some(name),
            bytes: None,
            calls: None,
            bytes_log2: None,
            calls_log2: None,
            code: None,
        },
    })
    .collect()
}

fn distinguishes_codes(stage: Stage) -> bool {
    matches!(
        stage,
        Stage::WorkerQueueReasons
            | Stage::EventTimingDuration
            | Stage::EventTimingInputDelay
            | Stage::InputHandlerDelay
            | Stage::ActionHandler
            | Stage::ReactRenderActual
            | Stage::ReactRenderBase
    )
}
fn definitions() -> Vec<PerformanceMetricDefinitionV1> {
    use PerformanceMetricDefinitionV1::*;
    vec![
        EventTimingThreshold16MsQuantum8Ms,
        InputTimeStampToRegisteredHandler,
        MainThreadDelayLowerBound100MsHeartbeat,
        ReactActualAndBaseRenderElapsed,
        LogicalRetainedCountsNotPhysicalMemory,
        RealmLocalProjectionBoundaries,
        ObservedRefreshIntervalNotAdvertisedRate,
        NativeSharedMonotonicClockRoundTrip,
        WorkerBeginsAndEndsOrPartial,
        QueryAndCohortReservationPeakNotRss,
        ExactExecutedArcSpillRowsBucketed,
        QueueReasonsObservedSetNotAdditive,
        InterleavedReadDecodeAndTwoCallPlanSummaries,
        SkippedEventTimingEntriesNotRecords,
    ]
}
fn frontend_build(clocks: &[PerformanceClockWindowV1]) -> PerformanceFrontendBuildV1 {
    let mut normal = false;
    let mut profiling = false;
    for environment in clocks.iter().filter_map(|c| c.environment) {
        normal |= environment.build == PerformanceFrontendBuildV1::Normal;
        profiling |= environment.build == PerformanceFrontendBuildV1::Profiling;
    }
    match (normal, profiling) {
        (true, true) => PerformanceFrontendBuildV1::Mixed,
        (true, false) => PerformanceFrontendBuildV1::Normal,
        (false, true) => PerformanceFrontendBuildV1::Profiling,
        _ => PerformanceFrontendBuildV1::Unavailable,
    }
}
/// The camelCase name a closed value has on the wire and in the preview table.
fn wire<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => "unavailable".into(),
    }
}
fn optional(value: Option<impl std::fmt::Display>) -> String {
    value.map_or_else(|| "unavailable".into(), |value| value.to_string())
}
fn unavailable(
    records: &[PerformanceCaptureRecordV1],
    clocks: &[PerformanceClockWindowV1],
) -> Vec<PerformanceUnavailableV1> {
    use PerformanceUnavailableV1::*;
    let mut missing = vec![
        CpuTime,
        PhysicalWebContentMemory,
        WindowOcclusion,
        ChipModel,
        PowerSource,
    ];
    if !records.iter().any(|r| {
        matches!(
            r.stage,
            Stage::WorkerSandboxInit | Stage::WorkerPhaseExecute
        ) && matches!(
            r.placement,
            PerformancePlacementV1::Placed | PerformancePlacementV1::BeforeCapture
        )
    }) {
        missing.push(WorkerStarts);
    }
    if !records
        .iter()
        .any(|r| r.stage == Stage::QueryReservationPeak)
    {
        missing.push(MemoryPeaks);
    }
    if !records
        .iter()
        .any(|r| r.stage == Stage::QuerySpill && r.calls.is_some() && r.bytes.is_some())
    {
        missing.push(SpillMetrics);
    }
    if !records.iter().any(|r| r.stage == Stage::WorkerQueueReasons) {
        missing.push(QueueReasons);
    }
    if !records
        .iter()
        .any(|r| r.code == Some(PluginPerformanceCode::StillRunningAtCutoff))
    {
        missing.push(InProgressWorkerStages);
    }
    if !clocks.iter().any(|c| {
        c.environment
            .is_some_and(|e| e.event_timing == PerformanceFeatureAvailabilityV1::Available)
    }) {
        missing.push(EventTiming);
    }
    if !records
        .iter()
        .any(|r| r.stage == Stage::InputHandlerDelay && r.outcome == Some(Outcome::Observed))
    {
        missing.push(InputHandlerTiming);
    }
    if !records
        .iter()
        .any(|r| r.stage == Stage::ReactRenderActual && r.outcome == Some(Outcome::Observed))
    {
        missing.push(ReactRenderDuration);
    }
    if !clocks.iter().any(|c| {
        c.environment
            .is_some_and(|e| e.refresh_interval_us.is_some())
    }) {
        missing.push(RefreshInterval);
    }
    missing
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn record(seq: u32, stage: Stage, start: i64, dur: u64) -> PerformanceCaptureRecordV1 {
        PerformanceCaptureRecordV1 {
            seq,
            realm: Realm::Webview,
            operation: Operation::Query,
            stage,
            kind: PerformanceKind::Span,
            placement: PerformancePlacementV1::Placed,
            start_us: Some(start),
            dur_us: dur,
            clock: 2,
            window: 1,
            attempt: 1,
            job: 1,
            epoch: 1,
            provider: 1,
            outcome: Some(Outcome::Observed),
            code: None,
            bytes: None,
            calls: None,
            bytes_log2: None,
            calls_log2: None,
            lane_partial: None,
        }
    }
    fn facts() -> PerformanceCaptureFactsV1 {
        PerformanceCaptureFactsV1 {
            mode: PerformanceCaptureModeV1::Recording,
            end_reason: PerformanceCaptureEndReasonV1::Deadline,
            duration_us: 60_000_000,
            extended: false,
            eligible_jobs_started: 0,
            eligible_jobs_pending: 0,
        }
    }
    #[test]
    fn report_statistics_exclude_failed_and_classify_vault_by_job() {
        let mut records: Vec<_> = (1..=20)
            .map(|i| record(i, Stage::JsonDecode, 0, i as u64))
            .collect();
        let mut failed = record(21, Stage::JsonDecode, 0, 999);
        failed.outcome = Some(Outcome::Failed);
        records.push(failed);
        let p = preview(&records, PerformanceCoverageV1::default());
        assert_eq!(p.report[0].count, 20);
        assert_eq!(p.report[0].median_us, Some(10));
        assert_eq!(p.report[0].p95_us, Some(19));
        assert_eq!(p.report[0].failed, 1);
        assert_eq!(p.report[0].max_us, Some(20));
        records.truncate(19);
        assert_eq!(
            preview(&records, PerformanceCoverageV1::default()).report[0].p95_us,
            None
        );
        let mut dispatch = record(1, Stage::NativeDispatch, 0, 100);
        dispatch.realm = Realm::NativeHost;
        let mut vault = dispatch.clone();
        vault.stage = Stage::VaultWait;
        vault.job = 2;
        assert_eq!(
            preview(
                &[dispatch.clone(), vault.clone()],
                PerformanceCoverageV1::default()
            )
            .report
            .iter()
            .find(|r| r.stage == Stage::NativeDispatch)
            .unwrap()
            .variant,
            PerformanceReportVariantV1::Ordinary
        );
        vault.job = 1;
        assert_eq!(
            preview(&[dispatch, vault], PerformanceCoverageV1::default())
                .report
                .iter()
                .find(|r| r.stage == Stage::NativeDispatch)
                .unwrap()
                .variant,
            PerformanceReportVariantV1::WithVaultWait
        );
    }
    #[test]
    fn projection_preserves_nesting_and_isolates_crossing_spans() {
        let records = vec![
            record(1, Stage::Dispatch, 0, 100),
            record(2, Stage::JsonDecode, 10, 20),
            record(3, Stage::PluginValidate, 35, 80),
            record(4, Stage::PluginDecode, 40, 10),
        ];
        let mut coverage = PerformanceCoverageV1::default();
        let events = project(&records, &mut coverage);
        assert_eq!(events[0].tid, events[1].tid);
        assert_ne!(events[0].tid, events[2].tid);
        for realm in [Realm::Webview, Realm::Worker] {
            let crossing: Vec<_> = (0..65)
                .map(|i| {
                    let mut r = record(i + 1, Stage::Dispatch, i as i64, 100);
                    r.realm = realm;
                    if realm == Realm::Worker {
                        r.stage = Stage::WorkerPhaseQueryExecute;
                        r.epoch = 1;
                    }
                    r
                })
                .collect();
            let preview = preview(&crossing, PerformanceCoverageV1::default());
            let json: serde_json::Value = serde_json::from_slice(
                &encode(&crossing, &preview, None, vec![], facts()).unwrap(),
            )
            .unwrap();
            assert_eq!(
                json["traceEvents"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|e| e["ph"] == "X")
                    .count(),
                64
            );
            assert_eq!(
                json["prisena"]["manifest"]["coverage"]["projectionOmitted"],
                1
            );
        }
    }
    #[test]
    fn worker_unplaced_summary_and_before_capture_never_become_x() {
        let mut worker = record(1, Stage::WorkerExecute, 0, 100);
        worker.realm = Realm::Worker;
        worker.start_us = None;
        worker.placement = PerformancePlacementV1::Unplaced;
        let mut summary = record(2, Stage::PluginModel, 0, 50);
        summary.kind = PerformanceKind::Summary;
        let mut before = record(3, Stage::Dispatch, -1, 5);
        before.placement = PerformancePlacementV1::BeforeCapture;
        assert!(
            project(
                &[worker, summary, before],
                &mut PerformanceCoverageV1::default()
            )
            .is_empty()
        );
    }
    #[test]
    fn unaligned_document_reload_gets_distinct_lanes_and_counter_value() {
        let mut a = record(1, Stage::JsonDecode, 0, 10);
        a.placement = PerformancePlacementV1::Unaligned;
        let mut b = a.clone();
        b.seq = 2;
        b.clock = 3;
        let mut count = record(3, Stage::RetainedSessions, 0, 0);
        count.kind = PerformanceKind::Sample;
        count.calls = Some(37);
        let events = project(&[a, b, count], &mut PerformanceCoverageV1::default());
        assert_eq!(events[0].pid, 3);
        assert_ne!(events[0].tid, events[1].tid);
        assert_eq!(events[2].args.value, Some(37));
    }
    #[test]
    fn widest_export_stays_under_sixteen_mib_and_retains_essential_first() {
        let records: Vec<_> = (1..=40000)
            .map(|seq| {
                let mut r = record(
                    seq,
                    if seq % 2 == 0 {
                        Stage::RetainedSessions
                    } else {
                        Stage::Dispatch
                    },
                    (seq as i64) * 1000,
                    999,
                );
                r.kind = if seq % 2 == 0 {
                    PerformanceKind::Sample
                } else {
                    PerformanceKind::Span
                };
                r.bytes = Some(1073741824);
                r.calls = Some(1000000);
                r.code = Some(PluginPerformanceCode::QueryResourcePolicyDraining);
                r.attempt = u32::MAX;
                r.job = u32::MAX;
                r.window = u16::MAX;
                r.epoch = u16::MAX;
                r.provider = u16::MAX;
                r
            })
            .collect();
        let preview = preview(&records, PerformanceCoverageV1::default());
        let bytes = encode(&records, &preview, None, Vec::new(), facts()).unwrap();
        assert!(bytes.len() <= MAX_EXPORT_BYTES);
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let retained = v["prisena"]["records"].as_array().unwrap();
        assert!(retained.len() >= 20000);
        assert!(retained[..20000].iter().all(|r| r["stage"] == "dispatch"));
        let seqs: std::collections::BTreeSet<_> = retained
            .iter()
            .map(|r| r["seq"].as_u64().unwrap())
            .collect();
        for e in v["traceEvents"].as_array().unwrap() {
            let seq = e["args"]["seq"].as_u64().unwrap();
            assert!(seq == 0 || seqs.contains(&seq));
        }
        assert!(
            v["prisena"]["manifest"]["coverage"]["exportOmitted"]
                .as_u64()
                .unwrap()
                > 0
        );
        assert!(preview.summary.len() <= 16384);
        assert!(preview.summary.lines().count() <= 120);
    }
    #[test]
    fn new_distributions_are_separate_and_full_summary_report_limits_include_notices() {
        let stages = [
            Stage::EventTimingDuration,
            Stage::EventTimingInputDelay,
            Stage::InputHandlerDelay,
            Stage::ActionHandler,
            Stage::ReactRenderActual,
            Stage::ReactRenderBase,
        ];
        let codes = [
            PluginPerformanceCode::PointerInput,
            PluginPerformanceCode::KeyboardInput,
            PluginPerformanceCode::ActionTab,
            PluginPerformanceCode::ActionTool,
            PluginPerformanceCode::ProfilerWorkbenchMount,
            PluginPerformanceCode::ProfilerWorkbenchUpdate,
            PluginPerformanceCode::ProfilerDocumentMount,
            PluginPerformanceCode::ProfilerResultGridUpdate,
            PluginPerformanceCode::ProfilerToolsMount,
            PluginPerformanceCode::ProfilerEditorProjectionNestedUpdate,
        ];
        let operations = [
            Operation::Job,
            Operation::Open,
            Operation::Query,
            Operation::Generate,
            Operation::DataPreview,
            Operation::MetadataPreview,
        ];
        let mut records = Vec::new();
        for stage in stages {
            for code in codes {
                for operation in operations {
                    for realm in [Realm::Webview, Realm::NativeHost] {
                        for _ in 0..20 {
                            let mut r = record(records.len() as u32 + 1, stage, 1, 3_600_000_000);
                            r.kind = plugin_performance_stage_profile(stage).unwrap().kind;
                            r.code = Some(code);
                            r.operation = operation;
                            r.realm = realm;
                            records.push(r);
                        }
                    }
                }
            }
        }
        let p = preview(&records, PerformanceCoverageV1::default());
        assert_eq!(p.report.len(), 512);
        assert!(p.summary.len() <= 16384);
        assert!(p.summary.lines().count() <= 120);
        assert!(p.summary.contains("Report omitted rows: 208"));
        assert!(p.report.iter().all(|row| row.p95_us == Some(3_600_000_000)));
        // This is the actual Rust-produced preview, including quantiles and closed codes.
        assert!(serde_json::to_vec(&p).unwrap().len() <= 256 * 1024);
        assert!(p.summary.contains("Unavailable:"));
        assert!(
            p.report
                .iter()
                .any(|r| r.code == Some(PluginPerformanceCode::KeyboardInput))
        );
        assert!(
            p.report
                .iter()
                .any(|r| r.code == Some(PluginPerformanceCode::PointerInput))
        );
        let bytes = encode(&records, &p, None, Vec::new(), facts()).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["prisena"]["report"].as_array().unwrap().len(), 512);
        assert_eq!(
            body["prisena"]["manifest"]["coverage"]["reportOmittedRows"],
            208
        );
        assert_eq!(
            body["prisena"]["manifest"]["coverage"]["summaryOmittedRows"]
                .as_u64()
                .unwrap(),
            720 - p
                .summary
                .lines()
                .filter(|l| l.starts_with("webview/") || l.starts_with("nativeHost/"))
                .count() as u64
        );
        assert_eq!(
            body["prisena"]["manifest"]["definitions"]
                .as_array()
                .unwrap()
                .len(),
            14
        );
        assert!(
            body["prisena"]["manifest"]["unavailable"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "physicalWebContentMemory")
        );
    }
    #[test]
    fn merged_report_omissions_include_resource_partial_and_queue_groups_without_fake_durations() {
        let mut records = Vec::new();
        for stage in [
            Stage::EventTimingDuration,
            Stage::EventTimingInputDelay,
            Stage::InputHandlerDelay,
            Stage::ActionHandler,
            Stage::ReactRenderActual,
            Stage::ReactRenderBase,
        ] {
            for operation in [
                Operation::Job,
                Operation::Open,
                Operation::Query,
                Operation::Generate,
                Operation::DataPreview,
                Operation::MetadataPreview,
            ] {
                for code in [
                    PluginPerformanceCode::ProfilerWorkbenchMount,
                    PluginPerformanceCode::ProfilerWorkbenchUpdate,
                    PluginPerformanceCode::ProfilerWorkbenchNestedUpdate,
                    PluginPerformanceCode::ProfilerDocumentMount,
                    PluginPerformanceCode::ProfilerDocumentUpdate,
                    PluginPerformanceCode::ProfilerDocumentNestedUpdate,
                    PluginPerformanceCode::ProfilerResultGridMount,
                    PluginPerformanceCode::ProfilerResultGridUpdate,
                    PluginPerformanceCode::ProfilerResultGridNestedUpdate,
                    PluginPerformanceCode::ProfilerToolsMount,
                    PluginPerformanceCode::ProfilerToolsUpdate,
                    PluginPerformanceCode::ProfilerToolsNestedUpdate,
                    PluginPerformanceCode::ProfilerEditorProjectionMount,
                    PluginPerformanceCode::ProfilerEditorProjectionUpdate,
                    PluginPerformanceCode::ProfilerEditorProjectionNestedUpdate,
                ] {
                    let mut r = record(records.len() as u32 + 1, stage, 0, 24_000);
                    r.operation = operation;
                    r.code = Some(code);
                    r.kind = plugin_performance_stage_profile(stage).unwrap().kind;
                    records.push(r);
                }
            }
        }
        records.truncate(490);
        for operation in [
            Operation::Job,
            Operation::Open,
            Operation::Query,
            Operation::Generate,
            Operation::DataPreview,
            Operation::MetadataPreview,
        ] {
            for stage in [
                Stage::QueryReservationPeak,
                Stage::WorkerCohortReservationPeak,
                Stage::QuerySpill,
                Stage::QuerySpilledRows,
            ] {
                let mut r = record(records.len() as u32 + 1, stage, 0, 0);
                r.realm = Realm::Worker;
                r.clock = 1;
                r.operation = operation;
                r.kind = PerformanceKind::Sample;
                if stage == Stage::QuerySpilledRows {
                    r.calls_log2 = Some(12);
                } else {
                    r.bytes = Some(2048);
                    r.calls = Some(3);
                }
                if stage == Stage::WorkerCohortReservationPeak {
                    r.code = Some(PluginPerformanceCode::Partial);
                    r.lane_partial = Some(true);
                }
                records.push(r);
            }
        }
        for code in [
            PluginPerformanceCode::QueueClassLimit,
            PluginPerformanceCode::QueueExecutionPermit,
            PluginPerformanceCode::QueueWeightedUnits,
            PluginPerformanceCode::QueueMemoryOvercommit,
            PluginPerformanceCode::QueueWindowRotation,
            PluginPerformanceCode::QueueProtectedHead,
        ] {
            let mut r = record(records.len() as u32 + 1, Stage::WorkerQueueReasons, 0, 0);
            r.realm = Realm::Worker;
            r.clock = 1;
            r.operation = Operation::Job;
            r.kind = PerformanceKind::Instant;
            r.code = Some(code);
            records.push(r);
        }
        let mut unavailable = record(
            records.len() as u32 + 1,
            Stage::WorkerDiagnosticUnavailable,
            0,
            0,
        );
        unavailable.realm = Realm::Worker;
        unavailable.clock = 1;
        unavailable.operation = Operation::Job;
        unavailable.kind = PerformanceKind::Instant;
        unavailable.code = Some(PluginPerformanceCode::NotObserved);
        records.push(unavailable);
        let mut peak = records
            .iter()
            .find(|r| r.operation == Operation::Job && r.stage == Stage::QueryReservationPeak)
            .unwrap()
            .clone();
        peak.seq = records.len() as u32 + 1;
        peak.bytes = Some(4096);
        records.push(peak);
        let p = preview(
            &records,
            PerformanceCoverageV1 {
                worker_tail_unavailable: 7,
                skipped_entries: 36,
                ..Default::default()
            },
        );
        assert_eq!(p.report.len(), 512);
        assert_eq!(p.coverage.report_omitted_rows, 9);
        let summary_groups = p
            .summary
            .lines()
            .filter(|l| {
                ["webview/", "nativeHost/", "worker/"]
                    .iter()
                    .any(|prefix| l.starts_with(prefix))
            })
            .count();
        assert_eq!(
            p.coverage.summary_omitted_rows as usize,
            521 - summary_groups
        );
        let bytes = encode(&records, &p, None, Vec::new(), facts()).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let coverage = &body["prisena"]["manifest"]["coverage"];
        assert_eq!(coverage["reportOmittedRows"], 9);
        assert_eq!(
            coverage["summaryOmittedRows"],
            p.coverage.summary_omitted_rows
        );
        assert_eq!(coverage["workerTailUnavailable"], 7);
        assert_eq!(coverage["skippedEntries"], 36);
        let rows = body["prisena"]["report"].as_array().unwrap();
        let peak = rows
            .iter()
            .find(|r| r["operation"] == "job" && r["stage"] == "queryReservationPeak")
            .unwrap();
        assert_eq!(peak["count"], 2);
        assert_eq!(peak["maxBytes"], 4096);
        let partial = rows
            .iter()
            .find(|r| r["operation"] == "job" && r["stage"] == "workerCohortReservationPeak")
            .unwrap();
        assert_eq!(partial["partial"], 1);
        assert_eq!(partial["maxBytes"], 2048);
        let queue = rows
            .iter()
            .filter(|r| r["stage"] == "workerQueueReasons")
            .collect::<Vec<_>>();
        assert_eq!(queue.len(), 6);
        for r in rows.iter().filter(|r| r["realm"] == "worker") {
            assert!(r.get("medianUs").is_none());
            assert!(r.get("p95Us").is_none());
            assert!(r.get("maxUs").is_none());
        }
        assert!(p.summary.lines().count() <= 120 && p.summary.len() <= 16384);
        assert!(serde_json::to_vec(&p).unwrap().len() <= 256 * 1024);
        assert!(bytes.len() <= 16 * 1024 * 1024);
    }
    #[test]
    fn summary_only_truncation_and_empty_previews_have_distinct_exact_group_counts() {
        let empty = preview(&[], PerformanceCoverageV1::default());
        assert_eq!(empty.coverage.report_omitted_rows, 0);
        assert_eq!(empty.coverage.summary_omitted_rows, 0);
        let mut records = Vec::new();
        for stage in [
            Stage::EventTimingDuration,
            Stage::EventTimingInputDelay,
            Stage::InputHandlerDelay,
            Stage::ActionHandler,
            Stage::ReactRenderActual,
            Stage::ReactRenderBase,
        ] {
            for operation in [
                Operation::Job,
                Operation::Open,
                Operation::Query,
                Operation::Generate,
                Operation::DataPreview,
                Operation::MetadataPreview,
            ] {
                for code in [
                    PluginPerformanceCode::KeyboardInput,
                    PluginPerformanceCode::PointerInput,
                    PluginPerformanceCode::OtherInput,
                    PluginPerformanceCode::ActionTab,
                ] {
                    let mut r = record(records.len() as u32 + 1, stage, 1, 1);
                    r.operation = operation;
                    r.code = Some(code);
                    r.kind = plugin_performance_stage_profile(stage).unwrap().kind;
                    records.push(r);
                }
            }
        }
        let p = preview(&records, PerformanceCoverageV1::default());
        assert_eq!(p.report.len(), 144);
        assert_eq!(p.coverage.report_omitted_rows, 0);
        assert!(p.coverage.summary_omitted_rows > 0);
        assert_eq!(
            p.coverage.summary_omitted_rows as usize,
            144 - p
                .summary
                .lines()
                .filter(|l| l.starts_with("webview/"))
                .count()
        );
        let body: serde_json::Value =
            serde_json::from_slice(&encode(&records, &p, None, vec![], facts()).unwrap()).unwrap();
        assert_eq!(
            body["prisena"]["manifest"]["coverage"]["reportOmittedRows"],
            0
        );
        assert_eq!(
            body["prisena"]["manifest"]["coverage"]["summaryOmittedRows"],
            p.coverage.summary_omitted_rows
        );
    }
    #[test]
    fn summary_lines_use_wire_names_and_explicit_unavailable_values() {
        let mut timing = record(1, Stage::EventTimingDuration, 0, 16_000);
        timing.code = Some(PluginPerformanceCode::PointerInput);
        let mut peak = record(2, Stage::QueryReservationPeak, 0, 0);
        peak.realm = Realm::Worker;
        peak.clock = 1;
        peak.kind = PerformanceKind::Sample;
        peak.bytes = Some(2048);
        let p = preview(&[timing, peak], PerformanceCoverageV1::default());
        for expected in [
            "Event Timing: threshold 16 ms, duration quantum 8 ms;",
            "lower-bound samples from 100 ms heartbeat",
            "webview/query/eventTimingDuration · pointerInput: n=1, medianUs=16000, p95Us=unavailable, maxUs=16000, failed=0, canceled=0",
            "worker/query/queryReservationPeak: n=1, maxBytes=2048, maxCalls=unavailable, cardinalityLog2=unavailable, partial=0",
            "export report is capped at 512 rows.",
            "Unavailable: cpuTime, physicalWebContentMemory, windowOcclusion",
        ] {
            assert!(p.summary.contains(expected), "{expected}\n{}", p.summary);
        }
        for debug in [
            "Some(",
            "None",
            "Webview",
            "PointerInput",
            "CpuTime",
            "[",
            "]",
        ] {
            assert!(!p.summary.contains(debug), "{debug}\n{}", p.summary);
        }
    }
    #[test]
    fn exports_omit_absent_optional_values_instead_of_writing_null() {
        // The capture schema allows null only inside the baseline comparison
        // context; unlimited settings, unknown device facts and an unmeasured
        // refresh interval are absent, never `null`.
        let settings = PerformanceSettingsV1 {
            query_memory_limit_mib: None,
            query_disk_spill: true,
            query_target_partitions: 0,
            query_executor_threads: 1,
            query_batch_size: 8192,
            session_retained_mib: 256,
            process_retained_mib: 1024,
            process_sessions: 32,
            open_deadline_seconds: 60,
            evidence_window_rows: 50,
            open_concurrency: 2,
            query_concurrency: 1,
            query_memory_mib: None,
            query_execution_units: None,
            generate_concurrency: 1,
            live_read_concurrency: 2,
            queued_jobs: 64,
            queued_jobs_per_window: 32,
            queued_parameters_mib: 64,
            control_timeout_seconds: 5,
            transfer_timeout_seconds: 30,
            credential_wait_seconds: 15,
            cancel_drain_seconds: 30,
            query_execution_seconds: None,
            generate_execution_seconds: None,
            result_rows: 500,
            result_batch_summaries: 64,
            result_cell_characters: 4096,
            result_payload_mib: 8,
            unclaimed_result_seconds: 600,
            unclaimed_results: 64,
            unclaimed_result_mib: 64,
        };
        let environment = PerformanceCaptureEnvironmentV1 {
            app_version: PerformanceAppVersionV1 {
                major: 0,
                minor: 0,
                patch: 0,
                prerelease: false,
                build_metadata: false,
            },
            build_profile: PerformanceBuildProfileV1::Debug,
            debug_assertions: true,
            os_version: PerformanceOsVersionV1 {
                major: 27,
                minor: 0,
                patch: 1,
            },
            selected_plugins: Vec::new(),
            settings,
            device: PerformanceDeviceV1 {
                chip_family: PerformanceChipFamilyV1::AppleSilicon,
                cpu_architecture: PerformanceCpuArchitectureV1::Arm64,
                processor_count: None,
                active_processor_count: None,
                physical_memory_bytes: None,
                thermal_state: PerformanceThermalStateV1::Nominal,
                low_power_mode: PerformanceLowPowerModeV1::Disabled,
                power_source: PerformancePowerSourceV1::Ac,
            },
        };
        let clocks = vec![PerformanceClockWindowV1 {
            clock: 2,
            window: 1,
            aligned: true,
            uncertainty_us: Some(997),
            environment: Some(PerformanceWebviewEnvironmentV1 {
                build: PerformanceFrontendBuildV1::Normal,
                event_timing: PerformanceFeatureAvailabilityV1::Unavailable,
                occlusion: PerformanceFeatureAvailabilityV1::Unavailable,
                refresh_interval_us: None,
            }),
        }];
        let records = [record(1, Stage::JsonDecode, 0, 10)];
        let p = preview(&records, PerformanceCoverageV1::default());
        let bytes = encode(&records, &p, Some(environment), clocks, facts()).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        fn nulls(value: &serde_json::Value, path: String, found: &mut Vec<String>) {
            match value {
                serde_json::Value::Null => found.push(path),
                serde_json::Value::Array(items) => {
                    for (i, item) in items.iter().enumerate() {
                        nulls(item, format!("{path}/{i}"), found)
                    }
                }
                serde_json::Value::Object(map) => {
                    for (key, item) in map {
                        if key != "comparisonContext" {
                            nulls(item, format!("{path}/{key}"), found)
                        }
                    }
                }
                _ => {}
            }
        }
        let mut found = Vec::new();
        nulls(&body, String::new(), &mut found);
        assert!(found.is_empty(), "{found:?}");
        let manifest = &body["prisena"]["manifest"];
        assert!(
            manifest["environment"]["settings"]
                .get("queryMemoryLimitMib")
                .is_none()
        );
        assert!(
            manifest["environment"]["device"]
                .get("processorCount")
                .is_none()
        );
        assert!(
            manifest["clocks"][0]["environment"]
                .get("refreshIntervalUs")
                .is_none()
        );
        assert_eq!(manifest["environment"]["settings"]["queryBatchSize"], 8192);
    }
    #[test]
    fn bounded_writer_rejects_overflow_without_partial_append() {
        let mut w = BoundedWriter {
            bytes: Vec::new(),
            maximum: 3,
        };
        w.write_all(b"abc").unwrap();
        assert!(w.write_all(b"d").is_err());
        assert_eq!(w.bytes, b"abc");
    }
}
