//! Bounded, data-free local experiment files. No runtime collection authority.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceComparisonContextV1 {
    #[schemars(regex(pattern = "^[0-9a-f]{40}$"))]
    pub source_sha: String,
    pub source_dirty: bool,
    #[schemars(regex(pattern = "^[0-9a-f]{64}$"))]
    pub worker_sha256: String,
    #[schemars(regex(pattern = "^[0-9a-f]{64}$"))]
    pub harness_sha256: String,
    #[schemars(regex(pattern = "^[0-9a-f]{16}$"))]
    pub build_id: String,
    #[schemars(regex(pattern = "^[0-9a-f]{64}$"))]
    pub configuration_sha256: String,
    #[schemars(regex(pattern = "^[0-9a-f]{64}$"))]
    pub fixture_sha256: String,
    #[schemars(range(max = 9007199254740991_u64))]
    pub fixture_bytes: u64,
    #[schemars(length(min = 1, max = 8))]
    pub features: Vec<PerformanceBaselineFeatureV1>,
    pub profile: PerformanceBaselineProfileV1,
    pub frontend: PerformanceBaselineFrontendV1,
    pub workload: PerformanceBaselineWorkloadV1,
    #[schemars(regex(pattern = "^[0-9]+\\.[0-9]+\\.[0-9]+$"))]
    pub rust_version: String,
    pub architecture: PerformanceBaselineArchitectureV1,
    #[schemars(range(min = 1, max = 4096))]
    pub logical_cores: u16,
    #[schemars(range(max = 9007199254740991_u64))]
    pub physical_memory_bytes: u64,
    pub background_load: PerformanceBaselineLoadV1,
    pub stderr: PerformanceBaselineStderrV1,
    pub runtime: PerformanceBaselineRuntimeV1,
    #[schemars(regex(pattern = "^[0-9]+\\.[0-9]+\\.[0-9]+$"))]
    pub runtime_version: String,
    #[schemars(default, regex(pattern = "^[0-9a-f]{64}$"))]
    pub frontend_sha256: Option<String>,
    #[schemars(default, range(min = 0.0, max = 4096.0))]
    pub load_average_1m: Option<f64>,
}
macro_rules! vocabulary {
    ($name:ident { $($variant:ident),* $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        #[serde(rename_all = "camelCase")]
        pub enum $name { $($variant),* }
    };
}
vocabulary!(PerformanceBaselineFeatureV1 {
    Parquet,
    Query,
    Generate,
    Csv
});
vocabulary!(PerformanceBaselineProfileV1 {
    Release,
    TestRelease,
    TestDev,
    ProductionJavascript
});
vocabulary!(PerformanceBaselineFrontendV1 {
    Normal,
    Profiling,
    Development,
    NativeOnly
});
vocabulary!(PerformanceBaselineWorkloadV1 {
    OffGates,
    WarmQuery,
    ColdWorkerOpen
});
vocabulary!(PerformanceBaselineArchitectureV1 { Arm64, X86_64 });
vocabulary!(PerformanceBaselineLoadV1 {
    ObservedIdle,
    ObservedBusy,
    Unavailable
});
vocabulary!(PerformanceBaselineStderrV1 { Disabled, Enabled });
vocabulary!(PerformanceBaselineRuntimeV1 {
    ConfinedWorkerProbe,
    InProcessRustProbe,
    BunProductionModules
});
vocabulary!(PerformanceBaselineModeV1 {
    Off,
    Recording,
    Watching,
    StderrOnly
});
vocabulary!(PerformanceBaselineBlockV1 { A1, B1, B2, A2 });
vocabulary!(PerformanceBaselineProducerV1 {
    NativeHost,
    HostLane,
    Worker,
    WorkerTiming,
    Webview,
    SpawnedHost
});
vocabulary!(PerformanceBaselineMetricV1 {
    HostCollecting,
    HostStarted,
    HostObserve,
    HostWorkerTiming,
    HostWireCounts,
    V1StderrSink,
    LaneReadyRead,
    LanePendingRead,
    LaneReadyWrite,
    LaneVectoredWrite,
    WorkerGeneration,
    WorkerScope,
    WorkerDeferredBegin,
    WorkerRecord,
    WorkerDeferRecord,
    WorkerEndWithoutBegin,
    WorkerStaleScopeDrop,
    WorkerExecutionGate,
    WorkerExecutionSummary,
    WorkerReportTimingDuplicate,
    WorkerTimingFirst,
    WorkerTimingDuplicate,
    WorkerTimingSnapshot,
    InstantNowElapsed,
    WebviewContext,
    WebviewCachedContext,
    WebviewMeasure,
    WebviewRecord,
    WarmQueryTerminal,
    WarmQueryResult,
    ColdSpawnReady,
    ColdOpenTerminal,
    ColdOpenClaim,
    ColdOpenTotal,
});
vocabulary!(PerformanceBaselineOutcomeV1 {
    Succeeded,
    Failed,
    Canceled
});

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceBaselineSampleV1 {
    pub block: PerformanceBaselineBlockV1,
    #[schemars(range(min = 1, max = 1000000000_u64))]
    pub iterations: u64,
    #[schemars(range(max = 9000000000000_u64))]
    pub elapsed_ns: u64,
    #[schemars(default, range(max = 9000000000000_u64))]
    pub baseline_ns: Option<u64>,
    pub outcome: PerformanceBaselineOutcomeV1,
    pub partial: bool,
    #[schemars(range(max = 4294967295_u64))]
    pub dropped_records: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceBaselineSeriesV1 {
    pub producer: PerformanceBaselineProducerV1,
    pub metric: PerformanceBaselineMetricV1,
    pub mode: PerformanceBaselineModeV1,
    /// Nominal clock quantum is unavailable unless independently established.
    #[schemars(default, range(min = 1, max = 1000000000_u64))]
    pub clock_resolution_ns: Option<u64>,
    #[schemars(range(min = 1, max = 1000000000_u64))]
    pub timer_pair_min_ns: u64,
    #[schemars(default)]
    pub capture_coverage: Option<PerformanceBaselineCaptureCoverageV1>,
    #[schemars(length(min = 1, max = 30))]
    pub samples: Vec<PerformanceBaselineSampleV1>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceBaselineCaptureCoverageV1 {
    /// Counters retain their own units; records, segments, entries and report
    /// rows cannot be added into one invented loss count.
    #[schemars(length(max = 24))]
    pub counters: Vec<PerformanceBaselineCoverageCountV1>,
    pub partial_records: u32,
    pub unplaced_records: u32,
    pub unaligned_records: u32,
    pub max_clock_uncertainty_us: u64,
}
vocabulary!(PerformanceBaselineCoverageKindV1 {
    RateLimited,
    QuotaExceeded,
    Invalid,
    Duplicate,
    LocalOverflow,
    AfterCutoff,
    IdentityOverflow,
    MissingSegments,
    ClosedRealms,
    MissingFinal,
    WorkerTailUnavailable,
    ExportOmitted,
    ReportOmittedRows,
    SummaryOmittedRows,
    ProjectionOmitted,
    SkippedEntries,
    SkippedEntriesSaturated,
    OtherOwnerRecords,
    OutsideWindow,
    UnalignedWindow,
});
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceBaselineCoverageCountV1 {
    pub kind: PerformanceBaselineCoverageKindV1,
    pub count: u64,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
pub enum PerformanceBaselineSchemaV1 {
    #[serde(rename = "prisena-performance-baseline-v1")]
    V1,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceBaselineFileV1 {
    pub schema_version: PerformanceBaselineSchemaV1,
    #[schemars(default)]
    pub comparison_context: Option<PerformanceComparisonContextV1>,
    #[schemars(length(min = 1, max = 64))]
    pub series: Vec<PerformanceBaselineSeriesV1>,
}

/// Serialization of unit-probe output only; the runner proves artifact facts.
pub fn baseline_line(
    series: Vec<PerformanceBaselineSeriesV1>,
) -> Result<String, serde_json::Error> {
    serde_json::to_string(&PerformanceBaselineFileV1 {
        schema_version: PerformanceBaselineSchemaV1::V1,
        comparison_context: None,
        series,
    })
}

/// Expanded only in explicitly ignored unit probes. No production call site.
#[macro_export]
macro_rules! performance_micro_series {
    ($producer:expr, $metric:expr, $mode:expr, $iterations:expr, $work:expr, $control:expr) => {{
        use $crate::performance_baseline::*;
        let mut work = $work;
        let mut control = $control;
        let iterations: u64 = $iterations;
        let mut resolution = u64::MAX;
        for _ in 0..1024 {
            let t = std::time::Instant::now();
            let n = t.elapsed().as_nanos() as u64;
            if n != 0 {
                resolution = resolution.min(n);
            }
        }
        let mut samples = Vec::with_capacity(24);
        for trial in 0..24 {
            let mut run = |measured: bool| {
                let t = std::time::Instant::now();
                for _ in 0..iterations {
                    if measured {
                        let _ = std::hint::black_box(work());
                    } else {
                        let _ = std::hint::black_box(control());
                    }
                }
                t.elapsed().as_nanos().min(9_000_000_000_000) as u64
            };
            let (elapsed_ns, baseline_ns) = if trial % 2 == 0 {
                let b = run(false);
                (run(true), b)
            } else {
                let w = run(true);
                (w, run(false))
            };
            let block = match ($mode, trial < 12) {
                (PerformanceBaselineModeV1::Off, true) => PerformanceBaselineBlockV1::A1,
                (PerformanceBaselineModeV1::Off, false) => PerformanceBaselineBlockV1::A2,
                (_, true) => PerformanceBaselineBlockV1::B1,
                (_, false) => PerformanceBaselineBlockV1::B2,
            };
            samples.push(PerformanceBaselineSampleV1 {
                block,
                iterations,
                elapsed_ns,
                baseline_ns: Some(baseline_ns),
                outcome: PerformanceBaselineOutcomeV1::Succeeded,
                partial: false,
                dropped_records: 0,
            });
        }
        PerformanceBaselineSeriesV1 {
            producer: $producer,
            metric: $metric,
            mode: $mode,
            clock_resolution_ns: None,
            timer_pair_min_ns: resolution.min(1_000_000_000),
            capture_coverage: None,
            samples,
        }
    }};
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vocabulary_rejects_paths_sql_and_unknown_fields() {
        assert!(serde_json::from_str::<PerformanceBaselineMetricV1>("\"/tmp/private\"").is_err());
        assert!(serde_json::from_str::<PerformanceBaselineModeV1>("\"SELECT secret\"").is_err());
        assert!(serde_json::from_str::<PerformanceBaselineSampleV1>(
            r#"{"block":"a1","iterations":1,"elapsedNs":1,"baselineNs":null,"outcome":"succeeded","partial":false,"droppedRecords":0,"pid":123}"#
        ).is_err());
    }
}

/// Local build evidence emitted only after inspecting actual verbose rustc calls.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceBuildProofV1 {
    #[schemars(regex(pattern = "^prisena-performance-build-proof-v1$"))]
    pub schema_version: String,
    #[schemars(regex(pattern = "^[0-9a-f]{40}$"))]
    pub source_sha: String,
    #[schemars(regex(pattern = "^[0-9]+\\.[0-9]+\\.[0-9]+$"))]
    pub rust_version: String,
    #[schemars(regex(pattern = "^[0-9a-f]{64}$"))]
    pub compiler_sha256: String,
    #[schemars(regex(pattern = "^[0-9a-f]{64}$"))]
    pub workspace_inputs_sha256: String,
    #[schemars(regex(pattern = "^[0-9a-f]{64}$"))]
    pub fixture_sha256: String,
    #[schemars(range(max = 9007199254740991_u64))]
    pub fixture_bytes: u64,
    #[schemars(range(min = 1, max = 10000))]
    pub workspace_dependency_files: u32,
    #[schemars(length(min = 1, max = 8))]
    pub artifacts: Vec<PerformanceBuildArtifactV1>,
}
vocabulary!(PerformanceBuildArtifactRoleV1 {
    Worker,
    HostHarness,
    LaneHarness,
    RuntimeHarness,
    DiagnosticsHarness,
    SpawnedHarness,
    ProductionJavascript
});
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceBuildArtifactV1 {
    pub role: PerformanceBuildArtifactRoleV1,
    #[schemars(regex(pattern = "^[0-9a-f]{64}$"))]
    pub sha256: String,
    #[schemars(regex(pattern = "^[0-9a-f]{64}$"))]
    pub compiler_invocation_sha256: String,
    pub optimized: bool,
    pub incremental: bool,
    pub debug_info: bool,
    pub selected_product_features: bool,
}
