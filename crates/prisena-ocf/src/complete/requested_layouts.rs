//! Source-derived requested-Layout bounds for exact Rust commit
//! 48a229ceaefd4985c50990b14116b6d856af0985, aarch64-apple-darwin.
//! Prototype only; not compiled here. This is not allocator usable-size or RSS.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutBound {
    pub resident_bytes: usize,
    pub old_plus_new_peak_bytes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Overflow;

fn mul(a: usize, b: usize) -> Result<usize, Overflow> {
    a.checked_mul(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(Overflow)
}

fn add(a: usize, b: usize) -> Result<usize, Overflow> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(Overflow)
}

/// `requested_max` bounds len+additional at every amortized Vec growth, not
/// only its final length. Explicit reserve_exact/constructor bounds also belong
/// here if larger. Does not permit retained shrink/copy/clone owners for free.
pub fn vec_bound(
    initial_capacity: usize,
    requested_max: usize,
    element_bytes: usize,
) -> Result<LayoutBound, Overflow> {
    if element_bytes == 0 {
        return Ok(LayoutBound {
            resident_bytes: 0,
            old_plus_new_peak_bytes: 0,
        });
    }
    if requested_max <= initial_capacity {
        let bytes = mul(initial_capacity, element_bytes)?;
        return Ok(LayoutBound {
            resident_bytes: bytes,
            old_plus_new_peak_bytes: bytes,
        });
    }
    let minimum = if element_bytes == 1 {
        8
    } else if element_bytes <= 1024 {
        4
    } else {
        1
    };
    // Before the last growth c_old < required <= requested_max. Thus c_new
    // <= max(minimum, 2*requested_max), and old+new <= max(minimum,3*requested_max).
    let resident_capacity = initial_capacity.max(minimum).max(mul(requested_max, 2)?);
    let peak_capacity = initial_capacity.max(minimum).max(mul(requested_max, 3)?);
    Ok(LayoutBound {
        resident_bytes: mul(resident_capacity, element_bytes)?,
        old_plus_new_peak_bytes: mul(peak_capacity, element_bytes)?,
    })
}

fn align_up(bytes: usize, alignment: usize) -> Result<usize, Overflow> {
    if !alignment.is_power_of_two() {
        return Err(Overflow);
    }
    add(bytes, alignment - 1).map(|n| n & !(alignment - 1))
}

/// Exact hashbrown0.17.1 capacity-to-buckets formula for Group::WIDTH=8.
pub fn hash_buckets(capacity: usize, entry_bytes: usize) -> Result<usize, Overflow> {
    if capacity == 0 {
        return Ok(0);
    }
    if capacity < 15 {
        let minimum = if entry_bytes <= 1 { 7 } else { 3 };
        let capacity = capacity.max(minimum);
        return Ok(if capacity < 4 {
            4
        } else if capacity < 8 {
            8
        } else {
            16
        });
    }
    let adjusted = mul(capacity, 8)? / 7;
    adjusted.checked_next_power_of_two().ok_or(Overflow)
}

pub fn hash_table_bytes(
    buckets: usize,
    entry_bytes: usize,
    entry_alignment: usize,
) -> Result<usize, Overflow> {
    if buckets == 0 {
        return Ok(0);
    }
    if !buckets.is_power_of_two() || !entry_alignment.is_power_of_two() {
        return Err(Overflow);
    }
    let control_alignment = entry_alignment.max(8);
    let control_offset = align_up(mul(entry_bytes, buckets)?, control_alignment)?;
    let bytes = add(control_offset, add(buckets, 8)?)?;
    if bytes > (isize::MAX as usize).saturating_sub(control_alignment - 1) {
        return Err(Overflow);
    }
    Ok(bytes)
}

/// Bound for a fresh map, monotonically populated with bounded insert/reserve
/// requests and no deletions. `capacity_bound` bounds all reserve demands, not
/// just distinct key count; a clone of this map needs the separate clone term.
pub fn hash_map_bound(
    capacity_bound: usize,
    entry_bytes: usize,
    entry_alignment: usize,
) -> Result<LayoutBound, Overflow> {
    let buckets = hash_buckets(capacity_bound, entry_bytes)?;
    let resident_bytes = hash_table_bytes(buckets, entry_bytes, entry_alignment)?;
    let previous_buckets = if buckets <= 4 { 0 } else { buckets / 2 };
    Ok(LayoutBound {
        resident_bytes,
        old_plus_new_peak_bytes: add(
            resident_bytes,
            hash_table_bytes(previous_buckets, entry_bytes, entry_alignment)?,
        )?,
    })
}

/// Exact peak requested table storage for retaining a map while cloning it.
/// The clone keeps its full bucket count; it does not shrink to len.
#[cfg(test)]
pub fn hash_map_clone_table_peak(
    buckets: usize,
    entry_bytes: usize,
    entry_alignment: usize,
) -> Result<usize, Overflow> {
    mul(hash_table_bytes(buckets, entry_bytes, entry_alignment)?, 2)
}

/// ArcInner on the selected 64-bit ABI is two usize atomics followed by T.
/// A from-Vec/from-slice conversion overlaps this allocation with its source.
pub fn arc_layout(value_bytes: usize, value_alignment: usize) -> Result<usize, Overflow> {
    let alignment = value_alignment.max(8);
    let data_offset = align_up(16, value_alignment)?;
    align_up(add(data_offset, value_bytes)?, alignment)
}

/// Repr(Rust)-field-order-independent upper bound from exact BTree node fields.
/// Keys/value backing allocations are separate; this counts only node storage.
pub fn btree_internal_node_upper(
    key_bytes: usize,
    key_alignment: usize,
    value_bytes: usize,
    value_alignment: usize,
) -> Result<usize, Overflow> {
    let alignment = key_alignment.max(value_alignment).max(8);
    if !key_alignment.is_power_of_two() || !value_alignment.is_power_of_two() {
        return Err(Overflow);
    }
    let payload = add(12, mul(11, add(key_bytes, value_bytes)?)?)?;
    let leaf = align_up(add(payload, mul(4, alignment - 1)?)?, alignment)?;
    align_up(add(leaf, 96)?, alignment)
}

pub fn btree_nodes_during_parse(
    raw_entry_occurrences: usize,
    key_bytes: usize,
    key_alignment: usize,
    value_bytes: usize,
    value_alignment: usize,
) -> Result<usize, Overflow> {
    if raw_entry_occurrences == 0 {
        return Ok(0);
    }
    mul(
        add(raw_entry_occurrences, 1)?,
        btree_internal_node_upper(key_bytes, key_alignment, value_bytes, value_alignment)?,
    )
}

#[cfg(test)]
fn hash_usable_capacity(buckets: usize) -> usize {
    if buckets == 0 {
        0
    } else if buckets <= 8 {
        buckets - 1
    } else {
        buckets / 8 * 7
    }
}

/// Source-derived fresh serde_json1.0.151 preserve_order object bound.
/// Exact indexmap2.14.0 Core insertion reserves entry Vec EXACTLY to the
/// hashbrown0.17.1 usize-index table's usable capacity. N counts every raw
/// insertion attempt, including duplicate keys, not only final distinct len.
/// This counts map-owned index+Bucket layouts, not key backing strings, nested
/// payloads, public Value/Map object headers, or a separately retained clone.
/// `value_size` MUST be size_of::<serde_json::Value>() from the actual cohort;
/// String/usize/Value all have alignment8 on this selected ABI.
#[cfg(test)]
pub fn json_index_map_bound(n: usize, value_size: usize) -> Result<LayoutBound, Overflow> {
    if n == 0 {
        return Ok(LayoutBound {
            resident_bytes: 0,
            old_plus_new_peak_bytes: 0,
        });
    }
    let bucket_bytes = add(32, value_size)?; // HashValue usize8 + String24 + Value
    if bucket_bytes % 8 != 0 {
        return Err(Overflow);
    }
    let buckets = hash_buckets(n, 8)?;
    let previous_buckets = if buckets <= 4 { 0 } else { buckets / 2 };
    let entries = hash_usable_capacity(buckets);
    let previous_entries = hash_usable_capacity(previous_buckets);
    let table_bytes = hash_table_bytes(buckets, 8, 8)?;
    let previous_table_bytes = hash_table_bytes(previous_buckets, 8, 8)?;
    let resident_bytes = add(mul(entries, bucket_bytes)?, table_bytes)?;
    // Hash resize precedes push_entry/reserve_entries, so its old/new tables
    // coexist with only the old entries Vec; the later Vec realloc coexists
    // with only the new table. Never multiply both overlaps simultaneously.
    let index_growth_peak = add(
        mul(previous_entries, bucket_bytes)?,
        add(previous_table_bytes, table_bytes)?,
    )?;
    let entry_growth_peak = add(
        mul(add(previous_entries, entries)?, bucket_bytes)?,
        table_bytes,
    )?;
    Ok(LayoutBound {
        resident_bytes,
        old_plus_new_peak_bytes: resident_bytes.max(index_growth_peak).max(entry_growth_peak),
    })
}

/// Schema::Field's non-default inline members are 248B in the measured ABI.
/// Pass actual size_of::<Option<serde_json::Value>>() for each feature cohort.
#[cfg(test)]
pub fn avro_schema_field_layout(option_value_size: usize) -> Result<usize, Overflow> {
    align_up(add(248, option_value_size)?, 8)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zero_and_constructor_base_are_distinct() {
        assert_eq!(
            vec_bound(1024, 1, 32).unwrap(),
            LayoutBound {
                resident_bytes: 32768,
                old_plus_new_peak_bytes: 32768
            }
        );
        assert_eq!(
            vec_bound(0, 1, 32).unwrap(),
            LayoutBound {
                resident_bytes: 128,
                old_plus_new_peak_bytes: 128
            }
        );
        assert_eq!(vec_bound(1025, 1, 4).unwrap().resident_bytes, 4100);
        assert_eq!(vec_bound(0, 1, 0).unwrap().resident_bytes, 0);
    }
    #[test]
    fn growth_bounds_cover_old_and_new_requested_layouts() {
        assert_eq!(hash_map_clone_table_peak(4, 48, 8).unwrap(), 408);
        assert_eq!(
            vec_bound(1024, 1025, 32).unwrap(),
            LayoutBound {
                resident_bytes: 65600,
                old_plus_new_peak_bytes: 98400
            }
        );
        assert_eq!(hash_buckets(14, 48).unwrap(), 16);
        assert_eq!(hash_buckets(15, 48).unwrap(), 32);
        assert_eq!(hash_table_bytes(4, 48, 8).unwrap(), 204);
        assert_eq!(hash_table_bytes(32, 48, 8).unwrap(), 1576);
        assert_eq!(
            hash_map_bound(15, 48, 8).unwrap(),
            LayoutBound {
                resident_bytes: 1576,
                old_plus_new_peak_bytes: 2368
            }
        );
        assert_eq!(arc_layout(4100, 4).unwrap(), 4120);
    }
    #[test]
    fn indexmap_json_entries_track_index_capacity_and_sequential_growth() {
        assert_eq!(json_index_map_bound(0, 80).unwrap().resident_bytes, 0);
        assert_eq!(
            json_index_map_bound(1, 80).unwrap(),
            LayoutBound {
                resident_bytes: 380,
                old_plus_new_peak_bytes: 380
            }
        );
        assert_eq!(
            json_index_map_bound(4, 80).unwrap(),
            LayoutBound {
                resident_bytes: 864,
                old_plus_new_peak_bytes: 1200
            }
        );
        assert_eq!(
            json_index_map_bound(8, 80).unwrap(),
            LayoutBound {
                resident_bytes: 1720,
                old_plus_new_peak_bytes: 2504
            }
        );
        assert_eq!(
            json_index_map_bound(15, 80).unwrap(),
            LayoutBound {
                resident_bytes: 3432,
                old_plus_new_peak_bytes: 5000
            }
        );
        assert_eq!(avro_schema_field_layout(32).unwrap(), 280);
        assert_eq!(avro_schema_field_layout(80).unwrap(), 328);
        // Arithmetic regression only, not an allocator/RSS test.
        for n in 1..=8192 {
            let peak = json_index_map_bound(n, 80).unwrap().old_plus_new_peak_bytes;
            assert!(peak <= 380 * n);
            assert!(peak <= 752 * (n + 1));
        }
    }

    #[test]
    fn overflow_refuses_instead_of_wrapping() {
        assert!(vec_bound(0, usize::MAX, 32).is_err());
        assert!(hash_buckets(usize::MAX, 48).is_err());
        assert!(hash_table_bytes(1usize << 63, 48, 8).is_err());
        assert!(arc_layout(usize::MAX, 8).is_err());
        assert!(json_index_map_bound(usize::MAX, 80).is_err());
        assert!(json_index_map_bound(1, usize::MAX).is_err());
        assert!(avro_schema_field_layout(usize::MAX).is_err());
    }
}
