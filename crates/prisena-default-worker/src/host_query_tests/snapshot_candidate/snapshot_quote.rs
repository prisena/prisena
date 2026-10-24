//! TMP component candidate for DF55.1's actual fresh local SessionState snapshot.
//! Returns a concrete named component quote; it is NOT complete Preview admission.
//! Compiler/allocator/artifact and central-origin evidence remain external gates.

use std::alloc::Layout;
use std::collections::HashMap;
use std::hash::BuildHasher;
use std::mem::{align_of, size_of};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use datafusion::common::alias::AliasGenerator;
use datafusion::datasource::file_format::FileFormatFactory;
use datafusion::execution::context::SessionState;
use prisena_plugin_sdk::adapter::LocalLiveReadContext;

#[path = "config_census.rs"]
mod config_census;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SnapshotError {
    Arithmetic,
    PlatformLayout,
    UnknownMapCapacity,
    OpaqueTableExtension,
    StateBusy,
    WrongActualResources,
    UnexpectedDefaultPipeline,
    UnprovedMapHistory,
}
pub(super) type Result<T> = std::result::Result<T, SnapshotError>;

pub(super) fn add(a: usize, b: usize) -> Result<usize> {
    a.checked_add(b).ok_or(SnapshotError::Arithmetic)
}
fn mul(a: usize, b: usize) -> Result<usize> {
    a.checked_mul(b).ok_or(SnapshotError::Arithmetic)
}
fn up(n: usize, align: usize) -> Result<usize> {
    if !align.is_power_of_two() {
        return Err(SnapshotError::PlatformLayout);
    }
    Ok(add(n, align - 1)? & !(align - 1))
}
pub(super) fn arc_bytes<T>() -> Result<usize> {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| SnapshotError::Arithmetic)
}
fn cloned_slice_bytes<T>(values: &[T]) -> Result<usize> {
    // The selected Vec::clone uses to_vec: length, never old spare capacity.
    mul(values.len(), size_of::<T>())
}

/// Conditional on source-proven insert-only/clear-reset history. Public
/// HashMap::capacity is NOT the bucket count in the presence of tombstones.
/// The selected std/hashbrown clone preserves the original bucket allocation.
/// Accept only capacities representable by that exact source profile. A future
/// allocator/std/target is an independent gate; these public sizes do not prove it.
fn map_backing_bytes<K, V>(capacity: usize) -> Result<usize> {
    if capacity == 0 {
        return Ok(0);
    }
    let buckets = capacity
        .checked_next_power_of_two()
        .ok_or(SnapshotError::Arithmetic)?;
    let supported = if buckets <= 8 {
        buckets.saturating_sub(1)
    } else {
        mul(buckets, 7)? / 8
    };
    if buckets < 4 || supported != capacity {
        return Err(SnapshotError::UnknownMapCapacity);
    }
    let item = Layout::new::<(K, V)>();
    let control_align = item.align().max(8); // source-selected aarch64 Group WIDTH
    add(
        add(up(mul(buckets, item.size())?, control_align)?, buckets)?,
        8,
    )
}
pub(super) fn map_clone_bytes<V, S: BuildHasher>(map: &HashMap<String, V, S>) -> Result<usize> {
    let mut bytes = map_backing_bytes::<String, V>(map.capacity())?;
    for key in map.keys() {
        bytes = add(bytes, key.len())?;
    }
    Ok(bytes)
}
fn plain_arc_map_bytes<K, V, S: BuildHasher>(
    map: &datafusion::common::HashMap<K, V, S>,
) -> Result<usize> {
    // Only called for VarType (inline) -> Arc<VarProvider> in this module.
    map_backing_bytes::<K, V>(map.capacity())
}

/// Artifact feature alternatives from the pinned default-format constructor.
/// The native plugin's own cfg flags must NOT be used as the DF library flags.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DefaultFormatSet {
    JsonCsvArrow,
    WithParquet,
    WithAvro,
    WithParquetAndAvro,
}
impl DefaultFormatSet {
    fn count_and_key_bytes(self) -> (usize, usize) {
        match self {
            Self::JsonCsvArrow => (3, 12),
            Self::WithParquet => (4, 19),
            Self::WithAvro => (4, 16),
            Self::WithParquetAndAvro => (5, 23),
        }
    }
    fn clone_bytes(self) -> Result<usize> {
        let (count, key_bytes) = self.count_and_key_bytes();
        // Default source inserts 3..5 unique formats once into HashMap::new.
        let capacity = if count == 3 { 3 } else { 7 };
        add(
            map_backing_bytes::<String, Arc<dyn FileFormatFactory>>(capacity)?,
            key_bytes,
        )
    }
}

/// Explicit outstanding proof requirements. Producing this component value
/// does not supply these proofs, grant native rows or bypass the full Budget.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RequiredEvidence {
    CentralFreshConstructorAndNoMutation,
    ActualDataFusionArtifactFeatures,
    PinnedCompilerStdAllocatorRequestedLayouts,
    SourceInsertOnlyMapAllocationHistory,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct SnapshotParts {
    pub data_frame_state_box: usize,
    pub session_id: usize,
    pub analyzer_rewrites: usize,
    pub analyzer_rules: usize,
    pub expression_planners: usize,
    pub relation_planners: usize,
    pub logical_rules: usize,
    pub physical_rules: usize,
    pub table_functions: usize,
    pub scalar_functions: usize,
    pub higher_order_functions: usize,
    pub aggregate_functions: usize,
    pub window_functions: usize,
    pub table_factories: usize,
    pub default_file_formats: usize,
    pub table_options: usize,
    pub variable_providers: usize,
    pub statistics_providers: usize,
    pub new_execution_alias_generator: usize,
    pub fresh_prepared_plan_backing: usize,
    pub fresh_opaque_config_backing: usize,
}
impl SnapshotParts {
    pub(super) fn total(self) -> Result<usize> {
        [
            self.data_frame_state_box,
            self.session_id,
            self.analyzer_rewrites,
            self.analyzer_rules,
            self.expression_planners,
            self.relation_planners,
            self.logical_rules,
            self.physical_rules,
            self.table_functions,
            self.scalar_functions,
            self.higher_order_functions,
            self.aggregate_functions,
            self.window_functions,
            self.table_factories,
            self.default_file_formats,
            self.table_options,
            self.variable_providers,
            self.statistics_providers,
            self.new_execution_alias_generator,
            self.fresh_prepared_plan_backing,
            self.fresh_opaque_config_backing,
        ]
        .into_iter()
        .try_fold(0, add)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct SnapshotComponentQuote {
    pub parts: SnapshotParts,
    pub requires: [RequiredEvidence; 4],
}
impl SnapshotComponentQuote {
    pub(super) fn total(self) -> Result<usize> {
        self.parts.total()
    }
}

/// Borrowed price for the exact source-known fresh central callback. This API
/// intentionally returns a CONDITIONAL COMPONENT, not a native-admission token.
/// Production integration must lend an opaque actual-constructor witness from
/// the Worker source, binding no hidden state/format/prepare/opaque injection.
/// The four RequiredEvidence values remain present even when price returns Ok.
/// No boolean is interpreted as completion of any of those independent proofs.
pub(super) fn quote_fresh_snapshot_component(
    actual: &LocalLiveReadContext<'_>,
    formats: DefaultFormatSet,
) -> Result<SnapshotComponentQuote> {
    if !cfg!(all(
        target_os = "macos",
        target_arch = "aarch64",
        target_pointer_width = "64"
    )) || size_of::<usize>() != 8
        || size_of::<String>() != 24
        || size_of::<Vec<usize>>() != 24
        || align_of::<usize>() != 8
        || size_of::<HashMap<String, Arc<()>>>() != 48
    {
        return Err(SnapshotError::PlatformLayout);
    }
    let handle = actual.session.state_ref(); // Arc counter only; never state().
    let guard = handle.try_read().ok_or(SnapshotError::StateBusy)?;
    let state: &SessionState = &guard;
    if !Arc::ptr_eq(state.runtime_env(), &actual.task_context.runtime_env())
        || !Arc::ptr_eq(
            &state.runtime_env().memory_pool,
            actual.task_context.memory_pool(),
        )
        || !Arc::ptr_eq(
            state.config_options(),
            actual.task_context.session_config().options(),
        )
    {
        return Err(SnapshotError::WrongActualResources);
    }
    // Structural consistency only. Names/counts do not authenticate private mode
    // or implementation identity; the source-owned origin proof is still required.
    if state.session_id().len() != 36
        || state.analyzer().rules.len() != 2
        || !state.analyzer().function_rewrites.is_empty()
        || state.optimizers().len() != 25
        || state.physical_optimizers().len() != 21
    {
        return Err(SnapshotError::UnexpectedDefaultPipeline);
    }
    quote_borrowed_state(state, formats)
}
fn quote_borrowed_state(
    state: &SessionState,
    formats: DefaultFormatSet,
) -> Result<SnapshotComponentQuote> {
    // The actual fresh central profile has zero-capacity TableOptions maps.
    // Public HashMap::capacity() is items+growth_left (a lower bound in the
    // presence of deleted tombstones), so an arbitrary mutable map cannot be
    // reverse-priced from it. Require this closed fresh profile here. The
    // standalone config calculator prices insertion-only examples conditionally.
    let p = &state.table_options().parquet;
    if p.column_specific_options.capacity() != 0
        || p.key_value_metadata.capacity() != 0
        || p.crypto.factory_options.options.capacity() != 0
        || p.crypto
            .file_encryption
            .as_ref()
            .is_some_and(|v| v.column_encryption_properties.capacity() != 0)
        || p.crypto
            .file_decryption
            .as_ref()
            .is_some_and(|v| v.column_decryption_properties.capacity() != 0)
    {
        return Err(SnapshotError::UnprovedMapHistory);
    }
    // TableOptions opaque deep clones are rejected before cloning ANY snapshot.
    let table_options = config_census::table_options_clone_bytes(state.table_options())?;
    let variable_providers = state
        .execution_props()
        .var_providers
        .as_ref()
        .map_or(Ok(0), plain_arc_map_bytes)?;
    let statistics_providers = state
        .statistics_registry()
        .map_or(Ok(0), |registry| cloned_slice_bytes(registry.providers()))?;
    let parts = SnapshotParts {
        data_frame_state_box: Layout::new::<SessionState>().size(),
        session_id: state.session_id().len(),
        analyzer_rewrites: cloned_slice_bytes(&state.analyzer().function_rewrites)?,
        analyzer_rules: cloned_slice_bytes(&state.analyzer().rules)?,
        expression_planners: cloned_slice_bytes(state.expr_planners())?,
        // The actual root DF55.1 cohort includes SQL. This is the real borrowed
        // getter, not FunctionRegistry::expr_planners(), which clones a Vec.
        relation_planners: cloned_slice_bytes(state.relation_planners())?,
        logical_rules: cloned_slice_bytes(state.optimizers())?,
        physical_rules: cloned_slice_bytes(state.physical_optimizers())?,
        table_functions: map_clone_bytes(state.table_functions())?,
        scalar_functions: map_clone_bytes(state.scalar_functions())?,
        higher_order_functions: map_clone_bytes(state.higher_order_functions())?,
        aggregate_functions: map_clone_bytes(state.aggregate_functions())?,
        window_functions: map_clone_bytes(state.window_functions())?,
        table_factories: map_clone_bytes(state.table_factories())?,
        default_file_formats: formats.clone_bytes()?,
        table_options,
        variable_providers,
        statistics_providers,
        new_execution_alias_generator: arc_bytes::<AliasGenerator>()?,
        // Source-known fresh Worker constructor only. Not read from inaccessible
        // fields or inferred from public map lengths. Independent origin proof
        // is deliberately NOT represented as passed by this component API.
        fresh_prepared_plan_backing: 0,
        fresh_opaque_config_backing: 0,
    };
    let _ = parts.total()?;
    Ok(SnapshotComponentQuote {
        parts,
        requires: [
            RequiredEvidence::CentralFreshConstructorAndNoMutation,
            RequiredEvidence::ActualDataFusionArtifactFeatures,
            RequiredEvidence::PinnedCompilerStdAllocatorRequestedLayouts,
            RequiredEvidence::SourceInsertOnlyMapAllocationHistory,
        ],
    })
}
