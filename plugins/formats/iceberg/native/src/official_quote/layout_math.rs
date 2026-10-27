//! Locked-source collection request envelopes; bytes requested, not usable size.
use std::alloc::Layout;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Overflow;
pub fn add(a: usize, b: usize) -> Result<usize, Overflow> {
    a.checked_add(b)
        .filter(|&n| n <= isize::MAX as usize)
        .ok_or(Overflow)
}
pub fn mul(a: usize, b: usize) -> Result<usize, Overflow> {
    a.checked_mul(b)
        .filter(|&n| n <= isize::MAX as usize)
        .ok_or(Overflow)
}
pub fn sum(xs: &[usize]) -> Result<usize, Overflow> {
    xs.iter().try_fold(0, |n, &v| add(n, v))
}
pub fn align(n: usize, a: usize) -> Result<usize, Overflow> {
    if !a.is_power_of_two() {
        return Err(Overflow);
    }
    Ok(add(n, a - 1)? & !(a - 1))
}
pub fn vector(n: usize, t: Layout) -> Result<usize, Overflow> {
    if n == 0 || t.size() == 0 {
        return Ok(0);
    }
    let min = if t.size() == 1 {
        8
    } else if t.size() <= 1024 {
        4
    } else {
        1
    };
    mul(mul(n, 4)?.max(min), t.size())
}
fn buckets(n: usize, bytes: usize) -> Result<usize, Overflow> {
    if n == 0 {
        return Ok(0);
    }
    if n < 15 {
        let n = n.max(if bytes <= 1 { 7 } else { 3 });
        return Ok(if n < 4 {
            4
        } else if n < 8 {
            8
        } else {
            16
        });
    }
    (mul(n, 8)? / 7).checked_next_power_of_two().ok_or(Overflow)
}
pub fn hash(n: usize, entry: Layout) -> Result<usize, Overflow> {
    let last = buckets(n, entry.size())?;
    if last == 0 {
        return Ok(0);
    }
    let mut b = 4;
    let mut result = 0;
    // The selected standard/hashbrown source has Group WIDTH <=16. Using16
    // includes both generic8 and SIMD16 control suffix/padding. Sum every
    // geometric table request, including an earlier table still live at resize.
    loop {
        let a = entry.align().max(16);
        let table = add(align(mul(b, entry.size())?, a)?, add(b, 16)?)?;
        result = add(result, table)?;
        if b == last {
            break;
        }
        b = mul(b, 2)?;
        if b > last {
            return Err(Overflow);
        }
    }
    Ok(result)
}
pub fn btree(n: usize, key: Layout, value: Layout) -> Result<usize, Overflow> {
    if n == 0 {
        return Ok(0);
    }
    let a = key.align().max(value.align()).max(8);
    // Exact locked std source fields: parent pointer/index/len, eleven key and
    // value slots, internal twelve pointer edges. Four alignment gaps overbound
    // repr(Rust) ordering; internal Layout also overbounds every leaf Layout.
    let leaf = align(
        sum(&[12, mul(11, add(key.size(), value.size())?)?, mul(4, a - 1)?])?,
        a,
    )?;
    mul(add(n, 1)?, align(add(leaf, 96)?, a)?)
}
pub fn arc(t: Layout) -> Result<usize, Overflow> {
    let a = t.align().max(8);
    align(add(align(16, t.align())?, t.size())?, a)
}
/// Exact selected serde_json preserve_order / indexmap2.14 source family.
/// At the first insertion the index table owns four usize buckets and the
/// entry Vec has usable capacity3 of (HashValue usize,String,Value). Later
/// bucket thresholds have a lower per-entry peak. Four independent geometric
/// sequences overbound all index/entry requests and old+new overlap. Keeping
/// this per RAW entry also covers many distinct minimum-capacity objects.
pub fn json_map_entries(n: usize, value: Layout) -> Result<usize, Overflow> {
    // The existing locked OCF JSON policy admits this actual Value layout up
    // to80 bytes;80 is its source upper, not an equality for every compiled
    // niche/feature cohort. Bucket storage uses the ACTUAL typed layout below.
    // Caller/artifact proof still fixes serde_json151 + IndexMap2.14; this
    // size guard does not establish that source/feature cohort by itself.
    if value.size() == 0 || value.size() > 80 || value.align() != 8 {
        return Err(Overflow);
    }
    let bucket = align(add(32, value.size())?, 8)?;
    let first = add(hash(1, Layout::new::<usize>())?, mul(3, bucket)?)?;
    mul(n, mul(4, first)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn json_map_source_term_uses_the_actual_typed_value_layout_under_the_existing_ceiling() {
        let value = Layout::new::<serde_json::Value>();
        let actual = json_map_entries(1, value);
        eprintln!(
            "I1 actual JSON map source term: Value={:?}, quote={:?}",
            value, actual
        );
        assert!(value.size() <= 80);
        assert!(actual.unwrap() > 0);
        assert!(json_map_entries(1, Layout::from_size_align(88, 8).unwrap()).is_err());
    }
}
