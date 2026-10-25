//! Selected canonical shapes and cross-column Dremel alignment before Arrow.
use std::mem::size_of;

use parquet::basic::{ConvertedType, LogicalType, Repetition, Type as PhysicalType};
use parquet::schema::types::{SchemaDescriptor, Type};

use super::pages::{CheckedColumn, Level};
use super::payload::Work;
use super::{PhysicalControl, PhysicalError, PhysicalLimits};

type Result<T, C> = std::result::Result<T, PhysicalError<<C as PhysicalControl>::Error>>;
#[derive(Clone, Copy, Debug)]
pub(super) struct Leaf {
    pub column: usize,
    pub text: bool,
    max_def: i16,
    max_rep: i16,
    entry_def: Option<i16>,
}
#[derive(Clone, Copy, Debug)]
struct StructSpan {
    first: usize,
    end: usize,
    definition: i16,
}
#[derive(Clone, Copy, Debug)]
struct MapPair {
    key: usize,
    value: usize,
    entry_def: i16,
}
#[derive(Default, Clone, Copy, Debug)]
pub(super) struct ShapeSize {
    pub leaves: usize,
    pub nodes: usize,
    pub names: usize,
    structs: usize,
    maps: usize,
}
impl ShapeSize {
    pub fn owned_allowance<E>(&self) -> std::result::Result<u64, PhysicalError<E>> {
        let count = self
            .leaves
            .checked_mul(size_of::<Leaf>())
            .and_then(|n| n.checked_add(self.structs * size_of::<StructSpan>()))
            .and_then(|n| n.checked_add(self.maps * size_of::<MapPair>()))
            .and_then(|n| n.checked_mul(2))
            .and_then(|n| n.checked_add(size_of::<Projection>()))
            .ok_or(PhysicalError::Limit("projection-storage"))?;
        Ok(count as u64)
    }
}
pub(super) struct Projection {
    pub leaves: Vec<Leaf>,
    structs: Vec<StructSpan>,
    maps: Vec<MapPair>,
}
impl Projection {
    pub fn owned_bytes(&self) -> u64 {
        (size_of::<Self>()
            + self.leaves.capacity() * size_of::<Leaf>()
            + self.structs.capacity() * size_of::<StructSpan>()
            + self.maps.capacity() * size_of::<MapPair>()) as u64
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
fn scalar<E>(node: &Type, flat_owned: bool) -> std::result::Result<bool, PhysicalError<E>> {
    let info = node.get_basic_info();
    let converted = info.converted_type();
    let logical = info.logical_type_ref();
    let plain = logical.is_none() && converted == ConvertedType::NONE;
    match node.get_physical_type() {
        PhysicalType::BOOLEAN if plain => Ok(false),
        PhysicalType::DOUBLE if flat_owned && plain => Ok(false),
        PhysicalType::INT32
            if plain
                || (logical.is_none() && converted == ConvertedType::INT_32)
                || matches!(logical, Some(LogicalType::Integer(v)) if v.bit_width == 32 && v.is_signed) =>
        {
            Ok(false)
        }
        PhysicalType::INT64
            if plain
                || (logical.is_none() && converted == ConvertedType::INT_64)
                || matches!(logical, Some(LogicalType::Integer(v)) if v.bit_width == 64 && v.is_signed) =>
        {
            Ok(false)
        }
        PhysicalType::BYTE_ARRAY if plain => Ok(false),
        PhysicalType::BYTE_ARRAY
            if matches!(logical, Some(LogicalType::String))
                || (logical.is_none() && converted == ConvertedType::UTF8) =>
        {
            Ok(true)
        }
        _ => Err(PhysicalError::Unsupported("selected-scalar-type")),
    }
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
struct Walk<'a, 'b, C: PhysicalControl> {
    schema: &'a SchemaDescriptor,
    flat_owned: bool,
    selected: &'a [usize],
    plan: Option<&'b mut Projection>,
    size: ShapeSize,
    column: usize,
    work: &'b mut Work,
    control: &'b mut C,
}
impl<C: PhysicalControl> Walk<'_, '_, C> {
    fn chosen(&mut self, start: usize, count: usize) -> Result<bool, C> {
        for &index in self.selected {
            self.work.step(1, self.control)?;
            if index >= start && index < start + count {
                return Ok(true);
            }
        }
        Ok(false)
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
        let text = scalar(node, self.flat_owned)?;
        let descriptor = self
            .schema
            .columns()
            .get(self.column)
            .ok_or(PhysicalError::Invalid("selected-column"))?;
        let rep = i16::from(entry.is_some());
        if descriptor.max_def_level() != def || descriptor.max_rep_level() != rep {
            return Err(PhysicalError::Invalid("selected-level-maximum"));
        }
        let leaf = Leaf {
            column: self.column,
            text,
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
    fn walk(&mut self, node: &Type, parent_def: i16, root: bool) -> Result<(), C> {
        let count = count_leaves(node, self.work, self.control)?;
        if !self.chosen(self.column, count)? {
            self.column += count;
            return Ok(());
        }
        if node.is_primitive() {
            return self.leaf(node, parent_def, None);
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
                    || (map
                        && repeated.get_basic_info().converted_type()
                            == ConvertedType::MAP_KEY_VALUE))
            {
                return Err(PhysicalError::Unsupported("collection-entry-annotation"));
            }
            let entry = definition(def, true)?;
            let items = repeated.get_fields();
            if map {
                if repeated.name() != "key_value"
                    || items.len() != 2
                    || items.iter().any(|v| !v.is_primitive())
                    || items[0].name() != "key"
                    || items[1].name() != "value"
                    || repetition(&items[0])? != Repetition::REQUIRED
                    || !scalar(&items[0], self.flat_owned)?
                    || !scalar(&items[1], self.flat_owned)?
                {
                    return Err(PhysicalError::Unsupported("canonical-string-map"));
                }
                if !self.selected.contains(&self.column)
                    || !self.selected.contains(&(self.column + 1))
                {
                    return Err(PhysicalError::Unsupported("complete-map-projection"));
                }
                let first = self.size.leaves;
                self.leaf(&items[0], entry, Some(entry))?;
                self.leaf(&items[1], entry, Some(entry))?;
                if let Some(plan) = &mut self.plan {
                    plan.maps.push(MapPair {
                        key: first,
                        value: first + 1,
                        entry_def: entry,
                    });
                }
                self.size.maps += 1;
            } else {
                if repeated.name() != "list"
                    || items.len() != 1
                    || !items[0].is_primitive()
                    || items[0].name() != "element"
                {
                    return Err(PhysicalError::Unsupported("canonical-scalar-list"));
                }
                self.leaf(&items[0], entry, Some(entry))?;
            }
            return Ok(());
        }
        if info.logical_type_ref().is_some() || info.converted_type() != ConvertedType::NONE {
            return Err(PhysicalError::Unsupported("selected-group-annotation"));
        }
        let first = self.size.leaves;
        for child in node.get_fields() {
            self.walk(child, def, false)?;
        }
        if !root && rep == Repetition::OPTIONAL {
            if let Some(plan) = &mut self.plan {
                plan.structs.push(StructSpan {
                    first,
                    end: self.size.leaves,
                    definition: def,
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
    work: &mut Work,
    control: &mut C,
) -> Result<ShapeSize, C> {
    estimate_profile(schema, selected, limits, work, control, false)
}
pub(super) fn estimate_flat_owned<C: PhysicalControl>(
    schema: &SchemaDescriptor,
    selected: &[usize],
    limits: &PhysicalLimits,
    work: &mut Work,
    control: &mut C,
) -> Result<ShapeSize, C> {
    // The explicit caller additionally admits only direct flat root fields.
    estimate_profile(schema, selected, limits, work, control, true)
}
fn estimate_profile<C: PhysicalControl>(
    schema: &SchemaDescriptor,
    selected: &[usize],
    limits: &PhysicalLimits,
    work: &mut Work,
    control: &mut C,
    flat_owned: bool,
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
        flat_owned,
        selected,
        plan: None,
        size: ShapeSize::default(),
        column: 0,
        work,
        control,
    };
    walk.walk(schema.root_schema(), 0, true)?;
    Ok(walk.size)
}
/// Caller has reserved the projection storage before this second walk.
pub(super) fn build<C: PhysicalControl>(
    schema: &SchemaDescriptor,
    selected: &[usize],
    size: ShapeSize,
    work: &mut Work,
    control: &mut C,
) -> Result<Projection, C> {
    build_profile(schema, selected, size, work, control, false)
}
pub(super) fn build_flat_owned<C: PhysicalControl>(
    schema: &SchemaDescriptor,
    selected: &[usize],
    size: ShapeSize,
    work: &mut Work,
    control: &mut C,
) -> Result<Projection, C> {
    // The explicit caller additionally admits only direct flat root fields.
    build_profile(schema, selected, size, work, control, true)
}
fn build_profile<C: PhysicalControl>(
    schema: &SchemaDescriptor,
    selected: &[usize],
    size: ShapeSize,
    work: &mut Work,
    control: &mut C,
    flat_owned: bool,
) -> Result<Projection, C> {
    let mut plan = Projection {
        leaves: Vec::new(),
        structs: Vec::new(),
        maps: Vec::new(),
    };
    plan.leaves
        .try_reserve_exact(size.leaves)
        .map_err(|_| PhysicalError::Allocation)?;
    plan.structs
        .try_reserve_exact(size.structs)
        .map_err(|_| PhysicalError::Allocation)?;
    plan.maps
        .try_reserve_exact(size.maps)
        .map_err(|_| PhysicalError::Allocation)?;
    let mut walk = Walk {
        schema,
        flat_owned,
        selected,
        plan: Some(&mut plan),
        size: ShapeSize::default(),
        column: 0,
        work,
        control,
    };
    walk.walk(schema.root_schema(), 0, true)?;
    if walk.size.leaves != size.leaves
        || walk.size.structs != size.structs
        || walk.size.maps != size.maps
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
    for map in &projection.maps {
        let key = &columns[map.key].levels;
        let value = &columns[map.value].levels;
        if key.len() != value.len() {
            return Err(PhysicalError::Invalid("map-entry-count"));
        }
        for (key, value) in key.iter().zip(value) {
            work.step(1, control)?;
            if key.rep != value.rep || key.def.min(map.entry_def) != value.def.min(map.entry_def) {
                return Err(PhysicalError::Invalid("map-entry-presence"));
            }
        }
    }
    control.checkpoint().map_err(PhysicalError::Interrupted)
}

#[cfg(test)]
#[path = "levels_tests.rs"]
mod tests;
