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
    /// AND their Arc control blocks for captured_logs/last_checkpoint, which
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
mod allocation_tests {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    #[derive(Clone, Copy, Default)]
    struct Count {
        enabled: bool,
        live: usize,
        peak: usize,
    }
    thread_local! {static COUNT:Cell<Count>=const{Cell::new(Count{enabled:false,live:0,peak:0})};}
    struct Measured;
    #[global_allocator]
    static ALLOCATOR: Measured = Measured;
    fn change(old: usize, new: usize) {
        let _ = COUNT.try_with(|cell| {
            let mut c = cell.get();
            if c.enabled {
                c.live = c.live.saturating_sub(old).saturating_add(new);
                c.peak = c.peak.max(c.live);
                cell.set(c);
            }
        });
    }
    unsafe impl GlobalAlloc for Measured {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let p = unsafe { System.alloc(layout) };
            if !p.is_null() {
                change(0, layout.size());
            }
            p
        }
        unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
            change(layout.size(), 0);
            unsafe { System.dealloc(p, layout) }
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            let p = unsafe { System.alloc_zeroed(layout) };
            if !p.is_null() {
                change(0, layout.size());
            }
            p
        }
        unsafe fn realloc(&self, p: *mut u8, old: Layout, new: usize) -> *mut u8 {
            let p = unsafe { System.realloc(p, old, new) };
            if !p.is_null() {
                change(old.size(), new);
            }
            p
        }
    }
    fn measured<T>(f: impl FnOnce() -> T) -> (T, usize) {
        COUNT.with(|c| {
            c.set(Count {
                enabled: true,
                ..Count::default()
            })
        });
        let result = f();
        let count = COUNT.with(|c| {
            let old = c.get();
            c.set(Count::default());
            old
        });
        assert_eq!(
            count.live, 0,
            "tracked values must drop before ending measurement"
        );
        (result, count.peak)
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
        let (semantic, peak) = measured(|| {
            let value: Value = serde_json::from_str(&raw).unwrap();
            let mut a = Account::default();
            a.value(&value).unwrap();
            drop(value);
            a.0
        });
        assert!(peak as u64 <= json_heap_allowance(&stats).unwrap());
        assert!(peak as u64 <= semantic);
    }
}
