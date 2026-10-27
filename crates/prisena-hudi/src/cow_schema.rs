//! Bounded Avro declaration arenas for the finite v6 COW/MOR profiles.
//!
//! Outer input is the existing validated JSON `Text`. The explicit inner entry
//! borrows original Avro JSON bytes and selects user or full stored-meta shape.
//! Neither input is a commit/source token.
//! The shared JSON grammar decodes/indexes it; no DOM, Avro reader, Arrow, I/O,
//! default application or evolution runs here. Semantic offsets name decoded
//! schema bytes. Caller source identity, original payment and physical comparison
//! remain separate. In particular, agreeing physical files do not establish that
//! their fields equal this latest declaration.
use prisena_json::{self as json, Index, JsonError, JsonLimits, Kind, Text};
use std::{alloc::Layout, fmt, mem::size_of};

pub const MAX_OUTER_BYTES: usize = 256 * 1024;
pub const MAX_DECODED_BYTES: usize = 64 * 1024;
pub const MAX_JSON_NODES: usize = 8192;
pub const MAX_NODES: usize = 1024;
pub const MAX_FIELDS: usize = 512;
pub const MAX_DEPTH: usize = 8;
pub const MAX_NAME_BYTES: usize = 64 * 1024;
pub const MAX_WORK_STEPS: usize = 16 * 1024 * 1024;
/// Exact ceiling of the simultaneous Vec families below, not a safety margin.
pub const MAX_STORAGE_BYTES: usize = 2 * MAX_DECODED_BYTES
    + MAX_JSON_NODES * size_of::<json::Node>()
    + MAX_NODES * size_of::<PureNode>()
    + MAX_NODES * size_of::<Definition>()
    + MAX_NAME_BYTES;

/// Every axis may only narrow its fixed ceiling. Depth counts semantic type
/// edges; a transparent null-first union adds nullability, not another node.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub outer_bytes: usize,
    pub decoded_bytes: usize,
    pub json_nodes: usize,
    pub nodes: usize,
    pub fields: usize,
    pub depth: usize,
    /// Retained decoded field/fullname bytes, including inherited prefixes.
    /// Namespace syntax that a dotted fullname overrides is still checked under
    /// the independent decoded-input/work bounds, without retaining that text.
    pub name_bytes: usize,
    pub work_steps: usize,
    pub storage_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            outer_bytes: MAX_OUTER_BYTES,
            decoded_bytes: MAX_DECODED_BYTES,
            json_nodes: MAX_JSON_NODES,
            nodes: MAX_NODES,
            fields: MAX_FIELDS,
            depth: MAX_DEPTH,
            name_bytes: MAX_NAME_BYTES,
            work_steps: MAX_WORK_STEPS,
            storage_bytes: MAX_STORAGE_BYTES,
        }
    }
}
impl Limits {
    fn narrow(self) -> bool {
        let ceiling = Self::default();
        [
            (self.outer_bytes, ceiling.outer_bytes),
            (self.decoded_bytes, ceiling.decoded_bytes),
            (self.json_nodes, ceiling.json_nodes),
            (self.nodes, ceiling.nodes),
            (self.fields, ceiling.fields),
            (self.depth, ceiling.depth),
            (self.name_bytes, ceiling.name_bytes),
            (self.work_steps, ceiling.work_steps),
            (self.storage_bytes, ceiling.storage_bytes),
        ]
        .into_iter()
        .all(|(value, max)| value <= max)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QuoteError {
    InvalidLimits,
    Limit(&'static str),
}
#[derive(Debug, Eq, PartialEq)]
pub enum Error<E> {
    Interrupted(E),
    Quote(QuoteError),
    Json(JsonError<E>),
    Invalid {
        field: &'static str,
        offset: usize,
    },
    Unsupported {
        feature: &'static str,
        offset: usize,
    },
    Limit {
        axis: &'static str,
        offset: usize,
    },
    Allocation,
}
impl<E> Error<E> {
    pub fn into_interrupted(self) -> Option<E> {
        match self {
            Self::Interrupted(error) => Some(error),
            _ => None,
        }
    }
}
impl<E: fmt::Display> fmt::Display for Error<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(e) => write!(f, "Hudi schema admission interrupted: {e}"),
            Self::Quote(e) => write!(f, "Hudi schema storage quote refused: {e:?}"),
            Self::Json(e) => write!(f, "Hudi decoded schema JSON: {e}"),
            Self::Invalid { field, offset } => {
                write!(f, "Invalid Hudi schema {field} at decoded byte {offset}")
            }
            Self::Unsupported { feature, offset } => write!(
                f,
                "Unsupported Hudi schema {feature} at decoded byte {offset}"
            ),
            Self::Limit { axis, offset } => {
                write!(f, "Hudi schema {axis} limit at decoded byte {offset}")
            }
            Self::Allocation => f.write_str("Cannot reserve bounded Hudi schema storage"),
        }
    }
}
impl<E: fmt::Debug + fmt::Display> std::error::Error for Error<E> {}
fn json_error<E>(error: JsonError<E>) -> Error<E> {
    match error {
        JsonError::Interrupted(e) => Error::Interrupted(e),
        other => Error::Json(other),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PureNodeKind {
    Boolean,
    Int,
    Long,
    Float,
    Double,
    Bytes,
    String,
    Date,
    TimestampMicros,
    Decimal10_5,
    Record,
    Array,
    Map,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Name {
    start: usize,
    end: usize,
}
impl Name {
    fn len(self) -> usize {
        self.end - self.start
    }
}
/// Preorder type node. `next` is the first node after this complete subtree.
/// Record children are ordered fields; Array/Map have one item/value child.
/// Map keys are implicitly non-null strings. No synthetic key field is added.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PureNode {
    kind: PureNodeKind,
    nullable: bool,
    field_name: Option<Name>,
    child: Option<usize>,
    next: usize,
}
impl PureNode {
    pub fn kind(&self) -> PureNodeKind {
        self.kind
    }
    pub fn nullable(&self) -> bool {
        self.nullable
    }
    pub fn child(&self) -> Option<usize> {
        self.child
    }
    pub fn next(&self) -> usize {
        self.next
    }
}
#[derive(Clone, Copy, Debug)]
struct Definition {
    node: usize,
    fullname: Name,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StorageQuote {
    /// Owned outer decode only; zero for borrowed inner source bytes.
    pub decoded_source_bytes: usize,
    pub json_index_bytes: usize,
    pub node_slots_bytes: usize,
    pub definition_slots_bytes: usize,
    pub names_bytes: usize,
    pub text_scratch_bytes: usize,
    pub peak_requested_bytes: usize,
}
fn layout<T>(count: usize) -> Result<usize, QuoteError> {
    Layout::array::<T>(count)
        .map(|l| l.size())
        .map_err(|_| QuoteError::Limit("storage arithmetic"))
}
fn json_limits(limits: &Limits, work_steps: usize) -> JsonLimits {
    JsonLimits {
        max_input_bytes: limits.decoded_bytes,
        max_depth: 4 * limits.depth + 4,
        max_nodes: limits.json_nodes,
        max_string_bytes: limits.decoded_bytes,
        max_total_string_bytes: limits.decoded_bytes,
        max_container_items: limits.json_nodes,
        max_total_container_items: limits.json_nodes,
        max_number_bytes: 64,
        max_work_steps: work_steps,
    }
}
/// Allocation-free prior requested-Layout envelope. Each own Vec reserves once,
/// at the stated bound; the existing JSON index reserves its measured node
/// count, bounded by decoded bytes and its node ceiling. All families overlap.
/// Caller Text/source, callback/error storage, stack shells, allocator overhead
/// and application funding are excluded. No old/new growth is permitted.
pub fn storage_quote(outer: Text<'_>, limits: &Limits) -> Result<StorageQuote, QuoteError> {
    if !limits.narrow() {
        return Err(QuoteError::InvalidLimits);
    }
    if outer.encoded().len() > limits.outer_bytes {
        return Err(QuoteError::Limit("outer bytes"));
    }
    let n = outer.decoded_len();
    if n > limits.decoded_bytes {
        return Err(QuoteError::Limit("decoded bytes"));
    }
    quote_parts(n, n, limits)
}
/// Allocation-free independent prior quote for borrowed inner Avro JSON.
/// No outer token or full-source copy is constructed. Caller bytes, callbacks,
/// errors, stack, allocator overhead and actual application P/W remain separate.
/// `outer_bytes` has no input to bound here; it still must not widen its ceiling.
pub fn inner_storage_quote(
    input_bytes: usize,
    limits: &Limits,
) -> Result<StorageQuote, QuoteError> {
    if !limits.narrow() {
        return Err(QuoteError::InvalidLimits);
    }
    if input_bytes > limits.decoded_bytes {
        return Err(QuoteError::Limit("decoded bytes"));
    }
    quote_parts(input_bytes, 0, limits)
}
fn quote_parts(
    n: usize,
    owned_source_bytes: usize,
    limits: &Limits,
) -> Result<StorageQuote, QuoteError> {
    let mut q = StorageQuote {
        decoded_source_bytes: layout::<u8>(owned_source_bytes)?,
        json_index_bytes: json::index_storage_quote::<std::convert::Infallible>(
            n,
            &json_limits(limits, limits.work_steps),
        )
        .map_err(|_| QuoteError::Limit("JSON index storage"))?,
        node_slots_bytes: layout::<PureNode>(n.min(limits.nodes))?,
        definition_slots_bytes: layout::<Definition>(n.min(limits.nodes))?,
        names_bytes: layout::<u8>(limits.name_bytes)?,
        text_scratch_bytes: layout::<u8>(n)?,
        peak_requested_bytes: 0,
    };
    for bytes in [
        q.decoded_source_bytes,
        q.json_index_bytes,
        q.node_slots_bytes,
        q.definition_slots_bytes,
        q.names_bytes,
        q.text_scratch_bytes,
    ] {
        q.peak_requested_bytes = q
            .peak_requested_bytes
            .checked_add(bytes)
            .ok_or(QuoteError::Limit("storage arithmetic"))?;
    }
    if q.peak_requested_bytes > limits.storage_bytes {
        return Err(QuoteError::Limit("requested storage"));
    }
    Ok(q)
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stats {
    /// Zero for an original borrowed inner declaration: no outer token exists.
    pub outer_encoded_bytes: usize,
    pub decoded_bytes: usize,
    pub json_nodes: usize,
    pub nodes: usize,
    pub fields: usize,
    pub names_bytes: usize,
    pub work_steps: usize,
}
/// No source borrow/String/JSON index/Arrow/runtime/payment survives construction.
/// Physical-required can be contained by declared-nullable, but this leaf does
/// not perform that comparison or infer equality/evolution from physical files.
#[derive(Debug)]
pub struct OwnedSchema {
    nodes: Vec<PureNode>,
    names: Vec<u8>,
    definitions: Vec<Definition>,
    stats: Stats,
    quote: StorageQuote,
}
impl OwnedSchema {
    pub fn nodes(&self) -> &[PureNode] {
        &self.nodes
    }
    pub fn field_name(&self, node: usize) -> Option<&str> {
        let name = self.nodes.get(node)?.field_name?;
        std::str::from_utf8(self.names.get(name.start..name.end)?).ok()
    }
    pub fn definition_name(&self, node: usize) -> Option<&str> {
        let name = self.definitions.iter().find(|d| d.node == node)?.fullname;
        std::str::from_utf8(self.names.get(name.start..name.end)?).ok()
    }
    pub fn stats(&self) -> Stats {
        self.stats
    }
    pub fn allocation_quote(&self) -> StorageQuote {
        self.quote
    }
    pub fn retained_heap_bytes(&self) -> Option<usize> {
        self.nodes
            .capacity()
            .checked_mul(size_of::<PureNode>())?
            .checked_add(self.names.capacity())?
            .checked_add(
                self.definitions
                    .capacity()
                    .checked_mul(size_of::<Definition>())?,
            )
    }
}
/// Caller-selected interpretation of the complete inner declaration. Neither
/// variant is source/row/payment authority; no meta field is stripped or added.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InnerSchemaForm {
    /// Reject top-level reserved Hudi metadata, with the original strict attrs.
    UserFields,
    /// Require the first five fixed nullable String fields in exact order.
    /// Only these root fields may additionally have a missing or empty doc.
    /// Their default remains the original missing-or-null nullable policy.
    FullStoredMetadata,
}
const STORED_METADATA_FIELDS: [&str; 5] = [
    "_hoodie_commit_time",
    "_hoodie_commit_seqno",
    "_hoodie_record_key",
    "_hoodie_partition_path",
    "_hoodie_file_name",
];

struct Meter<F> {
    check: F,
    used: usize,
    cap: usize,
}
impl<E, F: FnMut() -> Result<(), E>> Meter<F> {
    fn live(&mut self) -> Result<(), Error<E>> {
        (self.check)().map_err(Error::Interrupted)
    }
    fn charge(&mut self, n: usize, offset: usize) -> Result<(), Error<E>> {
        self.used = self
            .used
            .checked_add(n)
            .filter(|n| *n <= self.cap)
            .ok_or(Error::Limit {
                axis: "work",
                offset,
            })?;
        self.live()
    }
}
fn reserve<T, E>(count: usize) -> Result<Vec<T>, Error<E>> {
    let mut vec = Vec::new();
    vec.try_reserve_exact(count)
        .map_err(|_| Error::Allocation)?;
    if vec.capacity() != count {
        return Err(Error::Allocation);
    }
    Ok(vec)
}
struct Walk<'i, 's, F> {
    index: &'i Index<'s>,
    limits: Limits,
    meter: Meter<F>,
    scratch: Vec<u8>,
    nodes: Vec<PureNode>,
    names: Vec<u8>,
    definitions: Vec<Definition>,
    fields: usize,
    inner_form: Option<InnerSchemaForm>,
}
impl<'s, E, F: FnMut() -> Result<(), E>> Walk<'_, 's, F> {
    fn at(&self, id: usize) -> usize {
        self.index.node(id).start
    }
    fn invalid(&self, id: usize, field: &'static str) -> Error<E> {
        Error::Invalid {
            field,
            offset: self.at(id),
        }
    }
    fn unsupported(&self, id: usize, feature: &'static str) -> Error<E> {
        Error::Unsupported {
            feature,
            offset: self.at(id),
        }
    }
    fn is(&mut self, id: usize, literal: &str) -> Result<bool, Error<E>> {
        self.meter.charge(1, self.at(id))?;
        let Some(text) = self.index.text(id) else {
            return Ok(false);
        };
        if text.decoded_len() != literal.len() {
            return Ok(false);
        }
        self.meter
            .charge(32 + text.encoded().len() + literal.len(), self.at(id))?;
        let mut bytes = [0; 32];
        let n = text
            .copy_into(&mut bytes, &mut self.meter.check)
            .map_err(json_error)?;
        Ok(&bytes[..n] == literal.as_bytes())
    }
    fn field(&mut self, parent: usize, name: &str) -> Result<Option<usize>, Error<E>> {
        let mut at = parent + 1;
        while at < self.index.node(parent).next {
            if self.is(at, name)? {
                return Ok(Some(at + 1));
            }
            at = self.index.node(at + 1).next;
        }
        Ok(None)
    }
    fn required(&mut self, parent: usize, name: &'static str) -> Result<usize, Error<E>> {
        self.field(parent, name)?
            .ok_or_else(|| self.invalid(parent, name))
    }
    fn attributes(&mut self, parent: usize, allowed: &[&str]) -> Result<(), Error<E>> {
        let mut at = parent + 1;
        while at < self.index.node(parent).next {
            self.meter.charge(1, self.at(at))?;
            let mut known = false;
            for name in allowed {
                known |= self.is(at, name)?;
            }
            if !known {
                return Err(self.unsupported(at, "attribute (including aliases/doc/order)"));
            }
            at = self.index.node(at + 1).next;
        }
        Ok(())
    }
    fn text(&self, id: usize) -> Result<Text<'s>, Error<E>> {
        if self.index.node(id).kind != Kind::String {
            return Err(self.invalid(id, "string"));
        }
        self.index
            .text(id)
            .ok_or_else(|| self.invalid(id, "string"))
    }
    fn decoded(&mut self, id: usize) -> Result<usize, Error<E>> {
        let text = self.text(id)?;
        self.meter.charge(text.encoded().len(), self.at(id))?;
        text.copy_into(&mut self.scratch, &mut self.meter.check)
            .map_err(json_error)
    }
    fn validate_name(
        &mut self,
        n: usize,
        dotted: bool,
        empty: bool,
        id: usize,
    ) -> Result<(), Error<E>> {
        if n == 0 && !empty {
            return Err(self.invalid(id, "empty name"));
        }
        let mut first = true;
        for at in 0..n {
            self.meter.charge(1, self.at(id))?;
            let b = self.scratch[at];
            if b == b'.' && dotted && !first {
                first = true;
                continue;
            }
            if !(b.is_ascii_alphabetic() || b == b'_' || (!first && b.is_ascii_digit())) {
                return Err(self.invalid(id, "Avro name/fullname"));
            }
            first = false;
        }
        if n != 0 && first {
            return Err(self.invalid(id, "Avro name/fullname"));
        }
        Ok(())
    }
    fn room(&self, n: usize, id: usize) -> Result<(), Error<E>> {
        if self
            .names
            .len()
            .checked_add(n)
            .is_none_or(|len| len > self.limits.name_bytes || len > self.names.capacity())
        {
            return Err(Error::Limit {
                axis: "names",
                offset: self.at(id),
            });
        }
        Ok(())
    }
    fn name(&mut self, id: usize, dotted: bool) -> Result<Name, Error<E>> {
        let n = self.decoded(id)?;
        self.validate_name(n, dotted, false, id)?;
        self.room(n, id)?;
        self.meter.charge(n, self.at(id))?;
        let start = self.names.len();
        self.names.extend_from_slice(&self.scratch[..n]);
        Ok(Name {
            start,
            end: self.names.len(),
        })
    }
    fn named(&mut self, id: usize, inherited: Name, node: usize) -> Result<Name, Error<E>> {
        let name_id = self.required(id, "name")?;
        let raw = self.name(name_id, true)?;
        self.meter.charge(raw.len(), self.at(name_id))?;
        let dot = self.names[raw.start..raw.end]
            .iter()
            .rposition(|b| *b == b'.');
        let explicit = if let Some(ns) = self.field(id, "namespace")? {
            let n = self.decoded(ns)?;
            self.validate_name(n, true, true, ns)?;
            Some(n)
        } else {
            None
        };
        let (fullname, namespace) = if let Some(dot) = dot {
            // Avro fullname overrides namespace; even the ignored attribute's
            // spelling is checked, never used as a second namespace authority.
            (
                raw,
                Name {
                    start: raw.start,
                    end: raw.start + dot,
                },
            )
        } else {
            let len = explicit.unwrap_or(inherited.len());
            if len == 0 {
                (raw, Name::default())
            } else {
                self.room(len + 1, name_id)?;
                self.meter
                    .charge(raw.len() + 2 * len + 2, self.at(name_id))?;
                self.names.resize(raw.end + len + 1, 0);
                self.names
                    .copy_within(raw.start..raw.end, raw.start + len + 1);
                if explicit.is_some() {
                    self.names[raw.start..raw.start + len].copy_from_slice(&self.scratch[..len]);
                } else {
                    self.names
                        .copy_within(inherited.start..inherited.end, raw.start);
                }
                self.names[raw.start + len] = b'.';
                (
                    Name {
                        start: raw.start,
                        end: self.names.len(),
                    },
                    Name {
                        start: raw.start,
                        end: raw.start + len,
                    },
                )
            }
        };
        let base = if namespace.len() == 0 {
            fullname.start
        } else {
            namespace.end + 1
        };
        self.meter.charge(fullname.end - base, self.at(name_id))?;
        if [
            b"null".as_slice(),
            b"boolean",
            b"int",
            b"long",
            b"float",
            b"double",
            b"bytes",
            b"string",
        ]
        .contains(&&self.names[base..fullname.end])
        {
            return Err(self.invalid(name_id, "primitive name redefinition"));
        }
        for definition in &self.definitions {
            self.meter.charge(1 + fullname.len(), self.at(name_id))?;
            if self.names[definition.fullname.start..definition.fullname.end]
                == self.names[fullname.start..fullname.end]
            {
                return Err(self.invalid(name_id, "duplicate named definition"));
            }
        }
        if self.definitions.len() == self.definitions.capacity() {
            return Err(Error::Limit {
                axis: "definitions",
                offset: self.at(id),
            });
        }
        self.definitions.push(Definition { node, fullname });
        Ok(namespace)
    }
    fn push(
        &mut self,
        kind: PureNodeKind,
        nullable: bool,
        field_name: Option<Name>,
        id: usize,
    ) -> Result<usize, Error<E>> {
        if self.nodes.len() == self.nodes.capacity() {
            return Err(Error::Limit {
                axis: "nodes",
                offset: self.at(id),
            });
        }
        self.meter.charge(1, self.at(id))?;
        let at = self.nodes.len();
        self.nodes.push(PureNode {
            kind,
            nullable,
            field_name,
            child: None,
            next: at + 1,
        });
        Ok(at)
    }
    fn primitive(&mut self, id: usize) -> Result<Option<PureNodeKind>, Error<E>> {
        for (name, kind) in [
            ("boolean", PureNodeKind::Boolean),
            ("int", PureNodeKind::Int),
            ("long", PureNodeKind::Long),
            ("float", PureNodeKind::Float),
            ("double", PureNodeKind::Double),
            ("bytes", PureNodeKind::Bytes),
            ("string", PureNodeKind::String),
        ] {
            if self.is(id, name)? {
                return Ok(Some(kind));
            }
        }
        Ok(None)
    }
    fn exact_number(
        &mut self,
        parent: usize,
        name: &'static str,
        literal: &[u8],
    ) -> Result<(), Error<E>> {
        let id = self.required(parent, name)?;
        let n = self.index.node(id);
        self.meter.charge(n.end - n.start, n.start)?;
        if n.kind != Kind::Number || &self.index.bytes()[n.start..n.end] != literal {
            return Err(self.unsupported(id, "fixed5 DECIMAL(10,5) parameters"));
        }
        Ok(())
    }
    fn schema(
        &mut self,
        original: usize,
        depth: usize,
        repeated: bool,
        namespace: Name,
        field_name: Option<Name>,
    ) -> Result<usize, Error<E>> {
        self.meter.charge(1, self.at(original))?;
        if depth > self.limits.depth {
            return Err(Error::Limit {
                axis: "depth",
                offset: self.at(original),
            });
        }
        let mut id = original;
        let nullable = self.index.node(id).kind == Kind::Array;
        if nullable {
            let first = id + 1;
            if first >= self.index.node(id).next || !self.is(first, "null")? {
                return Err(self.unsupported(id, "null-first two-branch union"));
            }
            id = self.index.node(first).next;
            if id >= self.index.node(original).next
                || self.index.node(id).next != self.index.node(original).next
                || self.index.node(id).kind == Kind::Array
            {
                return Err(self.unsupported(original, "null-first two-branch union"));
            }
        }
        if self.index.node(id).kind == Kind::String {
            let kind = self
                .primitive(id)?
                .ok_or_else(|| self.unsupported(id, "named reference/null/recursion"))?;
            return self.push(kind, nullable, field_name, id);
        }
        if self.index.node(id).kind != Kind::Object {
            return Err(self.invalid(id, "schema object/string"));
        }
        let tag = self.required(id, "type")?;
        self.text(tag)?;
        if let Some(mut kind) = self.primitive(tag)? {
            self.attributes(id, &["type", "logicalType"])?;
            if let Some(logical) = self.field(id, "logicalType")? {
                kind = if kind == PureNodeKind::Int && self.is(logical, "date")? {
                    PureNodeKind::Date
                } else if kind == PureNodeKind::Long && self.is(logical, "timestamp-micros")? {
                    PureNodeKind::TimestampMicros
                } else {
                    return Err(self.unsupported(logical, "logical type"));
                };
            }
            return self.push(kind, nullable, field_name, id);
        }
        if self.is(tag, "fixed")? {
            self.attributes(
                id,
                &[
                    "type",
                    "name",
                    "namespace",
                    "size",
                    "logicalType",
                    "precision",
                    "scale",
                ],
            )?;
            let logical = self.required(id, "logicalType")?;
            if !self.is(logical, "decimal")? {
                return Err(self.unsupported(logical, "fixed logical type"));
            }
            self.exact_number(id, "size", b"5")?;
            self.exact_number(id, "precision", b"10")?;
            self.exact_number(id, "scale", b"5")?;
            let out = self.push(PureNodeKind::Decimal10_5, nullable, field_name, id)?;
            self.named(id, namespace, out)?;
            return Ok(out);
        }
        let record = self.is(tag, "record")?;
        let array = self.is(tag, "array")?;
        let map = self.is(tag, "map")?;
        if !(record || array || map) {
            return Err(self.unsupported(tag, "schema type/named reference"));
        }
        if record {
            self.attributes(id, &["type", "name", "namespace", "fields"])?;
            let out = self.push(PureNodeKind::Record, nullable, field_name, id)?;
            let ns = self.named(id, namespace, out)?;
            let fields = self.required(id, "fields")?;
            if self.index.node(fields).kind != Kind::Array {
                return Err(self.invalid(fields, "record fields array"));
            }
            let mut at = fields + 1;
            if at == self.index.node(fields).next {
                return Err(self.unsupported(fields, "empty record"));
            }
            // INNER_FORM_BEGIN root-field ordinal only; original mode is None.
            let mut field_ordinal = 0usize;
            // INNER_FORM_END
            while at < self.index.node(fields).next {
                self.meter.charge(1, self.at(at))?;
                self.fields += 1;
                if self.fields > self.limits.fields {
                    return Err(Error::Limit {
                        axis: "fields",
                        offset: self.at(at),
                    });
                }
                if self.index.node(at).kind != Kind::Object {
                    return Err(self.invalid(at, "record field object"));
                }
                // INNER_FORM_BEGIN only the full root's first five can have doc.
                let stored_meta = out == 0
                    && self.inner_form == Some(InnerSchemaForm::FullStoredMetadata)
                    && field_ordinal < STORED_METADATA_FIELDS.len();
                if stored_meta {
                    self.attributes(at, &["name", "type", "default", "doc"])?;
                } else {
                    // INNER_STRICT_ATTRIBUTES
                    self.attributes(at, &["name", "type", "default"])?;
                }
                // INNER_FORM_END
                let name_id = self.required(at, "name")?;
                let name = self.name(name_id, false)?;
                // INNER_FORM_BEGIN exact root prefix; never name-derived type fill.
                if stored_meta {
                    let expected = STORED_METADATA_FIELDS[field_ordinal].as_bytes();
                    self.meter
                        .charge(name.len() + expected.len() + 1, self.at(name_id))?;
                    if &self.names[name.start..name.end] != expected {
                        return Err(self.invalid(name_id, "stored metadata prefix name/order"));
                    }
                } else if out == 0 && self.inner_form.is_some() {
                    self.meter.charge(8, self.at(name_id))?;
                    if self.names[name.start..name.end].starts_with(b"_hoodie_") {
                        return Err(self.unsupported(
                            name_id,
                            "reserved field outside stored metadata prefix",
                        ));
                    }
                }
                // INNER_FORM_END
                let mut prior = self.nodes[out].child;
                while let Some(p) = prior {
                    let old = self.nodes[p]
                        .field_name
                        .ok_or_else(|| self.invalid(at, "field invariant"))?;
                    self.meter.charge(1 + name.len(), self.at(name_id))?;
                    if self.names[old.start..old.end] == self.names[name.start..name.end] {
                        return Err(self.invalid(name_id, "duplicate field name"));
                    }
                    let next = self.nodes[p].next;
                    prior = (next < self.nodes.len()).then_some(next);
                }
                let type_id = self.required(at, "type")?;
                let child = self.schema(type_id, depth + 1, repeated, ns, Some(name))?;
                // INNER_FORM_BEGIN only nullable String and empty optional doc.
                if stored_meta {
                    self.meter.charge(1, self.at(type_id))?;
                    if self.nodes[child].kind != PureNodeKind::String || !self.nodes[child].nullable
                    {
                        return Err(
                            self.unsupported(type_id, "nullable String stored metadata field")
                        );
                    }
                    if let Some(doc) = self.field(at, "doc")? {
                        if !self.is(doc, "")? {
                            return Err(self.unsupported(doc, "empty stored metadata field doc"));
                        }
                    }
                }
                // INNER_FORM_END
                if self.nodes[out].child.is_none() {
                    self.nodes[out].child = Some(child);
                }
                if let Some(default) = self.field(at, "default")? {
                    if self.index.node(default).kind != Kind::Null {
                        return Err(self.unsupported(default, "non-null field default"));
                    }
                    if !self.nodes[child].nullable {
                        return Err(self.invalid(default, "null default for nonnullable field"));
                    }
                }
                at = self.index.node(at).next;
                // INNER_FORM_BEGIN field position, not aggregate nested fields.
                field_ordinal += 1;
                // INNER_FORM_END
            }
            // INNER_FORM_BEGIN complete fixed prefix is required in full mode.
            if out == 0
                && self.inner_form == Some(InnerSchemaForm::FullStoredMetadata)
                && field_ordinal < STORED_METADATA_FIELDS.len()
            {
                return Err(self.invalid(fields, "complete stored metadata prefix"));
            }
            // INNER_FORM_END
            self.nodes[out].next = self.nodes.len();
            Ok(out)
        } else {
            if repeated {
                return Err(self.unsupported(id, "nested repeated ancestor"));
            }
            let item_key = if array { "items" } else { "values" };
            self.attributes(id, &["type", item_key])?;
            let out = self.push(
                if array {
                    PureNodeKind::Array
                } else {
                    PureNodeKind::Map
                },
                nullable,
                field_name,
                id,
            )?;
            let item = self.required(id, item_key)?;
            let child = self.schema(item, depth + 1, true, namespace, None)?;
            self.nodes[out].child = Some(child);
            self.nodes[out].next = self.nodes.len();
            Ok(out)
        }
    }
}

/// Decode the outer declaration and admit its complete strict schema before
/// producing any arena. Non-null defaults, aliases/order/doc/unknown attributes,
/// named references/recursion, general unions/logical types and nested repeated
/// ancestors refuse. Missing defaults are allowed; nullable fields accept only
/// explicit null defaults. No default/evolution or metadata-field normalization.
pub fn inspect<E>(
    outer: Text<'_>,
    limits: &Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<OwnedSchema, Error<E>> {
    let mut meter = Meter {
        check: checkpoint,
        used: 0,
        cap: limits.work_steps,
    };
    meter.live()?;
    let quote = storage_quote(outer, limits).map_err(Error::Quote)?;
    let n = outer.decoded_len();
    meter.charge(outer.encoded().len() + n + 1, 0)?;
    let mut decoded = reserve(n)?;
    decoded.resize(n, 0);
    outer
        .copy_into(&mut decoded, &mut meter.check)
        .map_err(json_error)?;
    inspect_decoded(&decoded, outer.encoded().len(), quote, limits, meter, None)
}

/// Inspect ORIGINAL borrowed inner Avro JSON. Form is mandatory and no source
/// bytes are copied, re-quoted or replaced with a latest user schema. Offsets
/// name these exact bytes. Full mode preserves all five metadata fields, and
/// permits empty doc only on that fixed root prefix; UserFields remains strict.
/// The caller must pay inner_storage_quote from its actual original account
/// BEFORE calling. This creates only owned declaration arenas, never physical
/// schema, checked records, source/Complete tokens or original payment authority.
pub fn inspect_inner<E>(
    inner: &[u8],
    form: InnerSchemaForm,
    limits: &Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<OwnedSchema, Error<E>> {
    let mut meter = Meter {
        check: checkpoint,
        used: 0,
        cap: limits.work_steps,
    };
    meter.live()?;
    let quote = inner_storage_quote(inner.len(), limits).map_err(Error::Quote)?;
    meter.charge(inner.len() + 1, 0)?;
    inspect_decoded(inner, 0, quote, limits, meter, Some(form))
}

fn inspect_decoded<E, F: FnMut() -> Result<(), E>>(
    decoded: &[u8],
    outer_encoded_bytes: usize,
    quote: StorageQuote,
    limits: &Limits,
    mut meter: Meter<F>,
    inner_form: Option<InnerSchemaForm>,
) -> Result<OwnedSchema, Error<E>> {
    let n = decoded.len();
    let jl = json_limits(limits, limits.work_steps - meter.used);
    let index = json::index(decoded, &jl, &mut meter.check).map_err(json_error)?;
    meter.charge(index.stats.work_steps, 0)?;
    meter.charge(1, 0)?;
    let nodes = reserve(n.min(limits.nodes))?;
    meter.charge(1, 0)?;
    let names = reserve(limits.name_bytes)?;
    meter.charge(1, 0)?;
    let definitions = reserve(n.min(limits.nodes))?;
    meter.charge(n + 1, 0)?;
    let mut scratch = reserve(n)?;
    scratch.resize(n, 0);
    let mut walk = Walk {
        index: &index,
        limits: *limits,
        meter,
        scratch,
        nodes,
        names,
        definitions,
        fields: 0,
        inner_form,
    };
    let root = walk.schema(0, 0, false, Name::default(), None)?;
    if root != 0 || walk.nodes[0].kind != PureNodeKind::Record || walk.nodes[0].nullable {
        return Err(walk.unsupported(0, "required record root"));
    }
    walk.meter.live()?;
    let stats = Stats {
        outer_encoded_bytes,
        decoded_bytes: n,
        json_nodes: index.stats.nodes,
        nodes: walk.nodes.len(),
        fields: walk.fields,
        names_bytes: walk.names.len(),
        work_steps: walk.meter.used,
    };
    Ok(OwnedSchema {
        nodes: walk.nodes,
        names: walk.names,
        definitions: walk.definitions,
        stats,
        quote,
    })
}

#[cfg(test)]
#[path = "cow_schema_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "cow_schema_inner_tests.rs"]
mod inner_tests;
