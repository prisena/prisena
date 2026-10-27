//! Selected canonical shapes and cross-column Dremel alignment before Arrow.
use std::mem::size_of;

use parquet::basic::{ConvertedType, LogicalType, Repetition, TimeUnit, Type as PhysicalType};
use parquet::schema::types::{SchemaDescriptor, Type};

use super::pages::{CheckedColumn, Level};
use super::payload::Work;
use super::scalar::{ScalarLayout, ScalarPolicy};
use super::{PhysicalControl, PhysicalError, PhysicalLimits};

type Result<T, C> = std::result::Result<T, PhysicalError<<C as PhysicalControl>::Error>>;
#[derive(Clone, Copy, Debug)]
pub(super) struct Leaf {
    pub column: usize,
    pub layout: ScalarLayout,
    max_def: i16,
    max_rep: i16,
    entry_def: Option<i16>,
}
#[derive(Clone, Copy, Debug)]
struct StructSpan {
    first: usize,
    end: usize,
    definition: i16,
    repeated: bool,
}
#[derive(Clone, Copy, Debug)]
struct RepeatedSpan {
    first: usize,
    end: usize,
    entry_def: i16,
    map: bool,
}
#[derive(Default, Clone, Copy, Debug)]
pub(super) struct ShapeSize {
    pub leaves: usize,
    pub nodes: usize,
    pub names: usize,
    structs: usize,
    repeated: usize,
}
impl ShapeSize {
    pub fn owned_allowance<E>(&self) -> std::result::Result<u64, PhysicalError<E>> {
        let count = self
            .leaves
            .checked_mul(size_of::<Leaf>())
            .and_then(|n| n.checked_add(self.structs * size_of::<StructSpan>()))
            .and_then(|n| n.checked_add(self.repeated * size_of::<RepeatedSpan>()))
            .and_then(|n| n.checked_mul(2))
            .and_then(|n| n.checked_add(size_of::<Projection>()))
            .ok_or(PhysicalError::Limit("projection-storage"))?;
        Ok(count as u64)
    }
}
pub(super) struct Projection {
    pub leaves: Vec<Leaf>,
    structs: Vec<StructSpan>,
    repeated: Vec<RepeatedSpan>,
}
impl Projection {
    pub fn owned_bytes(&self) -> u64 {
        (size_of::<Self>()
            + self.leaves.capacity() * size_of::<Leaf>()
            + self.structs.capacity() * size_of::<StructSpan>()
            + self.repeated.capacity() * size_of::<RepeatedSpan>()) as u64
    }
}
fn repetition<E>(node: &Type) -> std::result::Result<Repetition, PhysicalError<E>> {
    let info = node.get_basic_info();
    if !info.has_repetition() {
        return Err(PhysicalError::Invalid("selected-repetition"));
    }
    Ok(info.repetition())
}
fn definition<E>(parent: i16, optional: bool) -> std::result::Result<i16, PhysicalError<E>> {
    parent
        .checked_add(i16::from(optional))
        .ok_or(PhysicalError::Invalid("definition-depth"))
}
/// The genuine v6 Parquet-log scalar, separate from an ordinary INT64.
/// Published Arrow conversion uses this original Decimal annotation as well.
/// No caller flag or physical-width guess supplies the logical semantics.
pub(super) fn decimal_i64(node: &Type) -> bool {
    let info = node.get_basic_info();
    node.is_primitive()
        && node.get_physical_type() == PhysicalType::INT64
        && node.get_precision() == 10
        && node.get_scale() == 5
        && (matches!(info.logical_type_ref(), Some(LogicalType::Decimal(v))
            if v.precision == 10 && v.scale == 5)
            || info.logical_type_ref().is_none() && info.converted_type() == ConvertedType::DECIMAL)
}
pub(super) fn scalar<E>(
    node: &Type,
    options: super::PhysicalOptions,
    flat_owned: bool,
    scalar_policy: ScalarPolicy,
) -> std::result::Result<ScalarLayout, PhysicalError<E>> {
    let info = node.get_basic_info();
    let converted = info.converted_type();
    let logical = info.logical_type_ref();
    let plain = logical.is_none() && converted == ConvertedType::NONE;
    if options.admits_hudi_v6() {
        // This profile returns the real Decimal128, never flat-owned Int64.
        // The separate main flat/schema-only surfaces keep their old subset.
        if !flat_owned && decimal_i64(node) {
            return Ok(ScalarLayout::Native);
        }
        let hudi = match node.get_physical_type() {
            PhysicalType::FLOAT | PhysicalType::DOUBLE if plain => true,
            PhysicalType::INT32
                if matches!(logical, Some(LogicalType::Date))
                    || (logical.is_none() && converted == ConvertedType::DATE) =>
            {
                true
            }
            PhysicalType::INT64
                if matches!(logical, Some(LogicalType::Timestamp(v))
                if v.unit == TimeUnit::MICROS && v.is_adjusted_to_u_t_c)
                    || (logical.is_none() && converted == ConvertedType::TIMESTAMP_MICROS) =>
            {
                true
            }
            PhysicalType::FIXED_LEN_BYTE_ARRAY
                if matches!(node, Type::PrimitiveType { type_length: 5, .. })
                    && node.get_precision() == 10
                    && node.get_scale() == 5
                    && (matches!(logical, Some(LogicalType::Decimal(v)) if v.precision == 10 && v.scale == 5)
                        || logical.is_none() && converted == ConvertedType::DECIMAL) =>
            {
                true
            }
            _ => false,
        };
        if hudi {
            return Ok(ScalarLayout::Native);
        }
    }
    if flat_owned && node.get_physical_type() == PhysicalType::DOUBLE && plain {
        return Ok(ScalarLayout::Native);
    }
    // The main checked INT8 policy remains a separate explicit scan choice;
    // ordinary Hudi and complete-schema callers pass Original.
    super::scalar::scalar(node, scalar_policy)
}
fn count_leaves<C: PhysicalControl>(
    node: &Type,
    work: &mut Work,
    control: &mut C,
) -> Result<usize, C> {
    work.step(1, control)?;
    if node.is_primitive() {
        return Ok(1);
    }
    let mut count = 0usize;
    for child in node.get_fields() {
        count = count
            .checked_add(count_leaves(child, work, control)?)
            .ok_or(PhysicalError::Limit("projection-leaves"))?;
    }
    Ok(count)
}
// Inline choices for one shape walk, never stored in a source or a grant.
#[derive(Clone, Copy)]
struct ShapeProfile {
    options: super::PhysicalOptions,
    scalar_policy: ScalarPolicy,
    flat_owned: bool,
}
struct Walk<'a, 'b, C: PhysicalControl> {
    schema: &'a SchemaDescriptor,
    selected: Option<&'a [usize]>,
    profile: ShapeProfile,
    plan: Option<&'b mut Projection>,
    size: ShapeSize,
    column: usize,
    work: &'b mut Work,
    control: &'b mut C,
}
impl<C: PhysicalControl> Walk<'_, '_, C> {
    fn chosen(&mut self, start: usize, count: usize) -> Result<bool, C> {
        let Some(selected) = self.selected else {
            return Ok(true);
        };
        for &index in selected {
            self.work.step(1, self.control)?;
            if index >= start && index < start + count {
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn complete(&mut self, start: usize, count: usize) -> Result<bool, C> {
        let Some(selected) = self.selected else {
            return Ok(true);
        };
        for column in start..start + count {
            self.work.step(selected.len().max(1), self.control)?;
            if !selected.contains(&column) {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn flat_fields(&mut self, fields: &[parquet::schema::types::TypePtr]) -> Result<bool, C> {
        for field in fields {
            self.work.step(1, self.control)?;
            if !field.is_primitive() {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn node(&mut self, node: &Type) -> Result<(), C> {
        self.size.nodes += 1;
        self.size.names = self
            .size
            .names
            .checked_add(node.name().len())
            .ok_or(PhysicalError::Limit("projection-names"))?;
        self.work.step(1, self.control)
    }
    fn leaf(&mut self, node: &Type, parent_def: i16, entry: Option<i16>) -> Result<(), C> {
        self.node(node)?;
        let repeat = repetition(node)?;
        if repeat == Repetition::REPEATED {
            return Err(PhysicalError::Unsupported("repeated-scalar"));
        }
        let def = definition(parent_def, repeat == Repetition::OPTIONAL)?;
        let layout = scalar(
            node,
            self.profile.options,
            self.profile.flat_owned,
            self.profile.scalar_policy,
        )?;
        let descriptor = self
            .schema
            .columns()
            .get(self.column)
            .ok_or(PhysicalError::Invalid("selected-column"))?;
        if layout == ScalarLayout::SignedInt8 && descriptor.path().parts().len() != 1 {
            return Err(PhysicalError::Unsupported("signed-int8-flat-only"));
        }
        let rep = i16::from(entry.is_some());
        if descriptor.max_def_level() != def || descriptor.max_rep_level() != rep {
            return Err(PhysicalError::Invalid("selected-level-maximum"));
        }
        let leaf = Leaf {
            column: self.column,
            layout,
            max_def: def,
            max_rep: rep,
            entry_def: entry,
        };
        if let Some(plan) = &mut self.plan {
            plan.leaves.push(leaf);
        }
        self.size.leaves += 1;
        self.column += 1;
        Ok(())
    }
    fn walk(
        &mut self,
        node: &Type,
        parent_def: i16,
        root: bool,
        ancestor_entry: Option<i16>,
    ) -> Result<(), C> {
        let count = count_leaves(node, self.work, self.control)?;
        if !self.chosen(self.column, count)? {
            self.column += count;
            return Ok(());
        }
        if node.is_primitive() {
            return self.leaf(node, parent_def, ancestor_entry);
        }
        self.node(node)?;
        let rep = if root {
            Repetition::REQUIRED
        } else {
            repetition(node)?
        };
        if rep == Repetition::REPEATED {
            return Err(PhysicalError::Unsupported("noncanonical-repeated-group"));
        }
        let def = definition(parent_def, rep == Repetition::OPTIONAL)?;
        let info = node.get_basic_info();
        let map = matches!(info.logical_type_ref(), Some(LogicalType::Map))
            || info.converted_type() == ConvertedType::MAP;
        let list = matches!(info.logical_type_ref(), Some(LogicalType::List))
            || info.converted_type() == ConvertedType::LIST;
        if map || list {
            if ancestor_entry.is_some() {
                return Err(PhysicalError::Unsupported("nested repeated schema"));
            }
            let children = node.get_fields();
            if children.len() != 1
                || children[0].is_primitive()
                || repetition(&children[0])? != Repetition::REPEATED
            {
                return Err(PhysicalError::Unsupported("canonical-collection"));
            }
            let repeated = children[0].as_ref();
            self.node(repeated)?;
            if repeated.get_basic_info().logical_type_ref().is_some()
                || !(repeated.get_basic_info().converted_type() == ConvertedType::NONE
                    || map
                        && repeated.get_basic_info().converted_type()
                            == ConvertedType::MAP_KEY_VALUE)
            {
                return Err(PhysicalError::Unsupported("collection-entry-annotation"));
            }
            let entry = definition(def, true)?;
            let items = repeated.get_fields();
            if map {
                if repeated.name() != "key_value"
                    || items.len() != 2
                    || !items[0].is_primitive()
                    || items[0].name() != "key"
                    || items[1].name() != "value"
                    || repetition(&items[0])? != Repetition::REQUIRED
                    || scalar(
                        &items[0],
                        self.profile.options,
                        self.profile.flat_owned,
                        self.profile.scalar_policy,
                    )? != ScalarLayout::Utf8
                {
                    return Err(PhysicalError::Unsupported("canonical-string-map"));
                }
                let value = items[1].as_ref();
                let struct_value = self.profile.options.admits_hudi_v6()
                    && !value.is_primitive()
                    && !value.get_fields().is_empty()
                    && self.flat_fields(value.get_fields())?;
                if !struct_value
                    && (!value.is_primitive()
                        || scalar(
                            value,
                            self.profile.options,
                            self.profile.flat_owned,
                            self.profile.scalar_policy,
                        )? != ScalarLayout::Utf8)
                {
                    return Err(PhysicalError::Unsupported("canonical-string-map"));
                }
                if !self.complete(self.column, count)? {
                    return Err(PhysicalError::Unsupported("complete-map-projection"));
                }
                let first = self.size.leaves;
                self.leaf(&items[0], entry, Some(entry))?;
                if struct_value {
                    self.walk(value, entry, false, Some(entry))?;
                } else {
                    self.leaf(value, entry, Some(entry))?;
                }
                if let Some(plan) = &mut self.plan {
                    plan.repeated.push(RepeatedSpan {
                        first,
                        end: self.size.leaves,
                        entry_def: entry,
                        map: true,
                    });
                }
                self.size.repeated += 1;
            } else if repeated.name() == "list"
                && items.len() == 1
                && items[0].is_primitive()
                && items[0].name() == "element"
            {
                self.leaf(&items[0], entry, Some(entry))?;
            } else if self.profile.options.admits_hudi_v6()
                && repeated.name() == "list"
                && items.len() == 1
                && !items[0].is_primitive()
                && items[0].name() == "element"
                && !items[0].get_fields().is_empty()
                && self.flat_fields(items[0].get_fields())?
            {
                if !self.complete(self.column, count)? {
                    return Err(PhysicalError::Unsupported(
                        "complete-list-struct-projection",
                    ));
                }
                let first = self.size.leaves;
                // The canonical element can itself be null. Reuse the same
                // per-entry Struct presence reduction used for Map values;
                // definition(entry)+1 distinguishes null Struct from null field.
                self.walk(&items[0], entry, false, Some(entry))?;
                if let Some(plan) = &mut self.plan {
                    plan.repeated.push(RepeatedSpan {
                        first,
                        end: self.size.leaves,
                        entry_def: entry,
                        map: false,
                    });
                }
                self.size.repeated += 1;
            } else if self.profile.options.admits_hudi_v6()
                && repeated.name() == "array"
                && !items.is_empty()
                && self.flat_fields(items)?
            {
                if !self.complete(self.column, count)? {
                    return Err(PhysicalError::Unsupported(
                        "complete-list-struct-projection",
                    ));
                }
                let first = self.size.leaves;
                for field in items {
                    self.leaf(field, entry, Some(entry))?;
                }
                if let Some(plan) = &mut self.plan {
                    plan.repeated.push(RepeatedSpan {
                        first,
                        end: self.size.leaves,
                        entry_def: entry,
                        map: false,
                    });
                }
                self.size.repeated += 1;
            } else {
                return Err(PhysicalError::Unsupported("canonical-scalar-list"));
            }
            return Ok(());
        }
        if info.logical_type_ref().is_some() || info.converted_type() != ConvertedType::NONE {
            return Err(PhysicalError::Unsupported("selected-group-annotation"));
        }
        let first = self.size.leaves;
        for child in node.get_fields() {
            self.walk(child, def, false, ancestor_entry)?;
        }
        if !root && rep == Repetition::OPTIONAL {
            if let Some(plan) = &mut self.plan {
                plan.structs.push(StructSpan {
                    first,
                    end: self.size.leaves,
                    definition: def,
                    repeated: ancestor_entry.is_some(),
                });
            }
            self.size.structs += 1;
        }
        Ok(())
    }
}
/// This pass borrows the already prepared schema and allocates no projection.
pub(super) fn estimate<C: PhysicalControl>(
    schema: &SchemaDescriptor,
    selected: &[usize],
    limits: &PhysicalLimits,
    scalar_policy: ScalarPolicy,
    work: &mut Work,
    control: &mut C,
) -> Result<ShapeSize, C> {
    estimate_with_options(
        schema,
        selected,
        limits,
        scalar_policy,
        work,
        control,
        super::PhysicalOptions::default(),
    )
}
pub(super) fn estimate_with_options<C: PhysicalControl>(
    schema: &SchemaDescriptor,
    selected: &[usize],
    limits: &PhysicalLimits,
    scalar_policy: ScalarPolicy,
    work: &mut Work,
    control: &mut C,
    options: super::PhysicalOptions,
) -> Result<ShapeSize, C> {
    estimate_profile(
        schema,
        selected,
        limits,
        work,
        control,
        ShapeProfile {
            options,
            scalar_policy,
            flat_owned: false,
        },
    )
}
pub(super) fn estimate_flat_owned<C: PhysicalControl>(
    schema: &SchemaDescriptor,
    selected: &[usize],
    limits: &PhysicalLimits,
    scalar_policy: ScalarPolicy,
    work: &mut Work,
    control: &mut C,
) -> Result<ShapeSize, C> {
    estimate_flat_owned_with_options(
        schema,
        selected,
        limits,
        scalar_policy,
        work,
        control,
        super::PhysicalOptions::default(),
    )
}
pub(super) fn estimate_flat_owned_with_options<C: PhysicalControl>(
    schema: &SchemaDescriptor,
    selected: &[usize],
    limits: &PhysicalLimits,
    scalar_policy: ScalarPolicy,
    work: &mut Work,
    control: &mut C,
    options: super::PhysicalOptions,
) -> Result<ShapeSize, C> {
    // Flat copying still separately requires direct supported root fields.
    estimate_profile(
        schema,
        selected,
        limits,
        work,
        control,
        ShapeProfile {
            options,
            scalar_policy,
            flat_owned: true,
        },
    )
}
fn estimate_profile<C: PhysicalControl>(
    schema: &SchemaDescriptor,
    selected: &[usize],
    limits: &PhysicalLimits,
    work: &mut Work,
    control: &mut C,
    profile: ShapeProfile,
) -> Result<ShapeSize, C> {
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    if selected.is_empty() || selected.len() > limits.max_leaves {
        return Err(PhysicalError::Unsupported("nonempty-leaf-projection"));
    }
    for (position, &index) in selected.iter().enumerate() {
        work.step(position + 1, control)?;
        if index >= schema.num_columns() || selected[..position].contains(&index) {
            return Err(PhysicalError::Invalid("leaf-projection"));
        }
    }
    let mut walk = Walk {
        schema,
        selected: Some(selected),
        profile,
        plan: None,
        size: ShapeSize::default(),
        column: 0,
        work,
        control,
    };
    walk.walk(schema.root_schema(), 0, true, None)?;
    Ok(walk.size)
}
/// Allocation-free complete schema validation for original-P schema planning and
/// Hudi metadata admission. No temporary all-column index Vec is constructed.
pub(super) fn estimate_all<C: PhysicalControl>(
    schema: &SchemaDescriptor,
    limits: &PhysicalLimits,
    work: &mut Work,
    control: &mut C,
    options: super::PhysicalOptions,
) -> Result<ShapeSize, C> {
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    if schema.num_columns() == 0 || schema.num_columns() > limits.max_leaves {
        return Err(PhysicalError::Unsupported("nonempty-leaf-projection"));
    }
    let mut walk = Walk {
        schema,
        selected: None,
        profile: ShapeProfile {
            options,
            scalar_policy: ScalarPolicy::Original,
            flat_owned: false,
        },
        plan: None,
        size: ShapeSize::default(),
        column: 0,
        work,
        control,
    };
    walk.walk(schema.root_schema(), 0, true, None)?;
    Ok(walk.size)
}
/// Caller has reserved the projection storage before this second walk.
#[cfg(test)]
pub(super) fn build<C: PhysicalControl>(
    schema: &SchemaDescriptor,
    selected: &[usize],
    size: ShapeSize,
    scalar_policy: ScalarPolicy,
    work: &mut Work,
    control: &mut C,
) -> Result<Projection, C> {
    build_with_options(
        schema,
        selected,
        size,
        scalar_policy,
        work,
        control,
        super::PhysicalOptions::default(),
    )
}
pub(super) fn build_with_options<C: PhysicalControl>(
    schema: &SchemaDescriptor,
    selected: &[usize],
    size: ShapeSize,
    scalar_policy: ScalarPolicy,
    work: &mut Work,
    control: &mut C,
    options: super::PhysicalOptions,
) -> Result<Projection, C> {
    build_profile(
        schema,
        selected,
        size,
        work,
        control,
        ShapeProfile {
            options,
            scalar_policy,
            flat_owned: false,
        },
    )
}
pub(super) fn build_flat_owned_with_options<C: PhysicalControl>(
    schema: &SchemaDescriptor,
    selected: &[usize],
    size: ShapeSize,
    scalar_policy: ScalarPolicy,
    work: &mut Work,
    control: &mut C,
    options: super::PhysicalOptions,
) -> Result<Projection, C> {
    build_profile(
        schema,
        selected,
        size,
        work,
        control,
        ShapeProfile {
            options,
            scalar_policy,
            flat_owned: true,
        },
    )
}
fn build_profile<C: PhysicalControl>(
    schema: &SchemaDescriptor,
    selected: &[usize],
    size: ShapeSize,
    work: &mut Work,
    control: &mut C,
    profile: ShapeProfile,
) -> Result<Projection, C> {
    let mut plan = Projection {
        leaves: Vec::new(),
        structs: Vec::new(),
        repeated: Vec::new(),
    };
    plan.leaves
        .try_reserve_exact(size.leaves)
        .map_err(|_| PhysicalError::Allocation)?;
    plan.structs
        .try_reserve_exact(size.structs)
        .map_err(|_| PhysicalError::Allocation)?;
    plan.repeated
        .try_reserve_exact(size.repeated)
        .map_err(|_| PhysicalError::Allocation)?;
    let mut walk = Walk {
        schema,
        selected: Some(selected),
        profile,
        plan: Some(&mut plan),
        size: ShapeSize::default(),
        column: 0,
        work,
        control,
    };
    walk.walk(schema.root_schema(), 0, true, None)?;
    if walk.size.leaves != size.leaves
        || walk.size.structs != size.structs
        || walk.size.repeated != size.repeated
    {
        return Err(PhysicalError::Invalid("projection-plan"));
    }
    if plan.owned_bytes() > size.owned_allowance()? {
        return Err(PhysicalError::Limit("projection-capacity"));
    }
    Ok(plan)
}
fn local<C: PhysicalControl>(
    leaf: &Leaf,
    column: &CheckedColumn,
    rows: usize,
    limits: &PhysicalLimits,
    work: &mut Work,
    control: &mut C,
) -> Result<(), C> {
    if column.levels.len() as u64 != column.num_values || column.num_rows != rows as u64 {
        return Err(PhysicalError::Invalid("column-level-counts"));
    }
    let mut at = 0usize;
    for page in &column.pages {
        if page.page.is_dictionary_page() {
            continue;
        }
        let end = at
            .checked_add(page.page.num_values() as usize)
            .ok_or(PhysicalError::Invalid("page-level-count"))?;
        let levels = column
            .levels
            .get(at..end)
            .ok_or(PhysicalError::Invalid("page-level-count"))?;
        if levels.first().is_some_and(|level| level.rep != 0) {
            return Err(PhysicalError::Invalid("page-record-boundary"));
        }
        let mut rows = 0usize;
        for level in levels {
            work.step(1, control)?;
            rows += usize::from(level.rep == 0);
        }
        if rows != page.num_rows as usize {
            return Err(PhysicalError::Invalid("page-row-count"));
        }
        at = end;
    }
    if at != column.levels.len() {
        return Err(PhysicalError::Invalid("page-level-count"));
    }
    let mut seen_rows = 0usize;
    let mut row_values = 0usize;
    let mut placeholder = false;
    for (index, level) in column.levels.iter().enumerate() {
        work.step(1, control)?;
        if level.rep < 0
            || level.rep > leaf.max_rep
            || level.def < 0
            || level.def > leaf.max_def
            || (index == 0 && level.rep != 0)
        {
            return Err(PhysicalError::Invalid("column-level-range"));
        }
        if level.rep == 0 {
            seen_rows += 1;
            row_values = 0;
            placeholder = false;
        }
        if let Some(entry) = leaf.entry_def {
            if level.def < entry {
                if level.rep != 0 {
                    return Err(PhysicalError::Invalid("repeated-placeholder"));
                }
                placeholder = true;
            } else if placeholder {
                return Err(PhysicalError::Invalid("entry-after-placeholder"));
            }
        }
        row_values += 1;
        if row_values > limits.max_values_per_row {
            return Err(PhysicalError::Limit("row-values"));
        }
    }
    if seen_rows != rows {
        return Err(PhysicalError::Invalid("root-row-count"));
    }
    Ok(())
}
fn presence<C: PhysicalControl>(
    levels: &[Level],
    threshold: i16,
    work: &mut Work,
    control: &mut C,
) -> Result<(), C> {
    let mut row = None;
    for level in levels {
        work.step(1, control)?;
        let present = level.def >= threshold;
        if level.rep == 0 {
            row = Some(present);
        } else if row != Some(present) {
            return Err(PhysicalError::Invalid("struct-presence-within-row"));
        }
    }
    Ok(())
}
fn same_presence<C: PhysicalControl>(
    left: &[Level],
    right: &[Level],
    threshold: i16,
    work: &mut Work,
    control: &mut C,
) -> Result<(), C> {
    fn next_row<C: PhysicalControl>(
        levels: &mut std::slice::Iter<'_, Level>,
        work: &mut Work,
        control: &mut C,
    ) -> Result<Option<i16>, C> {
        for level in levels {
            work.step(1, control)?;
            if level.rep == 0 {
                return Ok(Some(level.def));
            }
        }
        Ok(None)
    }
    let mut left = left.iter();
    let mut right = right.iter();
    loop {
        match (
            next_row(&mut left, work, control)?,
            next_row(&mut right, work, control)?,
        ) {
            (Some(a), Some(b)) if (a >= threshold) == (b >= threshold) => {}
            (None, None) => return Ok(()),
            _ => return Err(PhysicalError::Invalid("shared-struct-presence")),
        }
    }
}
fn same_entries<C: PhysicalControl>(
    left: &[Level],
    right: &[Level],
    threshold: i16,
    axis: &'static str,
    work: &mut Work,
    control: &mut C,
) -> Result<(), C> {
    if left.len() != right.len() {
        return Err(PhysicalError::Invalid(match axis {
            "map-entry-presence" => "map-entry-count",
            "list-struct-entry-presence" => "list-struct-entry-count",
            _ => axis,
        }));
    }
    for (left, right) in left.iter().zip(right) {
        work.step(1, control)?;
        if left.rep != right.rep || left.def.min(threshold) != right.def.min(threshold) {
            return Err(PhysicalError::Invalid(axis));
        }
    }
    Ok(())
}
/// Full RG cross-column guard. No Arrow field or reader exists at this point.
pub(super) fn align<C: PhysicalControl>(
    projection: &Projection,
    columns: &[CheckedColumn],
    rows: usize,
    limits: &PhysicalLimits,
    work: &mut Work,
    control: &mut C,
) -> Result<(), C> {
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    if columns.len() != projection.leaves.len() {
        return Err(PhysicalError::Invalid("selected-column-count"));
    }
    for (leaf, column) in projection.leaves.iter().zip(columns) {
        local(leaf, column, rows, limits, work, control)?;
    }
    for group in &projection.structs {
        for index in group.first..group.end {
            if group.repeated {
                if index != group.first {
                    same_entries(
                        &columns[group.first].levels,
                        &columns[index].levels,
                        group.definition,
                        "repeated-struct-presence",
                        work,
                        control,
                    )?;
                }
            } else {
                presence(&columns[index].levels, group.definition, work, control)?;
                if index != group.first {
                    same_presence(
                        &columns[group.first].levels,
                        &columns[index].levels,
                        group.definition,
                        work,
                        control,
                    )?;
                }
            }
        }
    }
    for span in &projection.repeated {
        for index in span.first + 1..span.end {
            same_entries(
                &columns[span.first].levels,
                &columns[index].levels,
                span.entry_def,
                if span.map {
                    "map-entry-presence"
                } else {
                    "list-struct-entry-presence"
                },
                work,
                control,
            )?;
        }
    }
    control.checkpoint().map_err(PhysicalError::Interrupted)
}

#[cfg(test)]
#[path = "levels_tests.rs"]
mod tests;
