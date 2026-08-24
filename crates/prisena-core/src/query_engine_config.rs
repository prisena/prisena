//! The one adapter from application settings to the pinned query engine.
//!
//! Stored settings use stable Prisena keys; this module is the only place that
//! translates them into DataFusion calls, so a pinned-version upgrade that
//! renames, retires, or re-defaults an engine option changes this file and
//! never the durable document. It also carries the fixed policy bundled with
//! the settings feature: `information_schema` is always on, and recursive CTEs
//! are always off because a non-terminating recursive CTE would wedge the
//! single-run gate and no run cancellation exists yet.

use crate::application_preferences::EffectiveQueryEngine;
use datafusion::error::DataFusionError;
use datafusion::execution::context::SessionContext;
use datafusion::execution::disk_manager::{DiskManagerBuilder, DiskManagerMode};
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use datafusion::prelude::SessionConfig;
use std::sync::Arc;

const BYTES_PER_MEBIBYTE: usize = 1024 * 1024;
/// The whole configured pool may be reserved; Prisena runs one query at a time,
/// so there is no second consumer to hold memory back for.
const MEMORY_POOL_FRACTION: f64 = 1.0;

/// Builds the per-Run engine context from the settings in effect.
///
/// Every value has already been validated at commit, so this performs no
/// clamping: an out-of-range value can never reach it.
pub fn build_session_context(
    settings: EffectiveQueryEngine,
) -> Result<SessionContext, DataFusionError> {
    let mut config = SessionConfig::new()
        .with_batch_size(settings.batch_size as usize)
        // Bundled fixed policy, not a setting: read-only introspection through
        // `SHOW` and `information_schema.df_settings` suits an evidence-first
        // workbench and makes the effective engine configuration inspectable.
        .with_information_schema(true);

    // `0` means the engine chooses; only a positive value overrides it.
    if settings.target_partitions > 0 {
        config = config.with_target_partitions(settings.target_partitions as usize);
    }

    let options = config.options_mut();
    options.execution.parquet.pushdown_filters = settings.parquet_pushdown_filters;
    // Reordering is only meaningful under pushdown and is deliberately not a
    // separate setting; it follows the exposed toggle.
    options.execution.parquet.reorder_filters = settings.parquet_pushdown_filters;
    // Bundled fixed policy, not a setting: revisit when run cancellation ships.
    options.execution.enable_recursive_ctes = false;

    let mut runtime = RuntimeEnvBuilder::new();
    if let Some(memory_limit_mib) = settings.memory_limit_mib {
        let bytes = (memory_limit_mib as usize).saturating_mul(BYTES_PER_MEBIBYTE);
        runtime = runtime.with_memory_limit(bytes, MEMORY_POOL_FRACTION);
    }
    if !settings.disk_spill {
        runtime = runtime.with_disk_manager_builder(
            DiskManagerBuilder::default().with_mode(DiskManagerMode::Disabled),
        );
    }

    Ok(SessionContext::new_with_config_rt(
        config,
        Arc::new(runtime.build()?),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application_preferences::QueryEngineSection;

    fn effective_defaults() -> EffectiveQueryEngine {
        QueryEngineSection::default().effective()
    }

    #[test]
    fn defaults_reproduce_the_engine_defaults_plus_the_bundled_policy() {
        let context = build_session_context(effective_defaults()).expect("build a context");
        let state = context.state();
        let options = state.config().options();

        assert_eq!(options.execution.batch_size, 8_192);
        assert!(!options.execution.parquet.pushdown_filters);
        assert!(!options.execution.parquet.reorder_filters);
        assert!(
            options.catalog.information_schema,
            "information_schema is fixed-on policy"
        );
        assert!(
            !options.execution.enable_recursive_ctes,
            "recursive CTEs are fixed-off until run cancellation ships"
        );
    }

    #[test]
    fn automatic_partitions_leave_the_engine_choice_alone() {
        let automatic = build_session_context(effective_defaults()).expect("build a context");
        let engine_choice = automatic
            .state()
            .config()
            .options()
            .execution
            .target_partitions;

        let mut settings = effective_defaults();
        settings.target_partitions = 3;
        let pinned = build_session_context(settings).expect("build a pinned context");
        assert_eq!(
            pinned
                .state()
                .config()
                .options()
                .execution
                .target_partitions,
            3
        );
        assert_ne!(
            engine_choice, 0,
            "the engine resolves its own automatic partition count"
        );
    }

    #[test]
    fn every_exposed_setting_reaches_the_engine() {
        let settings = EffectiveQueryEngine {
            memory_limit_mib: Some(512),
            disk_spill: false,
            target_partitions: 2,
            batch_size: 1_024,
            parquet_pushdown_filters: true,
        };
        let context = build_session_context(settings).expect("build a context");
        let state = context.state();
        let options = state.config().options();

        assert_eq!(options.execution.batch_size, 1_024);
        assert_eq!(options.execution.target_partitions, 2);
        assert!(options.execution.parquet.pushdown_filters);
        assert!(options.execution.parquet.reorder_filters);
    }

    #[test]
    fn a_memory_limit_bounds_the_pool_that_is_otherwise_unbounded() {
        let unbounded = build_session_context(effective_defaults()).expect("build a context");
        assert_eq!(
            unbounded.runtime_env().memory_pool.reserved(),
            0,
            "an unused pool starts empty in either mode"
        );

        let mut settings = effective_defaults();
        settings.memory_limit_mib = Some(512);
        let bounded = build_session_context(settings).expect("build a bounded context");
        let pool = Arc::clone(&bounded.runtime_env().memory_pool);
        let consumer =
            datafusion::execution::memory_pool::MemoryConsumer::new("test").register(&pool);
        assert!(
            consumer.try_grow(usize::MAX).is_err(),
            "a bounded pool refuses an impossible reservation"
        );
        assert!(
            consumer.try_grow(1024).is_ok(),
            "a bounded pool still admits a reservation inside its limit"
        );
    }
}
