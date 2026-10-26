//! Target-only normalized declared metadata, copied through caller-owned POD
//! records and a length-bearing UTF-8 arena. No native object escapes.

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConstraintKind {
    NotNull,
    Unique,
    PrimaryKey,
    ForeignKey,
    Check,
}

pub(super) struct Constraint {
    kind: ConstraintKind,
    columns: ManagedVec<usize>,
    columns_complete: bool,
    foreign_schema: Option<ManagedBytes>,
    foreign_table: Option<ManagedBytes>,
    foreign_columns: ManagedVec<ManagedBytes>,
    foreign_columns_known: bool,
    expression: Option<ManagedBytes>,
    normalized: ManagedBytes,
}

pub struct ConstraintView<'a> {
    pub(super) table: &'a Table,
    pub(super) constraint: &'a Constraint,
}
impl ConstraintView<'_> {
    pub fn kind(&self) -> ConstraintKind {
        self.constraint.kind
    }
    pub fn columns(&self) -> impl ExactSizeIterator<Item = &str> {
        self.constraint
            .columns
            .as_slice()
            .iter()
            .map(|ordinal| metadata_text(&self.table.columns.as_slice()[*ordinal].name))
    }
    /// CHECK dependencies are not inferred by binding/evaluation.
    pub fn columns_complete(&self) -> bool {
        self.constraint.columns_complete
    }
    pub fn foreign_schema(&self) -> Option<&str> {
        self.constraint.foreign_schema.as_ref().map(metadata_text)
    }
    pub fn foreign_table(&self) -> Option<&str> {
        self.constraint.foreign_table.as_ref().map(metadata_text)
    }
    pub fn foreign_columns(&self) -> impl ExactSizeIterator<Item = &str> {
        self.constraint
            .foreign_columns
            .as_slice()
            .iter()
            .map(metadata_text)
    }
    /// These are normalized native references, not a raw-DDL explicitness flag.
    pub fn foreign_columns_known(&self) -> bool {
        self.constraint.foreign_columns_known
    }
    pub fn expression(&self) -> Option<&str> {
        self.constraint.expression.as_ref().map(metadata_text)
    }
    pub fn normalized_text(&self) -> &str {
        metadata_text(&self.constraint.normalized)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Span {
    offset: u32,
    length: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Record {
    kind: u32,
    column_count: u32,
    foreign_count: u32,
    flags: u32,
    columns: [u32; 64],
    foreign_columns: [Span; 64],
    foreign_schema: Span,
    foreign_table: Span,
    expression: Span,
    normalized: Span,
}
#[repr(C)]
struct Summary {
    count: u64,
    bytes: u64,
    status: u32,
    error: [c_char; 80],
}
impl Summary {
    fn empty() -> Self {
        Self {
            count: 0,
            bytes: 0,
            status: u32::MAX,
            error: [0; 80],
        }
    }
}
const _: () = assert!(std::mem::size_of::<Record>() == 816);
const _: () = assert!(std::mem::offset_of!(Record, columns) == 16);
const _: () = assert!(std::mem::offset_of!(Record, foreign_columns) == 272);
const _: () = assert!(std::mem::offset_of!(Record, normalized) == 808);
const _: () = assert!(std::mem::size_of::<Summary>() == 104);
unsafe extern "C" {
    fn prisena_duckdb_table_constraints(
        connection: ffi::duckdb_connection,
        identity: *const TableIdentity,
        constraint_limit: u64,
        identifier_limit: u64,
        field_limit: u64,
        total_limit: u64,
        records: *mut Record,
        record_capacity: u64,
        text: *mut c_char,
        text_capacity: u64,
        copy: u32,
        out: *mut Summary,
    );
}

fn validate_summary(
    summary: &Summary,
    maximum_count: usize,
    maximum_bytes: usize,
) -> Result<(usize, usize)> {
    if summary.status != 0 {
        return Err(native_failure(
            if summary.status == 4 {
                ErrorCode::CatalogLimit
            } else if summary.status == 3 {
                ErrorCode::SourceChanged
            } else {
                ErrorCode::NativeProtocol
            },
            "declared-constraints",
            summary.error.as_ptr(),
        ));
    }
    if summary.count > maximum_count as u64
        || summary.bytes > maximum_bytes as u64
        || (summary.count == 0 && summary.bytes != 0)
        || (summary.count != 0 && summary.bytes == 0)
    {
        return Err(Error::new(
            ErrorCode::CatalogLimit,
            "declared-constraint-summary",
        ));
    }
    Ok((summary.count as usize, summary.bytes as usize))
}

pub(super) fn load(
    connection: &Connection<'_>,
    catalog: &Catalog,
    table: &Table,
    copy: &mut MetadataCopy<'_>,
    remaining_count: usize,
    control: &OperationControl<'_>,
) -> Result<ManagedVec<Constraint>> {
    let catalog_name = StackText::<1025>::from_str(metadata_text(&catalog.name))?;
    let schema_name = StackText::<1025>::from_str(metadata_text(
        &catalog.schemas.as_slice()[table.schema].name,
    ))?;
    let table_name = StackText::<1025>::from_str(metadata_text(&table.name))?;
    let identity = TableIdentity {
        catalog: catalog_name.c_str()?.as_ptr(),
        schema: schema_name.c_str()?.as_ptr(),
        table: table_name.c_str()?.as_ptr(),
        catalog_oid: catalog.oid,
        schema_oid: catalog.schemas.as_slice()[table.schema].oid,
        table_oid: table.oid,
        column_count: table.columns.as_slice().len() as u64,
        capacity: 64,
    };
    let maximum_bytes = copy
        .limits
        .copied_metadata_bytes
        .checked_sub(copy.copied)
        .ok_or_else(|| Error::new(ErrorCode::CatalogLimit, "declared-constraint-bytes"))?;
    let mut plan = Summary::empty();
    control.check_live()?;
    // Pass one computes exact finite output sizes. Native AST string temporaries
    // remain explicitly outside Rust admission; no caller buffer is allocated.
    unsafe {
        prisena_duckdb_table_constraints(
            connection.raw,
            &identity,
            copy.limits.constraints_per_table as u64,
            copy.limits.identifier_bytes as u64,
            copy.limits.field_bytes as u64,
            maximum_bytes as u64,
            ptr::null_mut(),
            0,
            ptr::null_mut(),
            0,
            0,
            &mut plan,
        );
    }
    control.check_live()?;
    let (count, bytes) = validate_summary(
        &plan,
        copy.limits.constraints_per_table.min(remaining_count),
        maximum_bytes,
    )?;
    let mut result = ManagedVec::new(copy.budget, count)?;
    if count == 0 {
        return Ok(result);
    }
    // Every heap buffer, including temporary ABI storage, is paid before alloc.
    let record_bytes = count
        .checked_mul(std::mem::size_of::<Record>())
        .ok_or_else(|| Error::new(ErrorCode::CatalogLimit, "constraint-record-bytes"))?;
    let mut records = copy
        .budget
        .allocate(record_bytes, std::mem::align_of::<Record>())?;
    let mut arena = copy.budget.allocate(bytes, 1)?;
    let mut written = Summary::empty();
    control.check_live()?;
    unsafe {
        prisena_duckdb_table_constraints(
            connection.raw,
            &identity,
            copy.limits.constraints_per_table as u64,
            copy.limits.identifier_bytes as u64,
            copy.limits.field_bytes as u64,
            maximum_bytes as u64,
            records.as_mut_slice().as_mut_ptr().cast(),
            count as u64,
            arena.as_mut_slice().as_mut_ptr().cast(),
            bytes as u64,
            1,
            &mut written,
        );
    }
    control.check_live()?;
    if validate_summary(&written, count, bytes)? != (count, bytes) {
        return Err(Error::new(
            ErrorCode::SourceChanged,
            "constraint-two-pass-shape",
        ));
    }
    let record_storage = records.finish();
    let arena = arena.finish();
    // SAFETY: exact aligned initialized POD storage; Record contains only u32
    // and fixed POD arrays, so every native bit pattern is valid to inspect.
    let records = unsafe {
        std::slice::from_raw_parts(record_storage.as_slice().as_ptr().cast::<Record>(), count)
    };
    let mut cursor = Cursor {
        bytes: arena.as_slice(),
        offset: 0,
    };
    for record in records {
        control.check_live()?;
        result.push(decode(record, table, &mut cursor, copy)?)?;
    }
    if cursor.offset != bytes {
        return Err(Error::new(
            ErrorCode::NativeProtocol,
            "constraint-arena-trailing-bytes",
        ));
    }
    Ok(result)
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}
impl<'a> Cursor<'a> {
    fn take(&mut self, span: Span, maximum: usize) -> Result<&'a str> {
        let length = span.length as usize;
        let end = self
            .offset
            .checked_add(length)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| Error::new(ErrorCode::NativeProtocol, "constraint-field-offset"))?;
        if length == 0 || length > maximum || span.offset as usize != self.offset {
            return Err(Error::new(
                ErrorCode::NativeProtocol,
                "constraint-field-layout",
            ));
        }
        let text = std::str::from_utf8(&self.bytes[self.offset..end])
            .map_err(|_| Error::new(ErrorCode::NativeProtocol, "constraint-field-utf8"))?;
        if text.contains('\0') {
            return Err(Error::new(
                ErrorCode::NativeProtocol,
                "constraint-field-nul",
            ));
        }
        self.offset = end;
        Ok(text)
    }
    fn optional_name(
        &mut self,
        span: Span,
        copy: &mut MetadataCopy<'_>,
    ) -> Result<Option<ManagedBytes>> {
        if span == Span::default() {
            Ok(None)
        } else {
            Ok(Some(
                copy.name(self.take(span, copy.limits.identifier_bytes)?)?,
            ))
        }
    }
}

fn decode(
    record: &Record,
    table: &Table,
    cursor: &mut Cursor<'_>,
    copy: &mut MetadataCopy<'_>,
) -> Result<Constraint> {
    let kind = match record.kind {
        1 => ConstraintKind::NotNull,
        2 => ConstraintKind::Unique,
        3 => ConstraintKind::PrimaryKey,
        4 => ConstraintKind::ForeignKey,
        5 => ConstraintKind::Check,
        _ => return Err(Error::new(ErrorCode::NativeProtocol, "constraint-kind")),
    };
    let count = record.column_count as usize;
    let foreign_count = record.foreign_count as usize;
    if count > 64
        || foreign_count > 64
        || record.flags & !3 != 0
        || record.columns[count..].iter().any(|v| *v != 0)
        || record.foreign_columns[foreign_count..]
            .iter()
            .any(|v| *v != Span::default())
    {
        return Err(Error::new(
            ErrorCode::NativeProtocol,
            "constraint-record-shape",
        ));
    }
    let columns_complete = record.flags & 1 != 0;
    let foreign_columns_known = record.flags & 2 != 0;
    if (kind == ConstraintKind::Check && (columns_complete || count != 0))
        || (kind != ConstraintKind::Check && (!columns_complete || count == 0))
        || (kind == ConstraintKind::NotNull && count != 1)
    {
        return Err(Error::new(
            ErrorCode::NativeProtocol,
            "constraint-association-shape",
        ));
    }
    let mut columns = ManagedVec::new(copy.budget, count)?;
    for ordinal in &record.columns[..count] {
        let ordinal = *ordinal as usize;
        if ordinal >= table.columns.as_slice().len() || columns.as_slice().contains(&ordinal) {
            return Err(Error::new(
                ErrorCode::NativeProtocol,
                "constraint-column-reference",
            ));
        }
        columns.push(ordinal)?;
    }
    let mut foreign_columns = ManagedVec::new(copy.budget, foreign_count)?;
    let (foreign_schema, foreign_table) = if kind == ConstraintKind::ForeignKey {
        if (foreign_columns_known && (foreign_count == 0 || foreign_count != count))
            || (!foreign_columns_known && foreign_count != 0)
            || record.expression != Span::default()
        {
            return Err(Error::new(
                ErrorCode::NativeProtocol,
                "constraint-foreign-shape",
            ));
        }
        let schema = cursor.optional_name(record.foreign_schema, copy)?;
        let table = cursor
            .optional_name(record.foreign_table, copy)?
            .ok_or_else(|| Error::new(ErrorCode::NativeProtocol, "constraint-foreign-table"))?;
        for span in &record.foreign_columns[..foreign_count] {
            foreign_columns.push(copy.name(cursor.take(*span, copy.limits.identifier_bytes)?)?)?;
        }
        (schema, Some(table))
    } else {
        if foreign_columns_known
            || foreign_count != 0
            || record.foreign_schema != Span::default()
            || record.foreign_table != Span::default()
        {
            return Err(Error::new(
                ErrorCode::NativeProtocol,
                "constraint-unexpected-foreign",
            ));
        }
        (None, None)
    };
    let expression = if kind == ConstraintKind::Check {
        Some(copy.field(cursor.take(record.expression, copy.limits.field_bytes)?)?)
    } else {
        if record.expression != Span::default() {
            return Err(Error::new(
                ErrorCode::NativeProtocol,
                "constraint-unexpected-expression",
            ));
        }
        None
    };
    let normalized = copy.field(cursor.take(record.normalized, copy.limits.field_bytes)?)?;
    Ok(Constraint {
        kind,
        columns,
        columns_complete,
        foreign_schema,
        foreign_table,
        foreign_columns,
        foreign_columns_known,
        expression,
        normalized,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn table(budget: &ManagedBudget) -> Table {
        let mut columns = ManagedVec::new(budget, 2).unwrap();
        for name in ["a", "b"] {
            columns
                .push(Column {
                    name: budget.copy(name.as_bytes()).unwrap(),
                    support: TypeSupport::from_capi_type(5),
                    generated: false,
                    has_default: false,
                })
                .unwrap();
        }
        Table {
            name: budget.copy(b"t").unwrap(),
            schema: 0,
            oid: 1,
            kind: ObjectKind::BaseTable,
            columns,
            constraints: ManagedVec::new(budget, 0).unwrap(),
        }
    }
    fn record() -> Record {
        // All Record fields are integer POD; zero is valid initialized storage.
        unsafe { std::mem::zeroed() }
    }
    #[test]
    fn grouped_unique_stays_one_entity_and_unknown_check_associations_stay_unknown() {
        let budget = ManagedBudget::new(16384).unwrap();
        let table = table(&budget);
        let mut copy = MetadataCopy {
            budget: &budget,
            limits: OpenLimits::default(),
            copied: 0,
        };
        let text = b"UNIQUE (a, b)";
        let mut input = record();
        input.kind = 2;
        input.column_count = 2;
        input.flags = 1;
        input.columns[1] = 1;
        input.normalized = Span {
            offset: 0,
            length: text.len() as u32,
        };
        let mut cursor = Cursor {
            bytes: text,
            offset: 0,
        };
        let constraint = decode(&input, &table, &mut cursor, &mut copy).unwrap();
        let view = ConstraintView {
            table: &table,
            constraint: &constraint,
        };
        assert_eq!(view.kind(), ConstraintKind::Unique);
        assert_eq!(view.columns().collect::<Vec<_>>(), ["a", "b"]);
        assert!(view.columns_complete());
        assert_eq!(view.normalized_text(), "UNIQUE (a, b)");
        let text = b"a>0CHECK(a>0)";
        let mut input = record();
        input.kind = 5;
        input.expression = Span {
            offset: 0,
            length: 3,
        };
        input.normalized = Span {
            offset: 3,
            length: 10,
        };
        let constraint = decode(
            &input,
            &table,
            &mut Cursor {
                bytes: text,
                offset: 0,
            },
            &mut copy,
        )
        .unwrap();
        let view = ConstraintView {
            table: &table,
            constraint: &constraint,
        };
        assert_eq!(view.kind(), ConstraintKind::Check);
        assert_eq!(view.expression(), Some("a>0"));
        assert!(!view.columns_complete());
        assert_eq!(view.columns().len(), 0);
    }
    #[test]
    fn foreign_width_and_pod_offset_failures_refuse_before_metadata_publication() {
        let budget = ManagedBudget::new(16384).unwrap();
        let table = table(&budget);
        let mut copy = MetadataCopy {
            budget: &budget,
            limits: OpenLimits::default(),
            copied: 0,
        };
        let mut input = record();
        input.kind = 4;
        input.column_count = 2;
        input.columns[1] = 1;
        input.flags = 3;
        input.foreign_count = 1;
        assert!(
            decode(
                &input,
                &table,
                &mut Cursor {
                    bytes: b"",
                    offset: 0
                },
                &mut copy
            )
            .is_err()
        );
        let mut cursor = Cursor {
            bytes: b"name",
            offset: 0,
        };
        assert!(
            cursor
                .take(
                    Span {
                        offset: 1,
                        length: 3
                    },
                    1024
                )
                .is_err()
        );
        assert!(
            Cursor {
                bytes: b"a\0b",
                offset: 0
            }
            .take(
                Span {
                    offset: 0,
                    length: 3
                },
                1024
            )
            .is_err()
        );
        assert!(
            Cursor {
                bytes: &[0xff],
                offset: 0
            }
            .take(
                Span {
                    offset: 0,
                    length: 1
                },
                1024
            )
            .is_err()
        );
    }
}
