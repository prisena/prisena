//! Bounded source-neutral v6 JSON commit declarations. No table, snapshot,
//! filesystem, schema, Avro, provider, native, or row authority.
use json::{Index, JsonError, JsonLimits, Kind};
use prisena_json as json;
pub use prisena_json::Text;
pub mod mor;
use std::{alloc::Layout, ops::Range};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Commit,
    ReplaceCommit,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub json: JsonLimits,
    pub partitions: usize,
    pub writes: usize,
    pub replacements: usize,
    pub path_bytes: usize,
    pub file_id_bytes: usize,
    pub schema_bytes: usize,
    pub operation_bytes: usize,
    pub requested_bytes: usize,
    pub work_steps: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            json: JsonLimits {
                max_input_bytes: 1024 * 1024,
                max_depth: 32,
                max_nodes: 32768,
                max_string_bytes: 256 * 1024,
                max_total_string_bytes: 1024 * 1024,
                max_container_items: 8192,
                max_total_container_items: 32768,
                max_number_bytes: 64,
                max_work_steps: 32 * 1024 * 1024,
            },
            partitions: 256,
            writes: 1024,
            replacements: 1024,
            path_bytes: 4096,
            file_id_bytes: 256,
            schema_bytes: 256 * 1024,
            operation_bytes: 128,
            requested_bytes: 4 * 1024 * 1024,
            work_steps: 64 * 1024 * 1024,
        }
    }
}
#[derive(Debug, Eq, PartialEq)]
pub enum Error<E> {
    Json(JsonError<E>),
    Policy,
    Limit { axis: &'static str, offset: usize },
    Shape { field: &'static str, offset: usize },
    UnsafePath { offset: usize },
    Conflict { field: &'static str, offset: usize },
    Allocation { offset: usize },
    Interrupted(E),
}
impl<E: std::fmt::Display> std::fmt::Display for Error<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(e) => write!(f, "Hudi commit JSON: {e}"),
            Self::Policy => write!(
                f,
                "Hudi commit declaration limits may only narrow the fixed v6 profile"
            ),
            Self::Limit { axis, offset } => write!(
                f,
                "Hudi commit {axis} limit exceeded at original byte {offset}"
            ),
            Self::Shape { field, offset } => write!(
                f,
                "Unsupported Hudi commit {field} declaration at original byte {offset}"
            ),
            Self::UnsafePath { offset } => write!(
                f,
                "Unsafe literal Hudi member declaration at original byte {offset}"
            ),
            Self::Conflict { field, offset } => write!(
                f,
                "Conflicting Hudi commit {field} declarations at original byte {offset}"
            ),
            Self::Allocation { offset } => write!(
                f,
                "Cannot reserve bounded Hudi declarations at original byte {offset}"
            ),
            Self::Interrupted(e) => write!(f, "Hudi commit declaration interrupted: {e}"),
        }
    }
}
impl<E: std::fmt::Debug + std::fmt::Display> std::error::Error for Error<E> {}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WriteDeclaration<'a> {
    pub partition: Text<'a>,
    pub file_id: Text<'a>,
    pub path: Text<'a>,
    pub previous_commit: Option<Text<'a>>,
    pub declared_file_bytes: Option<u64>,
    /// Exact original object, including unprojected declarations.
    pub source: Range<usize>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReplacedGroup<'a> {
    pub partition: Text<'a>,
    pub file_id: Text<'a>,
    pub source: Range<usize>,
}
#[derive(Debug, Eq, PartialEq)]
pub struct CommitDeclarations<'a> {
    pub action: Action,
    pub instant: &'a str,
    pub operation: Option<Text<'a>>,
    /// Outer JSON string declaration only. Its decoded content has no JSON,
    /// Avro, type-expansion, default, schema or compatibility admission here.
    pub schema_json: Option<Text<'a>>,
    pub writes: Vec<WriteDeclaration<'a>>,
    pub replacements: Vec<ReplacedGroup<'a>>,
    /// Every original JSON node/key, including unknown metadata, in source order.
    pub original: Index<'a>,
    pub work_steps: usize,
    pub requested_bytes: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StorageQuote {
    pub index_bytes: usize,
    pub write_bytes: usize,
    pub replacement_bytes: usize,
    pub peak_requested_bytes: usize,
}
fn narrow(l: &Limits) -> bool {
    let c = Limits::default();
    let a = l.json;
    let b = c.json;
    [
        (a.max_input_bytes, b.max_input_bytes),
        (a.max_depth, b.max_depth),
        (a.max_nodes, b.max_nodes),
        (a.max_string_bytes, b.max_string_bytes),
        (a.max_total_string_bytes, b.max_total_string_bytes),
        (a.max_container_items, b.max_container_items),
        (a.max_total_container_items, b.max_total_container_items),
        (a.max_number_bytes, b.max_number_bytes),
        (a.max_work_steps, b.max_work_steps),
        (l.partitions, c.partitions),
        (l.writes, c.writes),
        (l.replacements, c.replacements),
        (l.path_bytes, c.path_bytes),
        (l.file_id_bytes, c.file_id_bytes),
        (l.schema_bytes, c.schema_bytes),
        (l.operation_bytes, c.operation_bytes),
        (l.requested_bytes, c.requested_bytes),
        (l.work_steps, c.work_steps),
    ]
    .into_iter()
    .all(|(x, y)| x <= y)
}
fn limit<E>(axis: &'static str, offset: usize) -> Error<E> {
    Error::Limit { axis, offset }
}
fn layout<T, E>(count: usize) -> Result<usize, Error<E>> {
    Layout::array::<T>(count)
        .map(|l| l.size())
        .map_err(|_| limit("storage arithmetic", 0))
}
/// Allocation-free prior component quote. Source bytes, caller E/checkpoint
/// storage, allocator overhead and process RSS are separate. All actual parser
/// heap requests (including failure/cancel prefixes) fit this quote; no growth
/// allocation is permitted. This creates no payment/publication authority.
pub fn storage_quote<E>(source_bytes: usize, l: &Limits) -> Result<StorageQuote, Error<E>> {
    if !narrow(l) {
        return Err(Error::Policy);
    }
    if source_bytes > l.json.max_input_bytes {
        return Err(limit("source bytes", 0));
    }
    let index_bytes = layout::<json::Node, E>(source_bytes.min(l.json.max_nodes))?;
    let write_bytes = layout::<WriteDeclaration<'_>, E>(source_bytes.min(l.writes))?;
    let replacement_bytes = layout::<ReplacedGroup<'_>, E>(source_bytes.min(l.replacements))?;
    let peak_requested_bytes = index_bytes
        .checked_add(write_bytes)
        .and_then(|v| v.checked_add(replacement_bytes))
        .ok_or_else(|| limit("storage arithmetic", 0))?;
    // The quote may be larger than the caller's requested-storage cap. Decode
    // applies the cap to the measured exact families before each reservation.
    Ok(StorageQuote {
        index_bytes,
        write_bytes,
        replacement_bytes,
        peak_requested_bytes,
    })
}
struct Meter<F> {
    check: F,
    used: usize,
    cap: usize,
}
impl<E, F: FnMut() -> Result<(), E>> Meter<F> {
    fn check(&mut self) -> Result<(), Error<E>> {
        (self.check)().map_err(Error::Interrupted)
    }
    fn charge(&mut self, n: usize, at: usize) -> Result<(), Error<E>> {
        self.used = self
            .used
            .checked_add(n)
            .filter(|n| *n <= self.cap)
            .ok_or_else(|| limit("work steps", at))?;
        self.check()
    }
    fn copy<'a>(&mut self, text: Text<'a>, buf: &mut [u8]) -> Result<usize, Error<E>> {
        self.charge(text.range().len(), text.range().start)?;
        text.copy_into(buf, &mut self.check).map_err(|e| match e {
            JsonError::Interrupted(e) => Error::Interrupted(e),
            other => Error::Json(other),
        })
    }
}
fn members<'b>(i: &'b Index<'_>, parent: usize) -> impl Iterator<Item = (usize, usize)> + 'b {
    let mut at = parent + 1;
    let end = i.node(parent).next;
    std::iter::from_fn(move || {
        if at >= end {
            return None;
        }
        let key = at;
        let value = key + 1;
        at = i.node(value).next;
        Some((key, value))
    })
}
fn elements<'b>(i: &'b Index<'_>, parent: usize) -> impl Iterator<Item = usize> + 'b {
    let mut at = parent + 1;
    let end = i.node(parent).next;
    std::iter::from_fn(move || {
        if at >= end {
            return None;
        }
        let value = at;
        at = i.node(value).next;
        Some(value)
    })
}
fn key_is<E, F: FnMut() -> Result<(), E>>(
    i: &Index<'_>,
    id: usize,
    name: &str,
    m: &mut Meter<F>,
) -> Result<bool, Error<E>> {
    m.charge(1, i.node(id).start)?;
    let t = i.text(id).expect("key index invariant");
    if t.decoded_len() != name.len() {
        return Ok(false);
    }
    let mut buf = [0; 128];
    let n = m.copy(t, &mut buf)?;
    m.charge(n + 1, t.range().start)?;
    Ok(&buf[..n] == name.as_bytes())
}
fn field<E, F: FnMut() -> Result<(), E>>(
    i: &Index<'_>,
    parent: usize,
    name: &'static str,
    m: &mut Meter<F>,
) -> Result<Option<usize>, Error<E>> {
    for (key, value) in members(i, parent) {
        if key_is(i, key, name, m)? {
            return Ok(Some(value));
        }
    }
    Ok(None)
}
fn object<E>(i: &Index<'_>, id: usize, label: &'static str) -> Result<usize, Error<E>> {
    if i.node(id).kind != Kind::Object {
        return Err(Error::Shape {
            field: label,
            offset: i.node(id).start,
        });
    }
    Ok(id)
}
fn optional_object<E, F: FnMut() -> Result<(), E>>(
    i: &Index<'_>,
    parent: usize,
    name: &'static str,
    m: &mut Meter<F>,
) -> Result<Option<usize>, Error<E>> {
    match field(i, parent, name, m)? {
        None => Ok(None),
        Some(id) if i.node(id).kind == Kind::Null => Ok(None),
        Some(id) => object(i, id, name).map(Some),
    }
}
fn text<'a, E>(
    i: &Index<'a>,
    id: usize,
    label: &'static str,
    max: usize,
) -> Result<Text<'a>, Error<E>> {
    let t = i.text(id).ok_or(Error::Shape {
        field: label,
        offset: i.node(id).start,
    })?;
    if t.decoded_len() > max {
        return Err(limit(label, t.range().start));
    }
    Ok(t)
}
fn optional_text<'a, E, F: FnMut() -> Result<(), E>>(
    i: &Index<'a>,
    parent: usize,
    name: &'static str,
    max: usize,
    m: &mut Meter<F>,
) -> Result<Option<Text<'a>>, Error<E>> {
    match field(i, parent, name, m)? {
        None => Ok(None),
        Some(id) if i.node(id).kind == Kind::Null => Ok(None),
        Some(id) => text(i, id, name, max).map(Some),
    }
}
fn required_text<'a, E, F: FnMut() -> Result<(), E>>(
    i: &Index<'a>,
    parent: usize,
    name: &'static str,
    max: usize,
    m: &mut Meter<F>,
) -> Result<Text<'a>, Error<E>> {
    let id = field(i, parent, name, m)?.ok_or(Error::Shape {
        field: name,
        offset: i.node(parent).start,
    })?;
    text(i, id, name, max)
}
/// Literal UTF-8 relative spelling. Percent sequences are never URL decoded.
pub fn safe_relative(s: &str, empty: bool) -> bool {
    if s.is_empty() {
        return empty;
    }
    !s.starts_with('/')
        && !s.contains(['\\', ':'])
        && !s.chars().any(char::is_control)
        && s.split('/').all(|p| !p.is_empty() && p != "." && p != "..")
}
fn decoded<'b, E, F: FnMut() -> Result<(), E>>(
    t: Text<'_>,
    buf: &'b mut [u8],
    m: &mut Meter<F>,
) -> Result<&'b str, Error<E>> {
    let n = m.copy(t, buf)?;
    m.charge(n, t.range().start)?;
    std::str::from_utf8(&buf[..n]).map_err(|_| Error::Shape {
        field: "validated UTF-8 invariant",
        offset: t.range().start,
    })
}
fn path<E, F: FnMut() -> Result<(), E>>(
    t: Text<'_>,
    empty: bool,
    m: &mut Meter<F>,
) -> Result<(), Error<E>> {
    let mut b = [0; 4096];
    let s = decoded(t, &mut b, m)?;
    // Prepay contains, control-scalar traversal, split and component comparisons.
    m.charge(4 * s.len() + 1, t.range().start)?;
    if !safe_relative(s, empty) {
        return Err(Error::UnsafePath {
            offset: t.range().start,
        });
    }
    Ok(())
}
// An admitted ID is one unambiguous official basename component. The exact
// official parser splits from the left; allowing '_' inside the ID would let
// a right-split reconstruction name a different group/instant. Apply the same
// component profile to replacement IDs so group exclusion cannot disagree.
fn file_id_component<E, F: FnMut() -> Result<(), E>>(
    id: &str,
    offset: usize,
    m: &mut Meter<F>,
) -> Result<(), Error<E>> {
    m.charge(id.len() + 1, offset)?;
    if id.contains('/') {
        return Err(Error::UnsafePath { offset });
    }
    m.charge(id.len() + 1, offset)?;
    if id.contains('_') {
        return Err(Error::Shape {
            field: "fileId basename component",
            offset,
        });
    }
    Ok(())
}
fn write<'a, E, F: FnMut() -> Result<(), E>>(
    i: &Index<'a>,
    partition: Text<'a>,
    id: usize,
    instant: &str,
    l: &Limits,
    m: &mut Meter<F>,
) -> Result<WriteDeclaration<'a>, Error<E>> {
    object(i, id, "write stat")?;
    let file_id = required_text(i, id, "fileId", l.file_id_bytes, m)?;
    let name = required_text(i, id, "path", l.path_bytes, m)?;
    path(file_id, false, m)?;
    path(name, false, m)?;
    let mut pb = [0; 4096];
    let p = decoded(partition, &mut pb, m)?;
    let mut ib = [0; 256];
    let fid = decoded(file_id, &mut ib, m)?;
    let mut nb = [0; 4096];
    let n = decoded(name, &mut nb, m)?;
    file_id_component(fid, file_id.range().start, m)?;
    if let Some(pt) = optional_text(i, id, "partitionPath", l.path_bytes, m)? {
        let mut b = [0; 4096];
        let actual = decoded(pt, &mut b, m)?;
        m.charge(actual.len() + p.len() + 1, pt.range().start)?;
        if actual != p {
            return Err(Error::Conflict {
                field: "partitionPath",
                offset: pt.range().start,
            });
        }
    }
    m.charge(n.len() + 1, name.range().start)?;
    let (parent, base) = n.rsplit_once('/').unwrap_or(("", n));
    m.charge(parent.len() + p.len() + 1, name.range().start)?;
    if parent != p {
        return Err(Error::Conflict {
            field: "partition/path",
            offset: name.range().start,
        });
    }
    // Prepay left splitting, file-id comparison, extension and instant comparisons.
    m.charge(
        2 * base.len() + fid.len() + instant.len() + 16,
        name.range().start,
    )?;
    let mut parts = base.split('_');
    let named_id = parts.next();
    let token = parts.next();
    let suffix = parts.next();
    if parts.next().is_some()
        || named_id != Some(fid)
        || token.is_none_or(str::is_empty)
        || suffix.and_then(|s| s.strip_suffix(".parquet")) != Some(instant)
    {
        return Err(Error::Conflict {
            field: "fileId/instant/base filename",
            offset: name.range().start,
        });
    }
    // This staged v6 COW declaration profile refuses explicit MOR members;
    // MOR remains a separate required stage of the overall plugin goal.
    for name in ["baseFile", "logFiles"] {
        if let Some(v) = field(i, id, name, m)?
            && i.node(v).kind != Kind::Null
        {
            return Err(Error::Shape {
                field: "COW stat contains MOR field",
                offset: i.node(v).start,
            });
        }
    }
    let previous_commit = optional_text(i, id, "prevCommit", 32, m)?;
    if let Some(t) = previous_commit {
        let mut b = [0; 32];
        let p = decoded(t, &mut b, m)?;
        m.charge(p.len() + 4, t.range().start)?;
        if p != "null" && ((p.is_empty() || p.len() > 32) || !p.bytes().all(|c| c.is_ascii_digit()))
        {
            return Err(Error::Shape {
                field: "prevCommit",
                offset: t.range().start,
            });
        }
    }
    let declared_file_bytes = match field(i, id, "fileSizeInBytes", m)? {
        None => None,
        Some(v) if i.node(v).kind == Kind::Null => None,
        Some(v) => {
            let n = i.node(v);
            m.charge(n.end - n.start, n.start)?;
            let bytes = &i.bytes()[n.start..n.end];
            let mut value = 0u64;
            if n.kind != Kind::Number || bytes.is_empty() {
                return Err(Error::Shape {
                    field: "fileSizeInBytes",
                    offset: n.start,
                });
            }
            for b in bytes {
                if !b.is_ascii_digit() {
                    return Err(Error::Shape {
                        field: "fileSizeInBytes",
                        offset: n.start,
                    });
                }
                value = value
                    .checked_mul(10)
                    .and_then(|v| v.checked_add(u64::from(b - b'0')))
                    .ok_or(Error::Shape {
                        field: "fileSizeInBytes",
                        offset: n.start,
                    })?;
            }
            Some(value)
        }
    };
    let node = i.node(id);
    Ok(WriteDeclaration {
        partition,
        file_id,
        path: name,
        previous_commit,
        declared_file_bytes,
        source: node.start..node.end,
    })
}
#[derive(Clone, Copy)]
struct Counts {
    writes: usize,
    replacements: usize,
}
fn walk<'a, E, F: FnMut() -> Result<(), E>>(
    i: &Index<'a>,
    action: Action,
    instant: &str,
    l: &Limits,
    m: &mut Meter<F>,
    mut writes: Option<&mut Vec<WriteDeclaration<'a>>>,
    mut replaced: Option<&mut Vec<ReplacedGroup<'a>>>,
) -> Result<Counts, Error<E>> {
    let mut count = Counts {
        writes: 0,
        replacements: 0,
    };
    let mut partitions = 0usize;
    if let Some(map) = optional_object(i, 0, "partitionToWriteStats", m)? {
        for (key, arr) in members(i, map) {
            m.charge(1, i.node(key).start)?;
            partitions += 1;
            if partitions > l.partitions {
                return Err(limit("partitions", i.node(key).start));
            }
            let partition = text(i, key, "partition", l.path_bytes)?;
            path(partition, true, m)?;
            if i.node(arr).kind != Kind::Array {
                return Err(Error::Shape {
                    field: "write stats",
                    offset: i.node(arr).start,
                });
            }
            for item in elements(i, arr) {
                count.writes += 1;
                if count.writes > l.writes {
                    return Err(limit("writes", i.node(item).start));
                }
                let w = write(i, partition, item, instant, l, m)?;
                if let Some(out) = writes.as_mut() {
                    if out.len() == out.capacity() {
                        return Err(Error::Allocation {
                            offset: i.node(item).start,
                        });
                    }
                    out.push(w);
                }
            }
        }
    }
    if let Some(map) = optional_object(i, 0, "partitionToReplaceFileIds", m)? {
        for (key, arr) in members(i, map) {
            m.charge(1, i.node(key).start)?;
            partitions += 1;
            if partitions > l.partitions {
                return Err(limit("partitions", i.node(key).start));
            }
            let partition = text(i, key, "partition", l.path_bytes)?;
            path(partition, true, m)?;
            if i.node(arr).kind != Kind::Array {
                return Err(Error::Shape {
                    field: "replace ids",
                    offset: i.node(arr).start,
                });
            }
            for item in elements(i, arr) {
                count.replacements += 1;
                if count.replacements > l.replacements {
                    return Err(limit("replacements", i.node(item).start));
                }
                if action != Action::ReplaceCommit {
                    return Err(Error::Conflict {
                        field: "replacement ids in commit",
                        offset: i.node(item).start,
                    });
                }
                let file_id = text(i, item, "fileId", l.file_id_bytes)?;
                path(file_id, false, m)?;
                let mut b = [0; 256];
                let id_text = decoded(file_id, &mut b, m)?;
                file_id_component(id_text, file_id.range().start, m)?;
                if let Some(out) = replaced.as_mut() {
                    if out.len() == out.capacity() {
                        return Err(Error::Allocation {
                            offset: i.node(item).start,
                        });
                    }
                    out.push(ReplacedGroup {
                        partition,
                        file_id,
                        source: i.node(item).start..i.node(item).end,
                    });
                }
            }
        }
    }
    Ok(count)
}
// One original bounded JSON arena for both COW and MOR projections. The caller
// validates its own prior quote first. This is the pre-existing COW admission
// sequence, moved without changing checkpoint/work/error order.
fn indexed<'a, E, F: FnMut() -> Result<(), E>>(
    bytes: &'a [u8],
    instant: &str,
    l: &Limits,
    mut checkpoint: F,
) -> Result<(Index<'a>, Meter<F>, usize), Error<E>> {
    checkpoint().map_err(Error::Interrupted)?;
    if instant.is_empty() || instant.len() > 32 {
        return Err(Error::Shape {
            field: "v6 instant token",
            offset: 0,
        });
    }
    if instant.len() > l.work_steps {
        return Err(limit("work steps", 0));
    }
    if !instant.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Shape {
            field: "v6 instant token",
            offset: 0,
        });
    }
    // Measure before index reservation, including a prior exact Layout cap.
    let mut jl = l.json;
    jl.max_work_steps = jl.max_work_steps.min(l.work_steps - instant.len());
    let stats = json::measure(bytes, &jl, &mut checkpoint).map_err(Error::Json)?;
    let index_bytes = layout::<json::Node, E>(stats.nodes)?;
    if index_bytes > l.requested_bytes {
        return Err(limit("requested bytes", 0));
    }
    // index() revalidates and constructs with one exact reservation. Its own
    // two complete grammar passes plus this preceding measurement are charged.
    jl.max_work_steps = jl
        .max_work_steps
        .min(l.work_steps - instant.len() - stats.work_steps);
    let original = json::index(bytes, &jl, &mut checkpoint).map_err(Error::Json)?;
    let used = original
        .stats
        .work_steps
        .checked_add(stats.work_steps)
        .and_then(|n| n.checked_add(instant.len()))
        .filter(|n| *n <= l.work_steps)
        .ok_or_else(|| limit("work steps", 0))?;
    let m = Meter {
        check: checkpoint,
        used,
        cap: l.work_steps,
    };
    Ok((original, m, index_bytes))
}

/// Caller supplies one exact completed v6/layout-1 action and textual instant.
/// This projection neither proves those facts nor selects an instant or files.
pub fn decode<'a, E>(
    bytes: &'a [u8],
    action: Action,
    instant: &'a str,
    l: Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<CommitDeclarations<'a>, Error<E>> {
    let quote = storage_quote::<E>(bytes.len(), &l)?;
    let (original, mut m, index_bytes) = indexed(bytes, instant, &l, checkpoint)?;
    object(&original, 0, "commit root")?;
    let operation = optional_text(&original, 0, "operationType", l.operation_bytes, &mut m)?;
    let schema_json = match optional_object(&original, 0, "extraMetadata", &mut m)? {
        None => None,
        Some(extra) => optional_text(&original, extra, "schema", l.schema_bytes, &mut m)?,
    };
    let counts = walk(&original, action, instant, &l, &mut m, None, None)?;
    let write_bytes = layout::<WriteDeclaration<'_>, E>(counts.writes)?;
    let replacement_bytes = layout::<ReplacedGroup<'_>, E>(counts.replacements)?;
    let requested_bytes = index_bytes
        .checked_add(write_bytes)
        .and_then(|v| v.checked_add(replacement_bytes))
        .filter(|n| *n <= l.requested_bytes)
        .ok_or_else(|| limit("requested bytes", 0))?;
    debug_assert!(requested_bytes <= quote.peak_requested_bytes);
    m.check()?;
    let mut writes = Vec::new();
    writes
        .try_reserve_exact(counts.writes)
        .map_err(|_| Error::Allocation { offset: 0 })?;
    m.check()?;
    let mut replacements = Vec::new();
    replacements
        .try_reserve_exact(counts.replacements)
        .map_err(|_| Error::Allocation { offset: 0 })?;
    walk(
        &original,
        action,
        instant,
        &l,
        &mut m,
        Some(&mut writes),
        Some(&mut replacements),
    )?;
    m.check()?;
    Ok(CommitDeclarations {
        action,
        instant,
        operation,
        schema_json,
        writes,
        replacements,
        original,
        work_steps: m.used,
        requested_bytes,
    })
}
