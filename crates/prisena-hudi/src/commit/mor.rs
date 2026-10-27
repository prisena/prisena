//! Bounded v6 deltacommit JSON projections. No source/row/snapshot authority.
//!
//! Reuses commit's original JSON admission, Index, accessors and Meter. This is
//! not historical reduction: source order, missing/null/sentinel declarations,
//! raw schemas and unadmitted semantic fields survive as ordinary evidence.
use super::{Error, Index, Kind, Meter, Text};
use crate::mor_parquet_declarations::{base_name, log_name};
use std::ops::Range;

pub const MAX_LOGS: usize = 4096;
pub const MAX_LOGS_PER_STAT: usize = 128;
pub const MAX_UNADMITTED: usize = 4096;
pub const MAX_PARTITION_BYTES: usize = 1024;
pub const MAX_MEMBER_BYTES: usize = 512;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    /// Original fixed COW JSON/storage/work ceilings, reused without widening.
    /// `writes` bounds all MOR stats; `replacements` is not used or allocated.
    pub commit: super::Limits,
    pub logs: usize,
    pub logs_per_stat: usize,
    pub unadmitted_fields: usize,
    pub partition_bytes: usize,
    pub member_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            commit: super::Limits::default(),
            logs: MAX_LOGS,
            logs_per_stat: MAX_LOGS_PER_STAT,
            unadmitted_fields: MAX_UNADMITTED,
            partition_bytes: MAX_PARTITION_BYTES,
            member_bytes: MAX_MEMBER_BYTES,
        }
    }
}
fn narrow(l: &Limits) -> bool {
    super::narrow(&l.commit)
        && l.logs <= MAX_LOGS
        && l.logs_per_stat <= MAX_LOGS_PER_STAT
        && l.unadmitted_fields <= MAX_UNADMITTED
        && l.partition_bytes <= MAX_PARTITION_BYTES
        && l.member_bytes <= MAX_MEMBER_BYTES
}
/// Typed original JSON extent, not source identity or a proof/payment token.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceSpan {
    pub kind: Kind,
    pub range: Range<usize>,
}
fn span(i: &Index<'_>, id: usize) -> SourceSpan {
    let n = i.node(id);
    SourceSpan {
        kind: n.kind,
        range: n.start..n.end,
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Declaration<T> {
    Absent,
    Null { source: SourceSpan },
    Value { value: T, source: SourceSpan },
}
impl<T> Declaration<T> {
    pub fn value(&self) -> Option<&T> {
        match self {
            Self::Value { value, .. } => Some(value),
            Self::Absent | Self::Null { .. } => None,
        }
    }
    pub fn source(&self) -> Option<&SourceSpan> {
        match self {
            Self::Null { source } | Self::Value { source, .. } => Some(source),
            Self::Absent => None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WrittenMemberKind {
    Base,
    Log,
}
/// All names borrow original tokens. `base_file` may be absent, JSON null, or an
/// explicitly empty string: none names a base. They are not collapsed together.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WriteStat<'a> {
    pub partition: Text<'a>,
    pub file_id: Text<'a>,
    pub path: Text<'a>,
    pub kind: WrittenMemberKind,
    pub partition_path: Declaration<Text<'a>>,
    /// Includes the literal string "null" sentinel, distinct from JSON null.
    pub previous_commit: Declaration<Text<'a>>,
    /// The declared write's bytes, NOT an observed whole-file/current log size.
    pub file_size_in_bytes: Declaration<u64>,
    pub base_file: Declaration<Text<'a>>,
    /// Original array extent and its range in the output `log_files` arena.
    pub log_files: Declaration<Range<usize>>,
    pub log_version: Declaration<u32>,
    pub log_offset: Declaration<u64>,
    pub source: SourceSpan,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LogReference<'a> {
    pub stat_ordinal: usize,
    pub basename: Text<'a>,
    /// Parsed from the declared name only; no physical ordering is performed.
    pub numeric_version: u32,
    pub source: SourceSpan,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnadmittedReason {
    UnknownRootField,
    UnknownStatField,
    ExtraMetadata,
    UnknownOperation,
    Compacted,
    MissingCompacted,
    ControlField,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnadmittedField<'a> {
    pub reason: UnadmittedReason,
    pub key: Option<Text<'a>>,
    pub source: SourceSpan,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Stats {
    pub source_bytes: usize,
    pub schema_encoded_token_bytes: usize,
    pub schema_decoded_bytes: usize,
    pub index_bytes: usize,
    pub write_bytes: usize,
    pub log_bytes: usize,
    pub unadmitted_bytes: usize,
    pub partitions: usize,
    pub writes: usize,
    pub base_writes: usize,
    pub log_writes: usize,
    pub log_references: usize,
    pub unadmitted_fields: usize,
    pub json_nodes: usize,
    /// The Index constructor's two grammar passes; work_steps also includes the prior measure.
    pub json_index_work_steps: usize,
    pub work_steps: usize,
    pub requested_bytes: usize,
}
#[derive(Debug, Eq, PartialEq)]
pub struct MorCommitDeclarations<'a> {
    pub instant: &'a str,
    pub operation: Declaration<Text<'a>>,
    pub compacted: Declaration<bool>,
    /// Outer string only; neither Avro parsing nor log-header reconciliation.
    /// Absent also covers missing/null/empty extraMetadata; its parent state
    /// remains in original. Null requires an actual extraMetadata.schema token.
    pub schema_json: Declaration<Text<'a>>,
    pub writes: Vec<WriteStat<'a>>,
    pub log_files: Vec<LogReference<'a>>,
    /// A future semantic consumer must resolve/refuse these before row binding.
    pub unadmitted_fields: Vec<UnadmittedField<'a>>,
    pub original: Index<'a>,
    pub stats: Stats,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StorageQuote {
    pub index_bytes: usize,
    pub write_bytes: usize,
    pub log_bytes: usize,
    pub unadmitted_bytes: usize,
    pub peak_requested_bytes: usize,
}
pub fn storage_quote<E>(bytes: usize, l: &Limits) -> Result<StorageQuote, Error<E>> {
    if !narrow(l) {
        return Err(Error::Policy);
    }
    // Preserve the original source/JSON policy checks. No typed COW arrays exist.
    let index_bytes = super::storage_quote::<E>(bytes, &l.commit)?.index_bytes;
    let write_bytes = super::layout::<WriteStat<'_>, E>(bytes.min(l.commit.writes))?;
    let log_bytes = super::layout::<LogReference<'_>, E>(bytes.min(l.logs))?;
    let unadmitted_bytes = super::layout::<UnadmittedField<'_>, E>(bytes.min(l.unadmitted_fields))?;
    let peak_requested_bytes = index_bytes
        .checked_add(write_bytes)
        .and_then(|n| n.checked_add(log_bytes))
        .and_then(|n| n.checked_add(unadmitted_bytes))
        .ok_or_else(|| super::limit("storage arithmetic", 0))?;
    Ok(StorageQuote {
        index_bytes,
        write_bytes,
        log_bytes,
        unadmitted_bytes,
        peak_requested_bytes,
    })
}
fn field_text<'a, E, F: FnMut() -> Result<(), E>>(
    i: &Index<'a>,
    parent: usize,
    name: &'static str,
    max: usize,
    m: &mut Meter<F>,
) -> Result<Declaration<Text<'a>>, Error<E>> {
    Ok(match super::field(i, parent, name, m)? {
        None => Declaration::Absent,
        Some(id) if i.node(id).kind == Kind::Null => Declaration::Null {
            source: span(i, id),
        },
        Some(id) => Declaration::Value {
            value: super::text(i, id, name, max)?,
            source: span(i, id),
        },
    })
}
fn unsigned<E, F: FnMut() -> Result<(), E>>(
    i: &Index<'_>,
    parent: usize,
    name: &'static str,
    m: &mut Meter<F>,
) -> Result<Declaration<u64>, Error<E>> {
    let Some(id) = super::field(i, parent, name, m)? else {
        return Ok(Declaration::Absent);
    };
    unsigned_value(i, id, name, m)
}
fn unsigned_value<E, F: FnMut() -> Result<(), E>>(
    i: &Index<'_>,
    id: usize,
    name: &'static str,
    m: &mut Meter<F>,
) -> Result<Declaration<u64>, Error<E>> {
    let source = span(i, id);
    if source.kind == Kind::Null {
        return Ok(Declaration::Null { source });
    }
    let bytes = &i.bytes()[source.range.clone()];
    m.charge(bytes.len() + 1, source.range.start)?;
    let mut value = 0u64;
    if source.kind != Kind::Number || bytes.is_empty() {
        return Err(Error::Shape {
            field: name,
            offset: source.range.start,
        });
    }
    for byte in bytes {
        if !byte.is_ascii_digit() {
            return Err(Error::Shape {
                field: name,
                offset: source.range.start,
            });
        }
        value = value
            .checked_mul(10)
            .and_then(|n| n.checked_add(u64::from(byte - b'0')))
            .ok_or(Error::Shape {
                field: name,
                offset: source.range.start,
            })?;
    }
    Ok(Declaration::Value { value, source })
}
fn version<E, F: FnMut() -> Result<(), E>>(
    i: &Index<'_>,
    id: usize,
    m: &mut Meter<F>,
) -> Result<Declaration<u32>, Error<E>> {
    Ok(match unsigned(i, id, "logVersion", m)? {
        Declaration::Absent => Declaration::Absent,
        Declaration::Null { source } => Declaration::Null { source },
        Declaration::Value { value, source } => Declaration::Value {
            value: u32::try_from(value).map_err(|_| Error::Shape {
                field: "logVersion",
                offset: source.range.start,
            })?,
            source,
        },
    })
}
fn decoded_equal<E, F: FnMut() -> Result<(), E>>(
    a: Text<'_>,
    b: Text<'_>,
    m: &mut Meter<F>,
) -> Result<bool, Error<E>> {
    let mut ab = [0; 4096];
    let mut bb = [0; 4096];
    let a = super::decoded(a, &mut ab, m)?;
    let b = super::decoded(b, &mut bb, m)?;
    m.charge(a.len().min(b.len()) + 1, 0)?;
    Ok(a == b)
}
fn push<T, E>(out: &mut Vec<T>, value: T, offset: usize) -> Result<(), Error<E>> {
    if out.len() == out.capacity() {
        return Err(Error::Allocation { offset });
    }
    out.push(value);
    Ok(())
}
#[derive(Default)]
struct Output<'a> {
    writes: Vec<WriteStat<'a>>,
    logs: Vec<LogReference<'a>>,
    unadmitted: Vec<UnadmittedField<'a>>,
}
#[derive(Clone, Copy, Default)]
struct Counts {
    partitions: usize,
    writes: usize,
    bases: usize,
    deltas: usize,
    logs: usize,
    unadmitted: usize,
}
// Stack-only classification of the already decoded original operation. It is
// not retained, a row operation token, or a second operation-field lookup.
#[derive(Clone, Copy, Eq, PartialEq)]
enum ProjectionOperation {
    Other,
    UpsertPrepped,
    DeletePrepped,
}
struct Projection<'i, 'a, 'm, 'o, F> {
    i: &'i Index<'a>,
    instant: &'i str,
    operation: ProjectionOperation,
    l: &'i Limits,
    m: &'m mut Meter<F>,
    out: Option<&'o mut Output<'a>>,
    counts: Counts,
}
impl<'a, E, F: FnMut() -> Result<(), E>> Projection<'_, 'a, '_, '_, F> {
    fn unadmitted(
        &mut self,
        reason: UnadmittedReason,
        key: Option<usize>,
        id: usize,
    ) -> Result<(), Error<E>> {
        self.m.charge(1, self.i.node(id).start)?;
        self.counts.unadmitted = self
            .counts
            .unadmitted
            .checked_add(1)
            .filter(|n| *n <= self.l.unadmitted_fields)
            .ok_or_else(|| super::limit("unadmitted fields", self.i.node(id).start))?;
        if let Some(out) = &mut self.out {
            push(
                &mut out.unadmitted,
                UnadmittedField {
                    reason,
                    key: key.and_then(|key| self.i.text(key)),
                    source: span(self.i, id),
                },
                self.i.node(id).start,
            )?;
        }
        Ok(())
    }
    fn allowed(&mut self, key: usize, names: &[&str]) -> Result<bool, Error<E>> {
        for name in names {
            if super::key_is(self.i, key, name, self.m)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn root(&mut self) -> Result<(), Error<E>> {
        let i = self.i;
        for (key, value) in super::members(i, 0) {
            self.m.charge(1, i.node(key).start)?;
            if !self.allowed(
                key,
                &[
                    "partitionToWriteStats",
                    "extraMetadata",
                    "operationType",
                    "compacted",
                ],
            )? {
                self.unadmitted(UnadmittedReason::UnknownRootField, Some(key), value)?;
            }
        }
        if let Some(id) = super::field(i, 0, "extraMetadata", self.m)?
            && i.node(id).kind != Kind::Null
        {
            super::object(i, id, "extraMetadata")?;
            for (key, value) in super::members(i, id) {
                self.m.charge(1, i.node(key).start)?;
                if super::key_is(i, key, "schema", self.m)? {
                    continue;
                }
                // The original writer's prepped-input marker is an optional
                // string declaration for these two already admitted operations.
                // It does not establish record locations or delete-body validity.
                if matches!(
                    self.operation,
                    ProjectionOperation::UpsertPrepped | ProjectionOperation::DeletePrepped
                ) && super::key_is(i, key, "_hoodie.spark.sql.writes.prepped", self.m)?
                    && i.node(value).kind == Kind::String
                    // The shared accessor compares decoded JSON text. The kind
                    // guard above preserves its Text invariant for this value.
                    && super::key_is(i, value, "true", self.m)?
                {
                    continue;
                }
                self.unadmitted(UnadmittedReason::ExtraMetadata, Some(key), value)?;
            }
        }
        Ok(())
    }
    fn stat(&mut self, partition: Text<'a>, id: usize) -> Result<(), Error<E>> {
        let i = self.i;
        super::object(i, id, "MOR write stat")?;
        let ordinal = self.counts.writes;
        self.counts.writes = ordinal
            .checked_add(1)
            .filter(|n| *n <= self.l.commit.writes)
            .ok_or_else(|| super::limit("writes", i.node(id).start))?;
        let file_id = super::required_text(i, id, "fileId", self.l.commit.file_id_bytes, self.m)?;
        let path = super::required_text(i, id, "path", self.l.commit.path_bytes, self.m)?;
        super::path(file_id, false, self.m)?;
        super::path(path, false, self.m)?;
        let mut pb = [0; 4096];
        let part = super::decoded(partition, &mut pb, self.m)?;
        let mut fb = [0; 256];
        let fid = super::decoded(file_id, &mut fb, self.m)?;
        super::file_id_component(fid, file_id.range().start, self.m)?;
        let mut nb = [0; 4096];
        let full = super::decoded(path, &mut nb, self.m)?;
        self.m
            .charge(full.len() + part.len() + 1, path.range().start)?;
        let (parent, basename) = full.rsplit_once('/').unwrap_or(("", full));
        if parent != part {
            return Err(Error::Conflict {
                field: "partition/path",
                offset: path.range().start,
            });
        }
        let partition_path = field_text(i, id, "partitionPath", self.l.partition_bytes, self.m)?;
        if let Some(pt) = partition_path.value()
            && !decoded_equal(partition, *pt, self.m)?
        {
            return Err(Error::Conflict {
                field: "partitionPath",
                offset: pt.range().start,
            });
        }
        let previous_commit = field_text(i, id, "prevCommit", 32, self.m)?;
        if let Some(previous) = previous_commit.value() {
            let mut raw = [0; 32];
            let prev = super::decoded(*previous, &mut raw, self.m)?;
            self.m.charge(prev.len() + 4, previous.range().start)?;
            if prev != "null" && (prev.is_empty() || !prev.bytes().all(|b| b.is_ascii_digit())) {
                return Err(Error::Shape {
                    field: "prevCommit",
                    offset: previous.range().start,
                });
            }
        }
        let file_size_in_bytes = unsigned(i, id, "fileSizeInBytes", self.m)?;
        let base_file = field_text(i, id, "baseFile", self.l.member_bytes, self.m)?;
        let log_version = version(i, id, self.m)?;
        let log_offset = unsigned(i, id, "logOffset", self.m)?;
        let log_array = super::field(i, id, "logFiles", self.m)?;
        if basename.len() > self.l.member_bytes {
            return Err(super::limit("member basename", path.range().start));
        }
        let kind;
        let log_files;
        self.m.charge(basename.len() * 8 + 1, path.range().start)?;
        if basename.starts_with('.') {
            kind = WrittenMemberKind::Log;
            let parsed = log_name(basename).ok_or(Error::Shape {
                field: "MOR log path",
                offset: path.range().start,
            })?;
            self.m.charge(
                parsed.id.len() + fid.len() + parsed.instant.len() + self.instant.len() + 2,
                path.range().start,
            )?;
            if parsed.id != fid || parsed.instant > self.instant {
                return Err(Error::Conflict {
                    field: "log fileId/base instant",
                    offset: path.range().start,
                });
            }
            if log_version.value().copied() != Some(parsed.version) {
                return Err(Error::Conflict {
                    field: "logVersion/path",
                    offset: path.range().start,
                });
            }
            if let Some(previous) = previous_commit.value() {
                let mut raw = [0; 32];
                let prev = super::decoded(*previous, &mut raw, self.m)?;
                self.m.charge(
                    prev.len() + parsed.instant.len() + 1,
                    previous.range().start,
                )?;
                if prev != parsed.instant {
                    return Err(Error::Conflict {
                        field: "prevCommit/log base instant",
                        offset: previous.range().start,
                    });
                }
            }
            if let Some(base) = base_file.value() {
                let mut raw = [0; MAX_MEMBER_BYTES];
                let name = super::decoded(*base, &mut raw, self.m)?;
                // Empty is the actual official log-only spelling. Preserve it.
                if !name.is_empty() {
                    self.m.charge(
                        name.len() * 8 + parsed.id.len() + parsed.instant.len() + 1,
                        base.range().start,
                    )?;
                    let named = base_name(name).ok_or(Error::Shape {
                        field: "baseFile basename",
                        offset: base.range().start,
                    })?;
                    if named.id != parsed.id || named.instant != parsed.instant {
                        return Err(Error::Conflict {
                            field: "baseFile/log association",
                            offset: base.range().start,
                        });
                    }
                }
            }
            let array = log_array.ok_or(Error::Shape {
                field: "logFiles required for log path",
                offset: i.node(id).start,
            })?;
            if i.node(array).kind != Kind::Array {
                return Err(Error::Shape {
                    field: "logFiles array required for log path",
                    offset: i.node(array).start,
                });
            }
            let start = self.counts.logs;
            let mut count = 0usize;
            let mut matches_path = 0usize;
            for item in super::elements(i, array) {
                self.m.charge(1, i.node(item).start)?;
                count += 1;
                self.counts.logs = self
                    .counts
                    .logs
                    .checked_add(1)
                    .filter(|n| *n <= self.l.logs)
                    .ok_or_else(|| super::limit("log references", i.node(item).start))?;
                if count > self.l.logs_per_stat {
                    return Err(super::limit("log references per stat", i.node(item).start));
                }
                let name = super::text(i, item, "logFiles member", self.l.member_bytes)?;
                let mut raw = [0; MAX_MEMBER_BYTES];
                let name_raw = super::decoded(name, &mut raw, self.m)?;
                self.m.charge(
                    name_raw.len() * 8 + fid.len() + parsed.instant.len() + basename.len() + 2,
                    name.range().start,
                )?;
                let named = log_name(name_raw).ok_or(Error::Shape {
                    field: "logFiles basename",
                    offset: name.range().start,
                })?;
                if named.id != fid || named.instant != parsed.instant {
                    return Err(Error::Conflict {
                        field: "logFiles/fileId/base instant",
                        offset: name.range().start,
                    });
                }
                matches_path += usize::from(name_raw == basename);
                for prior in super::elements(i, array) {
                    self.m.charge(1, i.node(prior).start)?;
                    if prior == item {
                        break;
                    }
                    let old = super::text(i, prior, "logFiles member", self.l.member_bytes)?;
                    if decoded_equal(old, name, self.m)? {
                        return Err(Error::Conflict {
                            field: "duplicate logFiles member",
                            offset: name.range().start,
                        });
                    }
                }
                if let Some(out) = &mut self.out {
                    push(
                        &mut out.logs,
                        LogReference {
                            stat_ordinal: ordinal,
                            basename: name,
                            numeric_version: named.version,
                            source: span(i, item),
                        },
                        i.node(item).start,
                    )?;
                }
            }
            if matches_path != 1 {
                return Err(Error::Conflict {
                    field: "written path/logFiles",
                    offset: path.range().start,
                });
            }
            log_files = Declaration::Value {
                value: start..self.counts.logs,
                source: span(i, array),
            };
            self.counts.deltas += 1;
        } else {
            kind = WrittenMemberKind::Base;
            // Reuse the original COW stat/path/partition/instant validator. It
            // continues to refuse non-null MOR fields; no COW behavior changes.
            let parsed = base_name(basename).ok_or(Error::Shape {
                field: "MOR base path",
                offset: path.range().start,
            })?;
            self.m
                .charge(parsed.id.len() + fid.len() + 1, path.range().start)?;
            if parsed.id != fid {
                return Err(Error::Conflict {
                    field: "base fileId",
                    offset: path.range().start,
                });
            }
            super::write(i, partition, id, self.instant, &self.l.commit, self.m)?;
            if log_version.value().is_some() || log_offset.value().is_some() {
                return Err(Error::Conflict {
                    field: "base path contains delta numerics",
                    offset: i.node(id).start,
                });
            }
            log_files = match log_array {
                None => Declaration::Absent,
                Some(array) if i.node(array).kind == Kind::Null => Declaration::Null {
                    source: span(i, array),
                },
                Some(array) => {
                    return Err(Error::Conflict {
                        field: "base path contains logFiles",
                        offset: i.node(array).start,
                    });
                }
            };
            self.counts.bases += 1;
        }
        // Metrics are retained as opaque source declarations, never row counts,
        // observed sizes or statistics. Unknown/control semantics remain explicit.
        const PROJECTED: &[&str] = &[
            "fileId",
            "path",
            "partitionPath",
            "prevCommit",
            "fileSizeInBytes",
            "baseFile",
            "logFiles",
            "logVersion",
            "logOffset",
        ];
        const OPAQUE_METRICS: &[&str] = &[
            "numWrites",
            "numDeletes",
            "numUpdateWrites",
            "numInserts",
            "numUpdates",
            "totalWriteBytes",
            "totalWriteErrors",
            "totalLogReadTimeMs",
            "totalLogRecords",
            "totalLogFilesCompacted",
            "totalLogSizeCompacted",
            "totalUpdatedRecordsCompacted",
            "totalLogBlocks",
            "totalValidLogBlocks",
            "totalLogBlocksSize",
            "totalLogBlocksScanTimeMs",
            "totalCorruptLogBlock",
            "totalRollbackBlocks",
            "minEventTime",
            "maxEventTime",
            "runtimeStats",
            "recordsStats",
        ];
        for (key, value) in super::members(i, id) {
            self.m.charge(1, i.node(key).start)?;
            if self.allowed(key, PROJECTED)? {
                continue;
            }
            if self.allowed(
                key,
                &[
                    "numDeletes",
                    "totalWriteErrors",
                    "totalLogRecords",
                    "totalLogFilesCompacted",
                    "totalLogSizeCompacted",
                    "totalUpdatedRecordsCompacted",
                    "totalLogBlocks",
                    "totalCorruptLogBlock",
                    "totalRollbackBlocks",
                ],
            )? {
                let admitted = if self.operation == ProjectionOperation::DeletePrepped
                    && kind == WrittenMemberKind::Log
                    && super::key_is(i, key, "numDeletes", self.m)?
                {
                    // Reuse the same strict unsigned value grammar, original
                    // span and Meter. This count is not retained as a row count
                    // and never replaces W's actual Delete-block validation.
                    match unsigned_value(i, value, "numDeletes", self.m) {
                        Ok(Declaration::Value { .. }) => true,
                        Ok(Declaration::Absent | Declaration::Null { .. })
                        | Err(Error::Shape {
                            field: "numDeletes",
                            ..
                        }) => false,
                        Err(error) => return Err(error),
                    }
                } else {
                    let n = i.node(value);
                    self.m.charge(n.end - n.start + 1, n.start)?;
                    n.kind == Kind::Number && &i.bytes()[n.start..n.end] == b"0"
                };
                if !admitted {
                    self.unadmitted(UnadmittedReason::ControlField, Some(key), value)?;
                }
                continue;
            }
            if self.allowed(key, OPAQUE_METRICS)? {
                continue;
            }
            if self.allowed(key, &["cdcStats", "tempPath", "prevBaseFile"])? {
                if i.node(value).kind != Kind::Null {
                    self.unadmitted(UnadmittedReason::ControlField, Some(key), value)?;
                }
            } else {
                self.unadmitted(UnadmittedReason::UnknownStatField, Some(key), value)?;
            }
        }
        if let Some(out) = &mut self.out {
            push(
                &mut out.writes,
                WriteStat {
                    partition,
                    file_id,
                    path,
                    kind,
                    partition_path,
                    previous_commit,
                    file_size_in_bytes,
                    base_file,
                    log_files,
                    log_version,
                    log_offset,
                    source: span(i, id),
                },
                i.node(id).start,
            )?;
        }
        Ok(())
    }
    fn walk(mut self) -> Result<Counts, Error<E>> {
        super::object(self.i, 0, "MOR commit root")?;
        self.root()?;
        let i = self.i;
        let map = super::field(i, 0, "partitionToWriteStats", self.m)?.ok_or(Error::Shape {
            field: "partitionToWriteStats",
            offset: 0,
        })?;
        super::object(i, map, "partitionToWriteStats")?;
        for (key, array) in super::members(i, map) {
            self.m.charge(1, i.node(key).start)?;
            self.counts.partitions += 1;
            if self.counts.partitions > self.l.commit.partitions {
                return Err(super::limit("partitions", i.node(key).start));
            }
            let partition = super::text(
                i,
                key,
                "partition",
                self.l.partition_bytes.min(self.l.commit.path_bytes),
            )?;
            super::path(partition, true, self.m)?;
            let mut raw = [0; MAX_PARTITION_BYTES];
            let part = super::decoded(partition, &mut raw, self.m)?;
            self.m.charge(part.len() + 1, partition.range().start)?;
            if !part.is_empty() && part.split('/').count() > 8 {
                return Err(super::limit("partition depth", partition.range().start));
            }
            if i.node(array).kind != Kind::Array {
                return Err(Error::Shape {
                    field: "write stats array",
                    offset: i.node(array).start,
                });
            }
            for stat in super::elements(i, array) {
                self.m.charge(1, i.node(stat).start)?;
                self.stat(partition, stat)?;
            }
        }
        Ok(self.counts)
    }
}
fn project<'a, E, F: FnMut() -> Result<(), E>>(
    i: &Index<'a>,
    instant: &str,
    operation: ProjectionOperation,
    l: &Limits,
    m: &mut Meter<F>,
    out: Option<&mut Output<'a>>,
) -> Result<Counts, Error<E>> {
    Projection {
        i,
        instant,
        operation,
        l,
        m,
        out,
        counts: Counts::default(),
    }
    .walk()
}
fn reserve<T, E>(count: usize) -> Result<Vec<T>, Error<E>> {
    let mut v = Vec::new();
    v.try_reserve_exact(count)
        .map_err(|_| Error::Allocation { offset: 0 })?;
    Ok(v)
}
/// One caller-identified completed v6/layout1 deltacommit. That identification,
/// full source/history, Required members, C/P/W and row semantics remain external.
pub fn decode<'a, E>(
    bytes: &'a [u8],
    instant: &'a str,
    l: Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<MorCommitDeclarations<'a>, Error<E>> {
    let quote = storage_quote::<E>(bytes.len(), &l)?;
    let (original, mut m, index_bytes) = super::indexed(bytes, instant, &l.commit, checkpoint)?;
    super::object(&original, 0, "MOR commit root")?;
    let operation = field_text(
        &original,
        0,
        "operationType",
        l.commit.operation_bytes,
        &mut m,
    )?;
    let compacted_id = super::field(&original, 0, "compacted", &mut m)?;
    let compacted = match compacted_id {
        None => Declaration::Absent,
        Some(id) if original.node(id).kind == Kind::Null => Declaration::Null {
            source: span(&original, id),
        },
        Some(id) => {
            let n = original.node(id);
            m.charge(n.end - n.start + 1, n.start)?;
            if !matches!(original.node(id).kind, Kind::Bool) {
                return Err(Error::Shape {
                    field: "compacted boolean",
                    offset: n.start,
                });
            }
            Declaration::Value {
                value: &original.bytes()[n.start..n.end] == b"true",
                source: span(&original, id),
            }
        }
    };
    let schema_json = match super::field(&original, 0, "extraMetadata", &mut m)? {
        None => Declaration::Absent,
        Some(id) if original.node(id).kind == Kind::Null => Declaration::Absent,
        Some(id) => {
            super::object(&original, id, "extraMetadata")?;
            field_text(&original, id, "schema", l.commit.schema_bytes, &mut m)?
        }
    };
    // Metadata profile classifications are ordinary declarations too. Do not
    // silently treat absent/null/unknown operation or compacted metadata as UPSERT.
    let mut metadata_unadmitted = [None, None];
    let mut projection_operation = ProjectionOperation::Other;
    if let Some(op) = operation.value() {
        let mut raw = [0; 128];
        let op_raw = super::decoded(*op, &mut raw, &mut m)?;
        m.charge(op_raw.len() * 4 + 1, op.range().start)?;
        match op_raw {
            "UPSERT" | "INSERT" => {}
            "UPSERT_PREPPED" => projection_operation = ProjectionOperation::UpsertPrepped,
            "DELETE_PREPPED" => projection_operation = ProjectionOperation::DeletePrepped,
            _ => {
                metadata_unadmitted[0] = Some((
                    UnadmittedReason::UnknownOperation,
                    operation.source().unwrap().clone(),
                ));
            }
        }
    } else {
        metadata_unadmitted[0] = Some((
            UnadmittedReason::UnknownOperation,
            operation
                .source()
                .cloned()
                .unwrap_or_else(|| span(&original, 0)),
        ));
    }
    match compacted.value() {
        Some(false) => {}
        Some(true) => {
            metadata_unadmitted[1] = Some((
                UnadmittedReason::Compacted,
                compacted.source().unwrap().clone(),
            ))
        }
        None => {
            metadata_unadmitted[1] = Some((
                UnadmittedReason::MissingCompacted,
                compacted
                    .source()
                    .cloned()
                    .unwrap_or_else(|| span(&original, 0)),
            ))
        }
    }
    let before_projection = m.used;
    let counts = project(&original, instant, projection_operation, &l, &mut m, None)?;
    let replay_work = m.used - before_projection;
    let extra_count = metadata_unadmitted.iter().flatten().count();
    let unadmitted_count = counts
        .unadmitted
        .checked_add(extra_count)
        .filter(|n| *n <= l.unadmitted_fields)
        .ok_or_else(|| super::limit("unadmitted fields", 0))?;
    // The same immutable pass will replay once. Admit that full work plus the
    // metadata classification appends before any typed-vector constructor.
    let _replay_end = replay_work
        .checked_add(extra_count)
        .and_then(|n| n.checked_add(m.used))
        .filter(|n| *n <= l.commit.work_steps)
        .ok_or_else(|| super::limit("work steps", 0))?;
    let write_bytes = super::layout::<WriteStat<'_>, E>(counts.writes)?;
    let log_bytes = super::layout::<LogReference<'_>, E>(counts.logs)?;
    let unadmitted_bytes = super::layout::<UnadmittedField<'_>, E>(unadmitted_count)?;
    let requested_bytes = index_bytes
        .checked_add(write_bytes)
        .and_then(|n| n.checked_add(log_bytes))
        .and_then(|n| n.checked_add(unadmitted_bytes))
        .filter(|n| *n <= l.commit.requested_bytes)
        .ok_or_else(|| super::limit("requested bytes", 0))?;
    debug_assert!(requested_bytes <= quote.peak_requested_bytes);
    m.check()?;
    let writes = reserve(counts.writes)?;
    m.check()?;
    let logs = reserve(counts.logs)?;
    m.check()?;
    let unadmitted = reserve(unadmitted_count)?;
    let mut output = Output {
        writes,
        logs,
        unadmitted,
    };
    project(
        &original,
        instant,
        projection_operation,
        &l,
        &mut m,
        Some(&mut output),
    )?;
    for (reason, source) in metadata_unadmitted.into_iter().flatten() {
        m.charge(1, source.range.start)?;
        push(
            &mut output.unadmitted,
            UnadmittedField {
                reason,
                key: None,
                source,
            },
            0,
        )?;
    }
    m.check()?;
    let stats = Stats {
        source_bytes: bytes.len(),
        schema_encoded_token_bytes: schema_json.value().map_or(0, |t| t.encoded().len()),
        schema_decoded_bytes: schema_json.value().map_or(0, |t| t.decoded_len()),
        index_bytes,
        write_bytes,
        log_bytes,
        unadmitted_bytes,
        partitions: counts.partitions,
        writes: counts.writes,
        base_writes: counts.bases,
        log_writes: counts.deltas,
        log_references: counts.logs,
        unadmitted_fields: unadmitted_count,
        json_nodes: original.stats.nodes,
        json_index_work_steps: original.stats.work_steps,
        work_steps: m.used,
        requested_bytes,
    };
    Ok(MorCommitDeclarations {
        instant,
        operation,
        compacted,
        schema_json,
        writes: output.writes,
        log_files: output.logs,
        unadmitted_fields: output.unadmitted,
        original,
        stats,
    })
}
#[cfg(test)]
#[path = "mor_tests.rs"]
mod tests;
