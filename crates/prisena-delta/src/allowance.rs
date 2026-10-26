//! Final semantic arena policy allowance, independent of capture's cumulative
//! parsing account. Raw log/checkpoint Arc allocations belong to the SDK input
//! arena and are excluded here; owned semantic strings/trees are included.

use crate::*;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;
use std::mem::size_of;

// serde_json defaults to BTreeMap; the native engine unifies preserve_order,
// selecting IndexMap 2.14.0 and increasing Value's inline size. For B=6,
// 11*(String+Value) + 12 links + 64 bytes of header/padding must fit 2048B.
// This also dominates IndexMap's freshly deserialized geometric vector/hash
// capacity: <=4 slots/entry, each String+Value+hash, plus hash-table controls.
// DeltaJsonValue prevents remove/clear/reserve after admission, since Map's
// actual IndexMap capacity is private. Actual String/Vec capacities are separate.
// These are policy allowances, not malloc metadata/RSS measurements.
const JSON_NODE_ALLOWANCE: u64 = 2048;
const _: () = assert!(
    size_of::<String>() <= 24
        && 11 * (size_of::<String>() + size_of::<Value>()) + 12 * size_of::<usize>() + 64 <= 2048
        && 4 * (size_of::<String>() + size_of::<Value>() + size_of::<usize>() + 16) + 64 <= 2048
);
const BTREE_ENTRY_ALLOWANCE: u64 = 2048;
const BTREE_MAP_ALLOWANCE: u64 = 2048;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeltaAllowanceOverflow;
impl fmt::Display for DeltaAllowanceOverflow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Delta semantic retention allowance overflowed")
    }
}
impl std::error::Error for DeltaAllowanceOverflow {}

#[derive(Default)]
struct Account(u64);
impl Account {
    fn add(&mut self, n: u64) -> Result<(), DeltaAllowanceOverflow> {
        self.0 = self.0.checked_add(n).ok_or(DeltaAllowanceOverflow)?;
        Ok(())
    }
    fn usize(&mut self, n: usize) -> Result<(), DeltaAllowanceOverflow> {
        self.add(u64::try_from(n).map_err(|_| DeltaAllowanceOverflow)?)
    }
    fn vec<T>(&mut self, v: &Vec<T>) -> Result<(), DeltaAllowanceOverflow> {
        self.usize(
            v.capacity()
                .checked_mul(size_of::<T>())
                .ok_or(DeltaAllowanceOverflow)?,
        )
    }
    fn string(&mut self, s: &String) -> Result<(), DeltaAllowanceOverflow> {
        self.usize(s.capacity())
    }
    fn optional(&mut self, s: &Option<String>) -> Result<(), DeltaAllowanceOverflow> {
        if let Some(s) = s {
            self.string(s)?;
        }
        Ok(())
    }
    fn strings(&mut self, v: &Vec<String>) -> Result<(), DeltaAllowanceOverflow> {
        self.vec(v)?;
        for s in v {
            self.string(s)?;
        }
        Ok(())
    }
    fn map<K, V>(&mut self, map: &BTreeMap<K, V>) -> Result<(), DeltaAllowanceOverflow> {
        let n = u64::try_from(map.len()).map_err(|_| DeltaAllowanceOverflow)?;
        self.add(
            n.checked_mul(BTREE_ENTRY_ALLOWANCE)
                .and_then(|n| n.checked_add(BTREE_MAP_ALLOWANCE))
                .ok_or(DeltaAllowanceOverflow)?,
        )
    }
    fn value(&mut self, v: &Value) -> Result<(), DeltaAllowanceOverflow> {
        match v {
            Value::String(s) => self.string(s)?,
            Value::Array(v) => {
                self.vec(v)?;
                for item in v {
                    self.value(item)?;
                }
            }
            Value::Object(map) => {
                let n = u64::try_from(map.len()).map_err(|_| DeltaAllowanceOverflow)?;
                self.add(
                    n.checked_mul(BTREE_ENTRY_ALLOWANCE)
                        .and_then(|n| n.checked_add(BTREE_MAP_ALLOWANCE))
                        .ok_or(DeltaAllowanceOverflow)?,
                )?;
                for (key, value) in map {
                    self.string(key)?;
                    self.value(value)?;
                }
            }
            // Normal Number has no dynamic allocation. This also leaves a
            // full node for a feature-unified arbitrary-precision token,
            // bounded to 128 original bytes by admission.
            Value::Number(_) => self.add(2048)?,
            Value::Null | Value::Bool(_) => {}
        }
        Ok(())
    }
    fn protocol(&mut self, p: &DeltaProtocol) -> Result<(), DeltaAllowanceOverflow> {
        self.strings(&p.reader_features)?;
        self.strings(&p.writer_features)
    }
    fn string_map(
        &mut self,
        m: &BTreeMap<String, Option<String>>,
    ) -> Result<(), DeltaAllowanceOverflow> {
        self.map(m)?;
        for (key, value) in m {
            self.string(key)?;
            self.optional(value)?;
        }
        Ok(())
    }
    fn metadata(&mut self, m: &DeltaMetadata) -> Result<(), DeltaAllowanceOverflow> {
        self.string(&m.id)?;
        self.optional(&m.name)?;
        self.optional(&m.description)?;
        self.string(&m.format_provider)?;
        self.map(&m.format_options)?;
        for (key, value) in &m.format_options {
            self.string(key)?;
            self.value(value)?;
        }
        self.string(&m.schema.raw)?;
        self.value(&m.schema.json)?;
        self.vec(&m.schema.nodes)?;
        for node in &m.schema.nodes {
            self.string(&node.name)?;
            self.string(&node.data_type)?;
            self.optional(&node.physical_name)?;
        }
        self.strings(&m.partition_columns)?;
        self.string_map(&m.configuration)
    }
    fn identity(&mut self, id: &DeltaFileIdentity) -> Result<(), DeltaAllowanceOverflow> {
        self.string(&id.path)?;
        if let Some(d) = &id.deletion_vector {
            self.string(&d.path_or_inline)?;
        }
        Ok(())
    }
}

impl DeltaInspection {
    /// Independent final semantic-arena allowance for Session admission/seal.
    /// Includes final Vec capacities, owned String capacities, typed BTreeMap
    /// policy nodes and immutable recursive JSON ownership. Excludes shared raw bodies
    /// AND their Arc control blocks for logs/hints/checkpoint members/sidecars, which
    /// the SDK frozen-input audit already charges. Inline Arc handles are
    /// naturally included in Self/Vec slots. No cumulative dropped state is
    /// charged here; retained_bytes_upper_bound remains separate provenance.
    pub fn semantic_retained_allowance(&self) -> Result<u64, DeltaAllowanceOverflow> {
        let mut a = Account::default();
        a.usize(size_of::<Self>())?;
        a.protocol(&self.protocol)?;
        a.metadata(&self.metadata)?;
        a.vec(&self.history)?;
        for commit in &self.history {
            a.vec(&commit.actions)?;
            a.vec(&commit.change_data)?;
            for change in &commit.change_data {
                a.string(&change.raw_path)?;
                a.string(&change.relative_path)?;
                a.string_map(&change.partition_values)?;
            }
            if let Some(info) = &commit.commit_info {
                a.value(info)?;
            }
            a.optional(&commit.operation)?;
            if let Some(change) = &commit.metadata_change {
                a.string(&change.id)?;
                a.string(&change.schema_string)?;
                a.strings(&change.partition_columns)?;
            }
            if let Some(protocol) = &commit.protocol_change {
                a.protocol(protocol)?;
            }
        }
        a.vec(&self.active_files)?;
        for file in &self.active_files {
            a.identity(&file.identity)?;
            a.string(&file.relative_path)?;
            a.string_map(&file.partition_values)?;
            if let Some(dv) = &file.deletion_vector {
                a.string(&dv.identity.path_or_inline)?;
            }
            a.optional(&file.stats_raw)?;
            if let Some(stats) = &file.stats {
                a.value(stats)?;
            }
            if let Some(tags) = &file.tags {
                a.string_map(tags)?;
            }
            a.optional(&file.clustering_provider)?;
        }
        a.vec(&self.tombstones)?;
        for file in &self.tombstones {
            a.identity(&file.identity)?;
            a.string(&file.relative_path)?;
            if let Some(dv) = &file.deletion_vector {
                a.string(&dv.identity.path_or_inline)?;
            }
            a.string_map(&file.partition_values)?;
            a.string_map(&file.tags)?;
            a.optional(&file.stats_raw)?;
            if let Some(stats) = &file.stats {
                a.value(stats)?;
            }
        }
        a.vec(&self.transactions)?;
        for txn in &self.transactions {
            a.string(&txn.app_id)?;
        }
        a.vec(&self.domains)?;
        for domain in &self.domains {
            a.string(&domain.domain)?;
            a.string(&domain.configuration)?;
        }
        if let Some(base) = &self.recipe.base {
            a.protocol(&base.state.protocol)?;
            a.string(&base.state.metadata.id)?;
            a.string(&base.state.metadata.schema_string)?;
            a.strings(&base.state.metadata.partition_columns)?;
            a.string(&base.state.format_provider)?;
            a.map(&base.state.format_options)?;
            for (key, value) in &base.state.format_options {
                a.string(key)?;
                a.value(value)?;
            }
            a.string_map(&base.state.configuration)?;
            if let DeltaCheckpointInstance::Uuid { filename } = &base.instance {
                a.string(filename)?;
            }
            for members in [&base.members, &base.sidecars] {
                a.vec(members)?;
                for member in members {
                    a.string(&member.relative_path)?;
                    a.strings(&member.unprojected_fields)?;
                }
            }
            if let Some(metadata) = &base.checkpoint_metadata {
                a.string_map(&metadata.tags)?;
            }
            a.vec(&base.sidecar_declarations)?;
            for sidecar in &base.sidecar_declarations {
                a.string(&sidecar.raw_path)?;
                a.string(&sidecar.relative_path)?;
                a.string_map(&sidecar.tags)?;
            }
        }
        a.vec(&self.referenced_files)?;
        for r in &self.referenced_files {
            a.string(&r.raw_path)?;
            a.string(&r.relative_path)?;
        }
        a.vec(&self.captured_logs)?;
        for log in &self.captured_logs {
            a.string(&log.relative_path)?;
        }
        if let Some(last) = &self.last_checkpoint {
            a.value(&last.value)?;
        }
        a.vec(&self.checkpoint_versions)?;
        a.vec(&self.rows_unadmitted)?;
        for reason in &self.rows_unadmitted {
            match reason {
                DeltaRowUnadmitted::ReaderFeature(s)
                | DeltaRowUnadmitted::ColumnMapping(s)
                | DeltaRowUnadmitted::NonParquet(s) => a.string(s)?,
                _ => {}
            }
        }
        Ok(a.0)
    }
}

pub(crate) fn json_heap_allowance(stats: &prisena_json::JsonStats) -> Option<u64> {
    (stats.nodes as u64)
        .checked_mul(JSON_NODE_ALLOWANCE)?
        .checked_add((stats.string_source_bytes as u64).checked_mul(4)?)
}

#[cfg(test)]
pub(crate) mod allocation_tests {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    #[derive(Clone, Copy, Debug, Default)]
    pub(crate) struct AllocationStats {
        pub calls: usize,
        pub requested_bytes: usize,
        pub max_request: usize,
        pub live_requested_bytes: usize,
        pub peak_requested_bytes: usize,
        pub unmatched_deallocation_bytes: usize,
    }
    #[derive(Clone, Copy, Default)]
    struct Count {
        enabled: bool,
        stats: AllocationStats,
    }
    thread_local! {
        static COUNT: Cell<Count> = const { Cell::new(Count {
            enabled: false,
            stats: AllocationStats {
                calls: 0, requested_bytes: 0, max_request: 0,
                live_requested_bytes: 0, peak_requested_bytes: 0,
                unmatched_deallocation_bytes: 0,
            },
        }) };
    }
    struct Measured;
    #[global_allocator]
    static ALLOCATOR: Measured = Measured;
    fn allocated(bytes: usize) {
        let _ = COUNT.try_with(|cell| {
            let mut c = cell.get();
            if c.enabled {
                c.stats.calls = c.stats.calls.saturating_add(1);
                c.stats.requested_bytes = c.stats.requested_bytes.saturating_add(bytes);
                c.stats.max_request = c.stats.max_request.max(bytes);
                c.stats.live_requested_bytes = c.stats.live_requested_bytes.saturating_add(bytes);
                c.stats.peak_requested_bytes = c
                    .stats
                    .peak_requested_bytes
                    .max(c.stats.live_requested_bytes);
                cell.set(c);
            }
        });
    }
    fn deallocated(bytes: usize) {
        let _ = COUNT.try_with(|cell| {
            let mut c = cell.get();
            if c.enabled {
                c.stats.unmatched_deallocation_bytes = c
                    .stats
                    .unmatched_deallocation_bytes
                    .saturating_add(bytes.saturating_sub(c.stats.live_requested_bytes));
                c.stats.live_requested_bytes = c.stats.live_requested_bytes.saturating_sub(bytes);
                cell.set(c);
            }
        });
    }
    // Requested Layout sizes of this thread's synchronous call only. Realloc
    // conservatively overlaps the old/new blocks. Outside owners stay alive;
    // every new measured owner must drain before the closure returns. These
    // observations do not measure allocator internals or process RSS.
    unsafe impl GlobalAlloc for Measured {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            allocated(layout.size());
            let p = unsafe { System.alloc(layout) };
            if p.is_null() {
                deallocated(layout.size());
            }
            p
        }
        unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
            deallocated(layout.size());
            unsafe { System.dealloc(p, layout) }
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            allocated(layout.size());
            let p = unsafe { System.alloc_zeroed(layout) };
            if p.is_null() {
                deallocated(layout.size());
            }
            p
        }
        unsafe fn realloc(&self, p: *mut u8, old: Layout, new: usize) -> *mut u8 {
            allocated(new);
            let p = unsafe { System.realloc(p, old, new) };
            deallocated(if p.is_null() { new } else { old.size() });
            p
        }
    }
    pub(crate) fn count_allocations<T>(run: impl FnOnce() -> T) -> (T, AllocationStats) {
        assert!(
            !COUNT.with(|c| c.get().enabled),
            "allocation probes cannot nest"
        );
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                COUNT.with(|cell| {
                    let mut c = cell.get();
                    c.enabled = false;
                    cell.set(c);
                });
            }
        }
        COUNT.with(|cell| {
            cell.set(Count {
                enabled: true,
                ..Count::default()
            })
        });
        let reset = Reset;
        let value = run();
        let stats = COUNT.with(|cell| {
            let mut c = cell.get();
            c.enabled = false;
            cell.set(c);
            c.stats
        });
        drop(reset);
        (value, stats)
    }
    fn measured<T>(run: impl FnOnce() -> T) -> (T, usize) {
        let (value, stats) = count_allocations(run);
        assert_eq!(
            stats.live_requested_bytes, 0,
            "tracked values must drop before ending measurement: {stats:?}"
        );
        assert_eq!(
            stats.unmatched_deallocation_bytes, 0,
            "pre-existing owners must remain alive during measurement: {stats:?}"
        );
        (value, stats.peak_requested_bytes)
    }
    #[test]
    fn low_occupancy_btree_chain_exposes_old_formula_and_fits_admitted_allowances() {
        let mut raw = "0".to_owned();
        for _ in 0..32 {
            raw = format!("{{\"\":{raw}}}");
        }
        let stats = prisena_json::preflight(raw.as_bytes(), &Default::default(), || {
            Ok::<_, std::convert::Infallible>(())
        })
        .unwrap();
        let (semantic, peak) = measured(|| {
            let value: Value = serde_json::from_str(&raw).unwrap();
            let mut a = Account::default();
            a.value(&value).unwrap();
            drop(value);
            a.0
        });
        // BTreeMap's low-occupancy nodes expose both old underallowances;
        // preserve_order uses a larger inline Value and IndexMap's buffers.
        if size_of::<Value>() <= 32 {
            assert!(peak as u64 > stats.nodes as u64 * 256);
            assert!(peak as u64 > raw.len() as u64 * 96);
        }
        assert!(peak as u64 <= json_heap_allowance(&stats).unwrap());
        assert!(peak as u64 <= raw.len() as u64 * 256);
        assert!(peak as u64 <= semantic);
    }
    #[test]
    fn fresh_object_growth_and_cloning_fit_both_supported_map_backends() {
        for n in [0, 1, 2, 3, 4, 7, 8, 14, 15, 28, 29, 56, 57, 1024] {
            let raw = format!(
                "{{{}}}",
                (0..n)
                    .map(|index| format!("\"k{index}\":false"))
                    .collect::<Vec<_>>()
                    .join(",")
            );
            let stats = prisena_json::preflight(raw.as_bytes(), &Default::default(), || {
                Ok::<_, std::convert::Infallible>(())
            })
            .unwrap();
            let (semantic, peak) = measured(|| {
                let value: Value = serde_json::from_str(&raw).unwrap();
                let value = DeltaJsonValue::admitted(value);
                let clone = value.clone();
                let mut a = Account::default();
                a.value(&value).unwrap();
                a.value(&clone).unwrap();
                drop(clone);
                drop(value);
                a.0
            });
            assert!(peak as u64 <= json_heap_allowance(&stats).unwrap() * 2);
            assert!(peak as u64 <= raw.len() as u64 * 256 * 2);
            assert!(peak as u64 <= semantic);
        }
    }

    #[test]
    fn wide_arrays_and_escaped_strings_fit_final_json_capacity_audit() {
        let raw = format!(
            "{{\"\\u006b\":[{}]}}",
            std::iter::repeat_n("\"\\u4e2d\\u6587\"", 512)
                .collect::<Vec<_>>()
                .join(",")
        );
        let stats = prisena_json::preflight(raw.as_bytes(), &Default::default(), || {
            Ok::<_, std::convert::Infallible>(())
        })
        .unwrap();
        let ((semantic, retained), peak) = measured(|| {
            let value: Value = serde_json::from_str(&raw).unwrap();
            let mut a = Account::default();
            a.value(&value).unwrap();
            let retained = COUNT.with(|count| count.get().stats.live_requested_bytes);
            drop(value);
            (a.0, retained)
        });
        // The cumulative parse allowance covers the conservative overlap of
        // old/new realloc blocks. Final audit covers only the completed Value;
        // construction scratch and old Vec capacities have already drained.
        assert!(peak as u64 <= json_heap_allowance(&stats).unwrap());
        assert!(retained as u64 <= semantic);
    }
}

/// Original capture's copy invoice for the exact retained base metadata subset.
/// Stack visitor only; no clone/collection/allocation precedes the reservation.
#[cfg(any(feature = "checkpoints", test))]
pub(crate) fn checkpoint_state_copy_allowance(
    protocol: &DeltaProtocol,
    metadata: &DeltaMetadata,
) -> Result<u64, DeltaAllowanceOverflow> {
    let mut a = Account::default();
    a.protocol(protocol)?;
    a.string(&metadata.id)?;
    a.string(&metadata.schema.raw)?;
    a.strings(&metadata.partition_columns)?;
    a.string(&metadata.format_provider)?;
    a.map(&metadata.format_options)?;
    for (key, value) in &metadata.format_options {
        a.string(key)?;
        a.value(value)?;
    }
    a.string_map(&metadata.configuration)?;
    Ok(a.0)
}
