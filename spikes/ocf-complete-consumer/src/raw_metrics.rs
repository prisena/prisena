//! ICEBERG-SIDE research visitor, intentionally outside neutral OCF policy.
//! Borrowed raw arrays are checked BEFORE any official HashMap normalization.
//! This module mints no OCF completion or format/source authority.
use arrow_array::{Array, BinaryArray, Int32Array, Int64Array, ListArray, StructArray};
use prisena_ocf::complete::{CompleteCause as Cause, CompleteControl as Control};

#[derive(Clone, Copy, Debug)]
pub(crate) struct BoundRule {
    pub exact: Option<usize>,
    pub max: usize,
    pub utf8: bool,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct FieldRule {
    pub id: i32,
    pub bound: BoundRule,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub max_pairs: usize,
    pub max_comparisons: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_pairs: 1024,
            max_comparisons: 1024 * 1024,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Observation {
    // Schema absence, row null, and present-empty remain different source facts.
    pub schema_columns: u8,
    pub nonnull_columns: u8,
    pub numeric_pairs: usize,
    pub binary_pairs: usize,
    pub comparisons: usize,
}
struct Work<'a, C: Control> {
    control: &'a mut C,
    remaining: usize,
    used: usize,
}
impl<C: Control> Work<'_, C> {
    fn step(&mut self) -> Result<(), Cause<C::Error>> {
        if self.remaining == 0 {
            return Err(Cause::Unsupported("raw metric comparison/work ceiling"));
        }
        self.control.checkpoint().map_err(Cause::Interrupted)?;
        self.remaining -= 1;
        self.used += 1;
        Ok(())
    }
}
const NUMERIC: [&str; 4] = [
    "column_sizes",
    "value_counts",
    "null_value_counts",
    "nan_value_counts",
];
const BINARY: [&str; 2] = ["lower_bounds", "upper_bounds"];
fn column<'a, E>(
    data: &'a StructArray,
    row: usize,
    name: &str,
) -> Result<Option<(&'a StructArray, std::ops::Range<usize>)>, Cause<E>> {
    let Some(column) = data.column_by_name(name) else {
        return Ok(None);
    };
    let list = column
        .as_any()
        .downcast_ref::<ListArray>()
        .ok_or(Cause::Unsupported(
            "raw metric must retain int-key record array",
        ))?;
    if row >= list.len() {
        return Err(Cause::Unsupported("raw metric row outside list"));
    }
    if list.is_null(row) {
        return Ok(None);
    };
    let offsets = list.value_offsets();
    let start = usize::try_from(offsets[row])
        .map_err(|_| Cause::Unsupported("raw metric negative offset"))?;
    let end = usize::try_from(offsets[row + 1])
        .map_err(|_| Cause::Unsupported("raw metric negative offset"))?;
    let records =
        list.values()
            .as_any()
            .downcast_ref::<StructArray>()
            .ok_or(Cause::Unsupported(
                "raw metric array item must be key/value record",
            ))?;
    if start > end || end > records.len() {
        return Err(Cause::Unsupported("raw metric item range"));
    }
    Ok(Some((records, start..end)))
}
// No HashSet/HashMap/copy/allocation. Pairwise comparison has a frozen explicit
// work cap and liveness checkpoint; duplicate identities cannot be overwritten.
pub(crate) fn validate<C: Control>(
    data: &StructArray,
    row: usize,
    rules: &[FieldRule],
    limits: Limits,
    control: &mut C,
) -> Result<Observation, Cause<C::Error>> {
    if row >= data.len()
        || data.is_null(row)
        || rules.len() > 4096
        || limits.max_pairs > 1024
        || limits.max_comparisons > 1024 * 1024
    {
        return Err(Cause::Unsupported("raw metric row/rules/profile bounds"));
    }
    let mut work = Work {
        control,
        remaining: limits.max_comparisons,
        used: 0,
    };
    for (n, rule) in rules.iter().enumerate() {
        work.step()?;
        if rule.id <= 0
            || rule.bound.max > 64 * 1024
            || rule.bound.exact.is_some_and(|n| n > rule.bound.max)
        {
            return Err(Cause::Unsupported("raw metric field rule"));
        }
        for prior in &rules[..n] {
            work.step()?;
            if prior.id == rule.id {
                return Err(Cause::Unsupported("raw metric field rules repeat ID"));
            }
        }
    }
    let mut observed = Observation::default();
    for (ordinal, name) in NUMERIC.into_iter().chain(BINARY).enumerate() {
        if data.column_by_name(name).is_some() {
            observed.schema_columns |= 1 << ordinal;
        }
        let Some((records, range)) = column(data, row, name)? else {
            continue;
        };
        observed.nonnull_columns |= 1 << ordinal;
        if range.len() > limits.max_pairs {
            return Err(Cause::Unsupported("raw metric pair ceiling"));
        }
        if records.num_columns() != 2 {
            return Err(Cause::Unsupported("raw metric key/value record width"));
        }
        let keys = records
            .column_by_name("key")
            .and_then(|a| a.as_any().downcast_ref::<Int32Array>())
            .ok_or(Cause::Unsupported("raw metric key must be signed field ID"))?;
        let values = records
            .column_by_name("value")
            .ok_or(Cause::Unsupported("raw metric value field missing"))?;
        if range.end > keys.len() || range.end > values.len() {
            return Err(Cause::Unsupported("raw metric child length"));
        }
        let numeric = if ordinal < 4 {
            Some(
                values
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .ok_or(Cause::Unsupported("raw numeric metric must be long"))?,
            )
        } else {
            None
        };
        let binary = if ordinal >= 4 {
            Some(
                values
                    .as_any()
                    .downcast_ref::<BinaryArray>()
                    .ok_or(Cause::Unsupported("raw bound metric must be bytes"))?,
            )
        } else {
            None
        };
        for item in range.clone() {
            work.step()?;
            if records.is_null(item) || keys.is_null(item) || values.is_null(item) {
                return Err(Cause::Unsupported("raw metric item/key/value null"));
            }
            let key = keys.value(item);
            let mut found = None;
            for rule in rules {
                work.step()?;
                if rule.id == key {
                    found = Some(rule);
                    break;
                }
            }
            let rule = found.ok_or(Cause::Unsupported(
                "raw metric unknown field ID (before normalization)",
            ))?;
            for prior in range.start..item {
                work.step()?;
                if keys.value(prior) == key {
                    return Err(Cause::Unsupported(
                        "raw metric duplicate field ID (before normalization)",
                    ));
                }
            }
            if let Some(n) = numeric {
                if n.value(item) < 0 {
                    return Err(Cause::Unsupported(
                        "raw negative numeric metric (before normalization)",
                    ));
                }
                observed.numeric_pairs += 1;
            }
            if let Some(b) = binary {
                let value = b.value(item);
                let bound = rule.bound;
                if value.len() > bound.max
                    || bound.exact.is_some_and(|n| value.len() != n)
                    || (bound.utf8 && std::str::from_utf8(value).is_err())
                {
                    return Err(Cause::Unsupported("raw metric bound byte representation"));
                }
                observed.binary_pairs += 1;
            }
        }
    }
    observed.comparisons = work.used;
    Ok(observed)
}
