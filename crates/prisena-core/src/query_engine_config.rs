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
use serde::Serialize;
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

/// Why an engine option is not offered for editing.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum EngineOptionDisposition {
    /// Exposed as a setting the document can store.
    Editable,
    /// Read-only because the read-only SQL guard makes it unreachable.
    UnreachableUnderGuard,
    /// Read-only because nothing in Prisena consults it.
    NotConsulted,
    /// Read-only because changing it can make a Run report a wrong answer.
    CorrectnessHazard,
    /// Read-only because Prisena fixes it as implementation policy.
    FixedPolicy,
}

/// One engine option exactly as the pinned engine reports it, together with why
/// Prisena does or does not let it be edited. The description is the engine's
/// own text rather than a Prisena restatement.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineOption {
    pub key: String,
    pub value: Option<String>,
    pub description: String,
    pub disposition: EngineOptionDisposition,
}

/// Engine keys the settings surface offers for editing. Every other key is
/// projected read-only, so the closed vocabulary at the command boundary is
/// unchanged by this inventory.
const EDITABLE_KEYS: &[&str] = &[
    "datafusion.execution.batch_size",
    "datafusion.execution.target_partitions",
    "datafusion.execution.parquet.pushdown_filters",
];

/// Options whose value can change what a Run reports rather than how fast it
/// runs. They are shown for inspection but never offered for editing.
const CORRECTNESS_HAZARD_KEYS: &[&str] = &[
    "datafusion.optimizer.skip_failed_rules",
    "datafusion.execution.skip_physical_aggregate_schema_check",
    "datafusion.optimizer.enable_physical_uncorrelated_scalar_subquery",
    "datafusion.execution.enable_ansi_mode",
    "datafusion.sql_parser.enable_ident_normalization",
    "datafusion.sql_parser.parse_float_as_decimal",
    "datafusion.sql_parser.dialect",
    "datafusion.sql_parser.default_null_ordering",
    "datafusion.execution.time_zone",
];

/// Options Prisena never reads: it formats previews itself, builds one context
/// per Run so every cache is run-scoped, and registers exactly one table.
const NOT_CONSULTED_PREFIXES: &[&str] = &["datafusion.format.", "datafusion.catalog."];
const NOT_CONSULTED_KEYS: &[&str] = &[
    "datafusion.execution.meta_fetch_concurrency",
    "datafusion.execution.listing_table_ignore_subdirectory",
    "datafusion.execution.listing_table_factory_infer_partitions",
    "datafusion.explain.logical_plan_only",
    "datafusion.explain.physical_plan_only",
    "datafusion.explain.show_statistics",
    "datafusion.explain.show_sizes",
    "datafusion.explain.show_schema",
    "datafusion.explain.format",
    "datafusion.explain.tree_maximum_render_width",
    "datafusion.explain.analyze_level",
    "datafusion.explain.analyze_categories",
];

/// Writer-side options the read-only SQL guard makes unreachable.
const UNREACHABLE_MARKERS: &[&str] = &[
    "_output_file",
    "output_files",
    "keep_partition_by_columns",
    "objectstore_writer_buffer_size",
    "split_file_groups_by_statistics",
];

fn disposition_for(key: &str) -> EngineOptionDisposition {
    if EDITABLE_KEYS.contains(&key) {
        return EngineOptionDisposition::Editable;
    }
    if CORRECTNESS_HAZARD_KEYS.contains(&key) {
        return EngineOptionDisposition::CorrectnessHazard;
    }
    if NOT_CONSULTED_KEYS.contains(&key)
        || NOT_CONSULTED_PREFIXES
            .iter()
            .any(|prefix| key.starts_with(prefix))
    {
        return EngineOptionDisposition::NotConsulted;
    }
    if UNREACHABLE_MARKERS
        .iter()
        .any(|marker| key.contains(marker))
        || is_parquet_writer_key(key)
    {
        return EngineOptionDisposition::UnreachableUnderGuard;
    }
    EngineOptionDisposition::FixedPolicy
}

/// The Parquet namespace mixes reader and writer options; only the reader half
/// is reachable, so the writer half is named rather than pattern-guessed.
fn is_parquet_writer_key(key: &str) -> bool {
    const WRITER_FIELDS: &[&str] = &[
        "compression",
        "dictionary_enabled",
        "dictionary_page_size_limit",
        "statistics_enabled",
        "max_row_group_size",
        "column_index_truncate_length",
        "statistics_truncate_length",
        "data_page_row_count_limit",
        "encoding",
        "bloom_filter_on_write",
        "bloom_filter_fpp",
        "bloom_filter_ndv",
        "allow_single_file_parallelism",
        "maximum_parallel_row_group_writers",
        "maximum_buffered_record_batches_per_stream",
        "write_batch_size",
        "writer_version",
        "skip_arrow_metadata",
        "created_by",
        "data_pagesize_limit",
        "max_statistics_size",
        "content_defined_chunking",
    ];
    key.strip_prefix("datafusion.execution.parquet.")
        .is_some_and(|field| WRITER_FIELDS.contains(&field))
}

/// Projects every configuration option the pinned engine reports for the
/// settings in effect, so the surface can show the complete engine
/// configuration rather than only the handful it offers for editing.
pub fn engine_option_inventory(
    settings: EffectiveQueryEngine,
) -> Result<Vec<EngineOption>, DataFusionError> {
    let context = build_session_context(settings)?;
    let state = context.state();
    let mut options: Vec<EngineOption> = state
        .config()
        .options()
        .entries()
        .into_iter()
        .map(|entry| EngineOption {
            disposition: disposition_for(&entry.key),
            key: entry.key,
            value: entry.value,
            description: entry.description.to_owned(),
        })
        .collect();
    options.sort_by(|left, right| left.key.cmp(&right.key));
    Ok(options)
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

#[cfg(test)]
mod inventory_tests {
    use super::*;
    use crate::application_preferences::QueryEngineSection;
    use std::collections::BTreeMap;

    fn inventory() -> Vec<EngineOption> {
        engine_option_inventory(QueryEngineSection::default().effective())
            .expect("build the engine option inventory")
    }

    #[test]
    fn the_inventory_reports_the_whole_engine_configuration() {
        let options = inventory();
        assert!(
            options.len() > 100,
            "the pinned engine exposes far more than a handful of options, got {}",
            options.len()
        );
        assert!(
            options
                .iter()
                .all(|option| option.key.starts_with("datafusion."))
        );
        assert!(
            options.iter().all(|option| !option.description.is_empty()),
            "every option carries the engine's own description"
        );

        let mut sorted = options.clone();
        sorted.sort_by(|left, right| left.key.cmp(&right.key));
        assert_eq!(options, sorted, "the inventory is presented in key order");
    }

    #[test]
    fn every_editable_key_exists_in_the_pinned_engine() {
        let keys: Vec<String> = inventory().into_iter().map(|option| option.key).collect();
        for key in EDITABLE_KEYS
            .iter()
            .chain(CORRECTNESS_HAZARD_KEYS)
            .chain(NOT_CONSULTED_KEYS)
        {
            assert!(
                keys.iter().any(|candidate| candidate == key),
                "`{key}` is classified but the pinned engine does not report it"
            );
        }
    }

    #[test]
    fn the_editable_keys_are_exactly_the_settings_the_surface_offers() {
        let editable: Vec<String> = inventory()
            .into_iter()
            .filter(|option| option.disposition == EngineOptionDisposition::Editable)
            .map(|option| option.key)
            .collect();
        assert_eq!(
            editable,
            vec![
                "datafusion.execution.batch_size".to_owned(),
                "datafusion.execution.parquet.pushdown_filters".to_owned(),
                "datafusion.execution.target_partitions".to_owned(),
            ]
        );
    }

    #[test]
    fn a_hazard_is_never_offered_for_editing() {
        for option in inventory() {
            if CORRECTNESS_HAZARD_KEYS.contains(&option.key.as_str()) {
                assert_eq!(
                    option.disposition,
                    EngineOptionDisposition::CorrectnessHazard
                );
            }
        }
    }

    #[test]
    fn the_inventory_reflects_the_settings_actually_in_effect() {
        let mut settings = QueryEngineSection::default().effective();
        settings.batch_size = 1_024;
        settings.parquet_pushdown_filters = true;
        let by_key: BTreeMap<String, Option<String>> = engine_option_inventory(settings)
            .expect("build the inventory")
            .into_iter()
            .map(|option| (option.key, option.value))
            .collect();

        assert_eq!(
            by_key["datafusion.execution.batch_size"].as_deref(),
            Some("1024")
        );
        assert_eq!(
            by_key["datafusion.execution.parquet.pushdown_filters"].as_deref(),
            Some("true")
        );
        assert_eq!(
            by_key["datafusion.catalog.information_schema"].as_deref(),
            Some("true"),
            "the bundled fixed policy is visible in the inventory too"
        );
    }
}
