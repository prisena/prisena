//! Fixed, best-effort adapter observations, independent of Job state.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::time::Duration;

use prisena_format_plugin_contract::grpc_wire::WorkerJobTiming;

/// One coarse phase an adapter can observe on its Job's local monotonic clock.
/// Queue wait belongs to the runtime and cannot be supplied by an adapter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerTimingStage {
    OpenSource,
    OpenRead,
    OpenDecode,
    OpenCapture,
    OpenDocument,
    QueryPlan,
    QueryExecute,
    QueryEncode,
    QueryMetrics,
}

impl WorkerTimingStage {
    const fn index(self) -> usize {
        match self {
            Self::OpenSource => 0,
            Self::OpenRead => 1,
            Self::OpenDecode => 2,
            Self::OpenCapture => 3,
            Self::OpenDocument => 4,
            Self::QueryPlan => 5,
            Self::QueryExecute => 6,
            Self::QueryEncode => 7,
            Self::QueryMetrics => 8,
        }
    }
}

#[derive(Default)]
struct TimingSlot {
    // 0: empty, 1: claimed, 2: complete. Readers never mistake a claimed
    // slot's initial value for an observed zero duration.
    state: AtomicU8,
    micros: AtomicU64,
}

impl TimingSlot {
    fn report(&self, elapsed: Duration) {
        if self
            .state
            .compare_exchange(0, 1, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
        {
            return;
        }
        self.micros
            .store(saturating_micros(elapsed), Ordering::Relaxed);
        self.state.store(2, Ordering::Release);
    }

    fn value(&self) -> Option<u64> {
        (self.state.load(Ordering::Acquire) == 2).then(|| self.micros.load(Ordering::Relaxed))
    }
}

pub(crate) fn saturating_micros(elapsed: Duration) -> u64 {
    elapsed.as_micros().min(u64::MAX as u128) as u64
}

/// One fixed allocation per execution; reporting uses only bounded atomics.
#[derive(Default)]
pub(crate) struct WorkerStageTiming {
    slots: [TimingSlot; 9],
}

impl WorkerStageTiming {
    pub(crate) fn report(&self, stage: WorkerTimingStage, elapsed: Duration) {
        self.slots[stage.index()].report(elapsed);
    }

    pub(crate) fn snapshot(&self) -> WorkerJobTiming {
        let value = |stage: WorkerTimingStage| self.slots[stage.index()].value();
        WorkerJobTiming {
            open_source_micros: value(WorkerTimingStage::OpenSource),
            open_read_micros: value(WorkerTimingStage::OpenRead),
            open_decode_micros: value(WorkerTimingStage::OpenDecode),
            open_capture_micros: value(WorkerTimingStage::OpenCapture),
            open_document_micros: value(WorkerTimingStage::OpenDocument),
            query_plan_micros: value(WorkerTimingStage::QueryPlan),
            query_execute_micros: value(WorkerTimingStage::QueryExecute),
            query_encode_micros: value(WorkerTimingStage::QueryEncode),
            query_metrics_micros: value(WorkerTimingStage::QueryMetrics),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "local release always-on terminal timing costs, separate from Off gate"]
    fn observability_fixed_timing_microbaseline() {
        use prisena_format_plugin_contract::performance_baseline::*;
        use prisena_format_plugin_contract::performance_micro_series as bench;
        let timing = WorkerStageTiming::default();
        timing.report(WorkerTimingStage::OpenRead, Duration::ZERO);
        let series = vec![
            bench!(
                PerformanceBaselineProducerV1::WorkerTiming,
                PerformanceBaselineMetricV1::WorkerTimingFirst,
                PerformanceBaselineModeV1::Off,
                100_000,
                || {
                    let t = WorkerStageTiming::default();
                    t.report(WorkerTimingStage::OpenRead, Duration::ZERO);
                    std::hint::black_box(t);
                },
                || {
                    std::hint::black_box(WorkerStageTiming::default());
                }
            ),
            bench!(
                PerformanceBaselineProducerV1::WorkerTiming,
                PerformanceBaselineMetricV1::WorkerTimingDuplicate,
                PerformanceBaselineModeV1::Off,
                100_000,
                || timing.report(WorkerTimingStage::OpenRead, Duration::ZERO),
                || ()
            ),
            bench!(
                PerformanceBaselineProducerV1::WorkerTiming,
                PerformanceBaselineMetricV1::WorkerTimingSnapshot,
                PerformanceBaselineModeV1::Off,
                100_000,
                || timing.snapshot(),
                || ()
            ),
            bench!(
                PerformanceBaselineProducerV1::WorkerTiming,
                PerformanceBaselineMetricV1::InstantNowElapsed,
                PerformanceBaselineModeV1::Off,
                100_000,
                || std::time::Instant::now().elapsed(),
                || Duration::ZERO
            ),
        ];
        println!(
            "prisena-performance-baseline {}",
            baseline_line(series).unwrap()
        );
    }

    #[test]
    fn absent_stages_stay_absent_and_observed_zero_is_not_absence() {
        let timing = WorkerStageTiming::default();
        assert_eq!(timing.snapshot(), WorkerJobTiming::default());
        timing.report(WorkerTimingStage::QueryPlan, Duration::ZERO);
        let snapshot = timing.snapshot();
        assert_eq!(snapshot.query_plan_micros, Some(0));
        assert_eq!(snapshot.query_execute_micros, None);
        assert_eq!(snapshot.open_read_micros, None);
        assert_eq!(snapshot.query_queue_wait_micros, None);
    }

    #[test]
    fn the_first_observation_wins_even_when_zero_or_saturated() {
        let timing = WorkerStageTiming::default();
        timing.report(WorkerTimingStage::OpenRead, Duration::ZERO);
        timing.report(WorkerTimingStage::OpenRead, Duration::from_micros(17));
        timing.report(WorkerTimingStage::QueryPlan, Duration::MAX);
        timing.report(WorkerTimingStage::QueryPlan, Duration::from_micros(1));
        let snapshot = timing.snapshot();
        assert_eq!(snapshot.open_read_micros, Some(0));
        assert_eq!(snapshot.query_plan_micros, Some(u64::MAX));
    }

    #[test]
    fn an_in_progress_slot_is_missing_instead_of_a_false_zero() {
        let timing = WorkerStageTiming::default();
        timing.slots[WorkerTimingStage::OpenSource.index()]
            .state
            .store(1, Ordering::Relaxed);
        assert_eq!(timing.snapshot().open_source_micros, None);
    }

    #[test]
    fn concurrent_reports_publish_one_complete_value_without_waiting() {
        let timing = WorkerStageTiming::default();
        std::thread::scope(|scope| {
            for micros in [11, 22, 33, 44] {
                let timing = &timing;
                scope.spawn(move || {
                    timing.report(WorkerTimingStage::OpenDecode, Duration::from_micros(micros));
                });
            }
        });
        assert!(matches!(
            timing.snapshot().open_decode_micros,
            Some(11 | 22 | 33 | 44)
        ));
        timing.report(WorkerTimingStage::OpenDecode, Duration::from_micros(55));
        assert!(matches!(
            timing.snapshot().open_decode_micros,
            Some(11 | 22 | 33 | 44)
        ));
    }
}
