//! Complete JSON syntax admission with shared bounded source-range indexing.
//! Existing preflight paths retain their key storage, work and error behavior;
//! measure/index share this grammar and select allocation-free source rescans.
use std::cmp::Ordering;
use std::fmt;

/// The parser's bounded recursive stack, independent of caller policy.
pub const MAX_DEPTH: usize = 128;
/// Successful scanning/comparison loops check the caller at least this often.
pub const CHECKPOINT_WORK_STEPS: usize = 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JsonLimits {
    pub max_input_bytes: usize,
    /// Container nesting; a scalar root has depth zero.
    pub max_depth: usize,
    /// Containers, scalar values, and object keys each count as one node.
    pub max_nodes: usize,
    /// Original encoded bytes between quotes, including escape spellings.
    pub max_string_bytes: usize,
    /// Encoded bytes of all strings, including keys. Decoded UTF-8 is no larger.
    pub max_total_string_bytes: usize,
    /// Members of one object or elements of one array.
    pub max_container_items: usize,
    pub max_total_container_items: usize,
    /// Complete number lexeme, including sign, decimal point and exponent.
    pub max_number_bytes: usize,
    /// Scanned/decoded/compared bytes and admitted key-index movement slots.
    pub max_work_steps: usize,
}

impl Default for JsonLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 8 * 1024 * 1024,
            max_depth: 96,
            max_nodes: 65_536,
            max_string_bytes: 65_536,
            max_total_string_bytes: 8 * 1024 * 1024,
            max_container_items: 65_536,
            max_total_container_items: 65_536,
            max_number_bytes: 128,
            max_work_steps: 64 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct JsonStats {
    pub input_bytes: usize,
    pub nodes: usize,
    pub depth: usize,
    pub strings: usize,
    pub string_source_bytes: usize,
    pub string_decoded_bytes: usize,
    pub container_items: usize,
    pub max_container_items: usize,
    pub number_bytes: usize,
    pub max_number_bytes: usize,
    pub work_steps: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JsonLimit {
    InputBytes,
    Depth,
    Nodes,
    StringBytes,
    TotalStringBytes,
    ContainerItems,
    TotalContainerItems,
    NumberBytes,
    WorkSteps,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JsonSyntax {
    UnexpectedEnd,
    UnexpectedToken,
    ExpectedColon,
    ExpectedCommaOrEnd,
    TrailingInput,
    InvalidString,
    InvalidEscape,
    InvalidUnicode,
    InvalidNumber,
    DuplicateKey,
}

/// Parser-generated errors contain offsets and fixed classifications, never input excerpts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum JsonError<E> {
    Limit {
        axis: JsonLimit,
        offset: usize,
    },
    Syntax {
        kind: JsonSyntax,
        offset: usize,
    },
    /// A caller-rejected decoded key; independent of JSON syntax validity.
    KeyRejected {
        offset: usize,
    },
    UnsupportedDepthLimit {
        limit: usize,
    },
    Allocation {
        offset: usize,
    },
    OutputTooSmall {
        offset: usize,
        required: usize,
    },
    Interrupted(E),
}

impl<E: fmt::Display> fmt::Display for JsonError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Limit { axis, offset } => {
                write!(f, "JSON {axis:?} budget exceeded at byte {offset}")
            }
            Self::Syntax {
                kind: JsonSyntax::DuplicateKey,
                offset,
            } => {
                write!(f, "JSON repeats an object key at byte {offset}")
            }
            Self::Syntax { kind, offset } => write!(f, "Invalid JSON {kind:?} at byte {offset}"),
            Self::KeyRejected { offset } => {
                write!(
                    f,
                    "JSON object key rejected by caller policy at byte {offset}"
                )
            }
            Self::UnsupportedDepthLimit { limit } => {
                write!(
                    f,
                    "JSON depth limit {limit} exceeds the supported maximum {MAX_DEPTH}"
                )
            }
            Self::Allocation { offset } => {
                write!(f, "Cannot reserve bounded JSON keys at byte {offset}")
            }
            Self::OutputTooSmall { offset, required } => write!(
                f,
                "JSON decoded output requires {required} bytes at original byte {offset}"
            ),
            Self::Interrupted(error) => write!(f, "JSON preflight interrupted: {error}"),
        }
    }
}

impl<E: fmt::Debug + fmt::Display> std::error::Error for JsonError<E> {}

/// Admit exactly one complete JSON value, with surrounding JSON whitespace.
///
/// All counters are aggregate over this invocation. Zero limits are meaningful:
/// depth zero permits scalar roots; zero string bytes permits empty strings.
/// Object keys are unescaped only after their complete string/node/item budgets
/// pass, then compared with bounded work. No string values are allocated.
/// Checkpoints also surround key allocation/movement and run on entry/exit;
/// their original error is returned as `Interrupted(E)`. Deadlines remain caller
/// owned and cooperative. Input numbers need not fit serde_json's number types.
pub fn preflight<E>(
    bytes: &[u8],
    limits: &JsonLimits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<JsonStats, JsonError<E>> {
    preflight_with_rejected_keys(bytes, limits, &[], checkpoint)
}

/// Admit one JSON value while refusing any decoded object key in a caller list.
///
/// The borrowed list conveys no format semantics. Existing key decoding is
/// reused; each list iteration is charged before the existing metered string
/// comparison, even for empty or duplicate list entries. The work ceiling and
/// checkpoints therefore bound the list traversal too. No callback, additional
/// decode, key copy, retained owner or heap allocation is introduced.
/// `KeyRejected` contains only the original opening-quote offset. It is not a
/// syntax error: a later grammar defect may remain unexamined. Earlier limits
/// and checkpoint failures retain their original classifications and causes.
/// An empty list preserves `preflight` counters and checkpoint scheduling.
pub fn preflight_with_rejected_keys<E>(
    bytes: &[u8],
    limits: &JsonLimits,
    rejected_keys: &[&str],
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<JsonStats, JsonError<E>> {
    let mut parser = Parser {
        bytes,
        at: 0,
        limits,
        checkpoint,
        rejected_keys,
        source_rescans: false,
        output: None,
        checkpoint_at: 0,
        stats: JsonStats {
            input_bytes: bytes.len(),
            ..JsonStats::default()
        },
    };
    parser.check()?;
    if limits.max_depth > MAX_DEPTH {
        return Err(JsonError::UnsupportedDepthLimit {
            limit: limits.max_depth,
        });
    }
    if bytes.len() > limits.max_input_bytes {
        return Err(parser.limit(JsonLimit::InputBytes));
    }
    parser.value(0)?;
    parser.whitespace()?;
    if parser.at != bytes.len() {
        return Err(parser.syntax(JsonSyntax::TrailingInput));
    }
    parser.check()?;
    Ok(parser.stats)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Object,
    Array,
    Key,
    String,
    Number,
    Null,
    Bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Node {
    pub start: usize,
    pub end: usize,
    pub next: usize,
    pub kind: Kind,
    pub decoded_bytes: usize,
}
#[derive(Debug, Eq, PartialEq)]
pub struct Index<'a> {
    bytes: &'a [u8],
    nodes: Vec<Node>,
    pub stats: JsonStats,
}
impl<'a> Index<'a> {
    pub fn bytes(&self) -> &'a [u8] {
        self.bytes
    }
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }
    pub fn node(&self, id: usize) -> Node {
        self.nodes[id]
    }
    pub fn text(&self, id: usize) -> Option<Text<'a>> {
        let n = *self.nodes.get(id)?;
        matches!(n.kind, Kind::String | Kind::Key).then_some(Text {
            bytes: self.bytes,
            start: n.start,
            end: n.end,
            decoded_bytes: n.decoded_bytes,
        })
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Text<'a> {
    bytes: &'a [u8],
    start: usize,
    end: usize,
    decoded_bytes: usize,
}
impl<'a> Text<'a> {
    pub fn range(&self) -> std::ops::Range<usize> {
        self.start..self.end
    }
    pub fn decoded_len(&self) -> usize {
        self.decoded_bytes
    }
    pub fn encoded(&self) -> &'a [u8] {
        &self.bytes[self.start..self.end]
    }
    /// Walk validated scalars without allocating. Caller work is charged before
    /// each original encoded byte and original interruption is preserved.
    pub fn copy_into<E>(
        &self,
        out: &mut [u8],
        mut check: impl FnMut() -> Result<(), E>,
    ) -> Result<usize, JsonError<E>> {
        if out.len() < self.decoded_bytes {
            return Err(JsonError::OutputTooSmall {
                offset: self.start,
                required: self.decoded_bytes,
            });
        }
        let limits = JsonLimits {
            max_work_steps: self.end - self.start,
            ..JsonLimits::default()
        };
        let mut p = Parser::new(self.bytes, &limits, &mut check, None);
        p.at = self.start + 1;
        let mut used = 0;
        p.check()?;
        while p.at < self.end - 1 {
            let c = p.character()?;
            let mut utf8 = [0; 4];
            let b = c.encode_utf8(&mut utf8).as_bytes();
            out[used..used + b.len()].copy_from_slice(b);
            used += b.len();
        }
        p.check()?;
        Ok(used)
    }
}
/// Allocation-free complete validation; duplicate decoded keys are compared by
/// metered rescans of already validated object prefixes. No string is retained.
pub fn measure<E>(
    bytes: &[u8],
    limits: &JsonLimits,
    mut checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<JsonStats, JsonError<E>> {
    parse(bytes, limits, &mut checkpoint, None)
}
/// Allocation-free prior upper bound for this neutral index family. Caller
/// source, error/checkpoint storage, allocator overhead and RSS are separate.
/// This API retains the generic leaf's caller-selected limits; Hudi's public
/// projection additionally validates its fixed narrow-only profile.
pub fn index_storage_quote<E>(
    source_bytes: usize,
    limits: &JsonLimits,
) -> Result<usize, JsonError<E>> {
    if limits.max_depth > MAX_DEPTH {
        return Err(JsonError::UnsupportedDepthLimit {
            limit: limits.max_depth,
        });
    }
    if source_bytes > limits.max_input_bytes {
        return Err(JsonError::Limit {
            axis: JsonLimit::InputBytes,
            offset: 0,
        });
    }
    std::alloc::Layout::array::<Node>(source_bytes.min(limits.max_nodes))
        .map(|l| l.size())
        .map_err(|_| JsonError::Allocation { offset: 0 })
}
/// Validate without allocation, then reserve exactly the measured node family
/// once. The second pass uses the same immutable original bytes and grammar.
pub fn index<'a, E>(
    bytes: &'a [u8],
    limits: &JsonLimits,
    mut checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<Index<'a>, JsonError<E>> {
    let quote = index_storage_quote::<E>(bytes.len(), limits)?;
    let stats = measure(bytes, limits, &mut checkpoint)?;
    let total_work = stats
        .work_steps
        .checked_mul(2)
        .filter(|n| *n <= limits.max_work_steps)
        .ok_or(JsonError::Limit {
            axis: JsonLimit::WorkSteps,
            offset: 0,
        })?;
    checkpoint().map_err(JsonError::Interrupted)?;
    let mut nodes = Vec::new();
    nodes
        .try_reserve_exact(stats.nodes)
        .map_err(|_| JsonError::Allocation { offset: 0 })?;
    let built = parse(bytes, limits, &mut checkpoint, Some(&mut nodes))?;
    debug_assert_eq!(built, stats);
    debug_assert!(nodes.capacity() * std::mem::size_of::<Node>() <= quote);
    Ok(Index {
        bytes,
        nodes,
        stats: JsonStats {
            work_steps: total_work,
            ..stats
        },
    })
}
fn parse<E>(
    bytes: &[u8],
    limits: &JsonLimits,
    checkpoint: &mut impl FnMut() -> Result<(), E>,
    output: Option<&mut Vec<Node>>,
) -> Result<JsonStats, JsonError<E>> {
    let mut parser = Parser::new(bytes, limits, checkpoint, output);
    parser.check()?;
    if limits.max_depth > MAX_DEPTH {
        return Err(JsonError::UnsupportedDepthLimit {
            limit: limits.max_depth,
        });
    }
    if bytes.len() > limits.max_input_bytes {
        return Err(parser.limit(JsonLimit::InputBytes));
    }
    parser.value(0)?;
    parser.whitespace()?;
    if parser.at != bytes.len() {
        return Err(parser.syntax(JsonSyntax::TrailingInput));
    }
    parser.check()?;
    Ok(parser.stats)
}
struct Parser<'a, 'b, F> {
    bytes: &'a [u8],
    at: usize,
    limits: &'a JsonLimits,
    checkpoint: F,
    checkpoint_at: usize,
    stats: JsonStats,
    output: Option<&'b mut Vec<Node>>,
    rejected_keys: &'a [&'a str],
    source_rescans: bool,
}
#[derive(Clone, Copy)]
struct StringToken {
    quote: usize,
    decoded_bytes: usize,
}
impl<E, F: FnMut() -> Result<(), E>> Parser<'_, '_, F> {
    fn new<'a, 'b>(
        bytes: &'a [u8],
        limits: &'a JsonLimits,
        checkpoint: F,
        output: Option<&'b mut Vec<Node>>,
    ) -> Parser<'a, 'b, F> {
        Parser {
            bytes,
            at: 0,
            limits,
            checkpoint,
            checkpoint_at: 0,
            stats: JsonStats {
                input_bytes: bytes.len(),
                ..JsonStats::default()
            },
            output,
            rejected_keys: &[],
            source_rescans: true,
        }
    }
    fn record(
        &mut self,
        start: usize,
        kind: Kind,
        decoded_bytes: usize,
    ) -> Result<usize, JsonError<E>> {
        let id = self.stats.nodes - 1;
        if let Some(nodes) = self.output.as_mut() {
            if nodes.len() == nodes.capacity() {
                return Err(JsonError::Allocation { offset: self.at });
            }
            nodes.push(Node {
                start,
                end: self.at,
                next: id + 1,
                kind,
                decoded_bytes,
            });
        }
        Ok(id)
    }
    fn finish(&mut self, id: usize, decoded_bytes: usize) {
        if let Some(nodes) = self.output.as_mut() {
            nodes[id].end = self.at;
            nodes[id].next = self.stats.nodes;
            nodes[id].decoded_bytes = decoded_bytes;
        }
    }
    fn limit(&self, axis: JsonLimit) -> JsonError<E> {
        JsonError::Limit {
            axis,
            offset: self.at,
        }
    }
    fn syntax(&self, kind: JsonSyntax) -> JsonError<E> {
        JsonError::Syntax {
            kind,
            offset: self.at,
        }
    }
    fn check(&mut self) -> Result<(), JsonError<E>> {
        (self.checkpoint)().map_err(JsonError::Interrupted)?;
        self.checkpoint_at = self.stats.work_steps;
        Ok(())
    }
    fn work(&mut self, amount: usize) -> Result<(), JsonError<E>> {
        self.stats.work_steps = self
            .stats
            .work_steps
            .checked_add(amount)
            .filter(|next| *next <= self.limits.max_work_steps)
            .ok_or_else(|| self.limit(JsonLimit::WorkSteps))?;
        if self.stats.work_steps - self.checkpoint_at >= CHECKPOINT_WORK_STEPS {
            self.check()?;
        }
        Ok(())
    }
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }
    fn take(&mut self) -> Result<u8, JsonError<E>> {
        let byte = self
            .peek()
            .ok_or_else(|| self.syntax(JsonSyntax::UnexpectedEnd))?;
        self.work(1)?;
        self.at += 1;
        Ok(byte)
    }
    fn whitespace(&mut self) -> Result<(), JsonError<E>> {
        while matches!(self.peek(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.take()?;
        }
        Ok(())
    }
    fn node(&mut self) -> Result<(), JsonError<E>> {
        self.stats.nodes = self
            .stats
            .nodes
            .checked_add(1)
            .filter(|next| *next <= self.limits.max_nodes)
            .ok_or_else(|| self.limit(JsonLimit::Nodes))?;
        Ok(())
    }
    fn item(&mut self, local: &mut usize) -> Result<(), JsonError<E>> {
        *local = local
            .checked_add(1)
            .filter(|next| *next <= self.limits.max_container_items)
            .ok_or_else(|| self.limit(JsonLimit::ContainerItems))?;
        self.stats.container_items = self
            .stats
            .container_items
            .checked_add(1)
            .filter(|next| *next <= self.limits.max_total_container_items)
            .ok_or_else(|| self.limit(JsonLimit::TotalContainerItems))?;
        self.stats.max_container_items = self.stats.max_container_items.max(*local);
        Ok(())
    }
    fn value(&mut self, depth: usize) -> Result<(), JsonError<E>> {
        self.whitespace()?;
        self.node()?;
        let start = self.at;
        let kind = match self.peek() {
            Some(b'{') => Kind::Object,
            Some(b'[') => Kind::Array,
            Some(b'"') => Kind::String,
            Some(b'n') => Kind::Null,
            Some(b't' | b'f') => Kind::Bool,
            _ => Kind::Number,
        };
        let id = self.record(start, kind, 0)?;
        let decoded = match self.peek() {
            Some(b'{') => {
                self.object(depth)?;
                0
            }
            Some(b'[') => {
                self.array(depth)?;
                0
            }
            Some(b'"') => self.string(true, None)?.decoded_bytes,
            Some(b't') => {
                self.literal(b"true")?;
                0
            }
            Some(b'f') => {
                self.literal(b"false")?;
                0
            }
            Some(b'n') => {
                self.literal(b"null")?;
                0
            }
            Some(b'-' | b'0'..=b'9') => {
                self.number()?;
                0
            }
            Some(_) => return Err(self.syntax(JsonSyntax::UnexpectedToken)),
            None => return Err(self.syntax(JsonSyntax::UnexpectedEnd)),
        };
        self.finish(id, decoded);
        Ok(())
    }
    fn container_depth(&mut self, parent: usize) -> Result<usize, JsonError<E>> {
        let depth = parent + 1;
        if depth > self.limits.max_depth {
            return Err(self.limit(JsonLimit::Depth));
        }
        self.stats.depth = self.stats.depth.max(depth);
        Ok(depth)
    }
    fn object(&mut self, parent: usize) -> Result<(), JsonError<E>> {
        let depth = self.container_depth(parent)?;
        self.take()?;
        let object_start = self.at;
        self.whitespace()?;
        let mut items = 0;
        let mut keys: Vec<String> = Vec::new();
        if self.peek() == Some(b'}') {
            self.take()?;
            return Ok(());
        }
        loop {
            self.item(&mut items)?;
            self.node()?;
            if self.peek() != Some(b'"') {
                return Err(self.syntax(JsonSyntax::UnexpectedToken));
            }
            let token = self.string(true, None)?;
            if self.source_rescans {
                let id = self.record(token.quote, Kind::Key, token.decoded_bytes)?;
                self.finish(id, token.decoded_bytes);
                self.duplicate_key(object_start, token.quote)?;
            } else {
                let key = self.key(token)?;
                let rejected_keys = self.rejected_keys;
                for rejected in rejected_keys {
                    // Prepay list traversal, including empty/duplicate entries.
                    self.work(1)?;
                    if self.compare(&key, rejected)? == Ordering::Equal {
                        return Err(JsonError::KeyRejected {
                            offset: token.quote,
                        });
                    }
                }
                self.insert_key(&mut keys, key)?;
            }
            self.whitespace()?;
            if self.take()? != b':' {
                return Err(self.syntax(JsonSyntax::ExpectedColon));
            }
            self.value(depth)?;
            self.whitespace()?;
            match self.take()? {
                b'}' => return Ok(()),
                b',' => self.whitespace()?,
                _ => return Err(self.syntax(JsonSyntax::ExpectedCommaOrEnd)),
            }
        }
    }
    fn array(&mut self, parent: usize) -> Result<(), JsonError<E>> {
        let depth = self.container_depth(parent)?;
        self.take()?;
        self.whitespace()?;
        let mut items = 0;
        if self.peek() == Some(b']') {
            self.take()?;
            return Ok(());
        }
        loop {
            self.item(&mut items)?;
            self.value(depth)?;
            self.whitespace()?;
            match self.take()? {
                b']' => return Ok(()),
                b',' => {}
                _ => return Err(self.syntax(JsonSyntax::ExpectedCommaOrEnd)),
            }
        }
    }
    fn literal(&mut self, value: &[u8]) -> Result<(), JsonError<E>> {
        for byte in value {
            if self.take()? != *byte {
                return Err(self.syntax(JsonSyntax::UnexpectedToken));
            }
        }
        Ok(())
    }
    fn number_byte(&mut self, start: usize) -> Result<(), JsonError<E>> {
        if self.at - start >= self.limits.max_number_bytes {
            return Err(self.limit(JsonLimit::NumberBytes));
        }
        self.take()?;
        self.stats.number_bytes = self
            .stats
            .number_bytes
            .checked_add(1)
            .ok_or_else(|| self.limit(JsonLimit::NumberBytes))?;
        Ok(())
    }
    fn digits(&mut self, start: usize) -> Result<(), JsonError<E>> {
        let first = self.at;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.number_byte(start)?;
        }
        if first == self.at {
            return Err(self.syntax(JsonSyntax::InvalidNumber));
        }
        Ok(())
    }
    fn number(&mut self) -> Result<(), JsonError<E>> {
        let start = self.at;
        if self.peek() == Some(b'-') {
            self.number_byte(start)?;
        }
        match self.peek() {
            Some(b'0') => {
                self.number_byte(start)?;
                if self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                    return Err(self.syntax(JsonSyntax::InvalidNumber));
                }
            }
            Some(b'1'..=b'9') => self.digits(start)?,
            _ => return Err(self.syntax(JsonSyntax::InvalidNumber)),
        }
        if self.peek() == Some(b'.') {
            self.number_byte(start)?;
            self.digits(start)?;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.number_byte(start)?;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.number_byte(start)?;
            }
            self.digits(start)?;
        }
        self.stats.max_number_bytes = self.stats.max_number_bytes.max(self.at - start);
        Ok(())
    }
    fn hex_quad(&mut self) -> Result<u32, JsonError<E>> {
        let mut value = 0;
        for _ in 0..4 {
            let byte = self.take()?;
            let digit = match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                b'A'..=b'F' => byte - b'A' + 10,
                _ => return Err(self.syntax(JsonSyntax::InvalidUnicode)),
            };
            value = value * 16 + u32::from(digit);
        }
        Ok(value)
    }
    fn character(&mut self) -> Result<char, JsonError<E>> {
        let start = self.at;
        let first = self.take()?;
        if first == b'\\' {
            return match self.take()? {
                b'"' => Ok('"'),
                b'\\' => Ok('\\'),
                b'/' => Ok('/'),
                b'b' => Ok('\u{0008}'),
                b'f' => Ok('\u{000c}'),
                b'n' => Ok('\n'),
                b'r' => Ok('\r'),
                b't' => Ok('\t'),
                b'u' => {
                    let high = self.hex_quad()?;
                    let value = if (0xd800..=0xdbff).contains(&high) {
                        if self.take()? != b'\\' || self.take()? != b'u' {
                            return Err(self.syntax(JsonSyntax::InvalidUnicode));
                        }
                        let low = self.hex_quad()?;
                        if !(0xdc00..=0xdfff).contains(&low) {
                            return Err(self.syntax(JsonSyntax::InvalidUnicode));
                        }
                        0x10000 + ((high - 0xd800) << 10) + low - 0xdc00
                    } else {
                        high
                    };
                    char::from_u32(value).ok_or_else(|| self.syntax(JsonSyntax::InvalidUnicode))
                }
                _ => Err(self.syntax(JsonSyntax::InvalidEscape)),
            };
        }
        if first < 0x20 {
            return Err(self.syntax(JsonSyntax::InvalidString));
        }
        if first.is_ascii() {
            return Ok(char::from(first));
        }
        let size = match first {
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => return Err(self.syntax(JsonSyntax::InvalidUnicode)),
        };
        for _ in 1..size {
            self.take()?;
        }
        std::str::from_utf8(&self.bytes[start..self.at])
            .ok()
            .and_then(|text| text.chars().next())
            .ok_or_else(|| self.syntax(JsonSyntax::InvalidUnicode))
    }
    fn string(
        &mut self,
        account: bool,
        mut output: Option<&mut String>,
    ) -> Result<StringToken, JsonError<E>> {
        let quote = self.at;
        if self.take()? != b'"' {
            return Err(self.syntax(JsonSyntax::InvalidString));
        }
        let start = self.at;
        let mut decoded_bytes = 0usize;
        while self.peek() != Some(b'"') {
            let before = self.at;
            let character = self.character()?;
            let raw = self.at - before;
            decoded_bytes = decoded_bytes
                .checked_add(character.len_utf8())
                .ok_or_else(|| self.limit(JsonLimit::StringBytes))?;
            if account {
                if self.at - start > self.limits.max_string_bytes {
                    return Err(self.limit(JsonLimit::StringBytes));
                }
                self.stats.string_source_bytes = self
                    .stats
                    .string_source_bytes
                    .checked_add(raw)
                    .filter(|next| *next <= self.limits.max_total_string_bytes)
                    .ok_or_else(|| self.limit(JsonLimit::TotalStringBytes))?;
                self.stats.string_decoded_bytes = self
                    .stats
                    .string_decoded_bytes
                    .checked_add(character.len_utf8())
                    .ok_or_else(|| self.limit(JsonLimit::TotalStringBytes))?;
            }
            if let Some(output) = output.as_mut() {
                // The immutable first pass admitted exactly this decoded size.
                if output.len() + character.len_utf8() > output.capacity() {
                    return Err(JsonError::Allocation { offset: self.at });
                }
                output.push(character);
            }
        }
        self.take()?;
        if account {
            self.stats.strings = self
                .stats
                .strings
                .checked_add(1)
                .ok_or_else(|| self.limit(JsonLimit::Nodes))?;
        }
        Ok(StringToken {
            quote,
            decoded_bytes,
        })
    }
    // Only skips prefixes already validated by this exact parser; not an
    // independent syntax parser. All reads/rescans enter the same work meter.
    fn scan_byte(&mut self, p: &mut usize) -> Result<u8, JsonError<E>> {
        self.work(1)?;
        let b = self.bytes[*p];
        *p += 1;
        Ok(b)
    }
    fn scan_ws(&mut self, p: &mut usize) -> Result<(), JsonError<E>> {
        while matches!(self.bytes.get(*p), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.scan_byte(p)?;
        }
        Ok(())
    }
    fn scan_string(&mut self, p: &mut usize) -> Result<(), JsonError<E>> {
        self.scan_byte(p)?;
        loop {
            match self.scan_byte(p)? {
                b'"' => break,
                b'\\' => {
                    self.scan_byte(p)?;
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn same_key(&mut self, left: usize, right: usize) -> Result<bool, JsonError<E>> {
        let save = self.at;
        let mut l = left + 1;
        let mut r = right + 1;
        let result = (|| loop {
            self.work(1)?;
            let le = self.bytes[l] == b'"';
            let re = self.bytes[r] == b'"';
            if le || re {
                return Ok(le && re);
            }
            self.at = l;
            let a = self.character()?;
            l = self.at;
            self.at = r;
            let b = self.character()?;
            r = self.at;
            if a != b {
                return Ok(false);
            }
        })();
        self.at = save;
        result
    }
    fn duplicate_key(&mut self, start: usize, current: usize) -> Result<(), JsonError<E>> {
        let mut p = start;
        loop {
            self.scan_ws(&mut p)?;
            if p >= current {
                return Ok(());
            }
            if self.same_key(p, current)? {
                return Err(JsonError::Syntax {
                    kind: JsonSyntax::DuplicateKey,
                    offset: current,
                });
            }
            self.scan_string(&mut p)?;
            self.scan_ws(&mut p)?;
            self.scan_byte(&mut p)?;
            let mut depth = 0;
            loop {
                match self.bytes[p] {
                    b'"' => self.scan_string(&mut p)?,
                    b'{' | b'[' => {
                        depth += 1;
                        self.scan_byte(&mut p)?;
                    }
                    b'}' | b']' if depth > 0 => {
                        depth -= 1;
                        self.scan_byte(&mut p)?;
                    }
                    b',' if depth == 0 => {
                        self.scan_byte(&mut p)?;
                        break;
                    }
                    _ => {
                        self.scan_byte(&mut p)?;
                    }
                }
            }
        }
    }
    fn key(&mut self, token: StringToken) -> Result<String, JsonError<E>> {
        self.check()?;
        // Admit the entire immutable-key decode before reserving its output.
        self.stats
            .work_steps
            .checked_add(self.at - token.quote)
            .filter(|next| *next <= self.limits.max_work_steps)
            .ok_or_else(|| self.limit(JsonLimit::WorkSteps))?;
        let mut key = String::new();
        key.try_reserve_exact(token.decoded_bytes)
            .map_err(|_| JsonError::Allocation { offset: self.at })?;
        let end = self.at;
        self.at = token.quote;
        self.string(false, Some(&mut key))?;
        self.at = end;
        self.check()?;
        Ok(key)
    }
    fn compare(&mut self, left: &str, right: &str) -> Result<Ordering, JsonError<E>> {
        for (left, right) in left.bytes().zip(right.bytes()) {
            self.work(1)?;
            match left.cmp(&right) {
                Ordering::Equal => {}
                result => return Ok(result),
            }
        }
        self.work(1)?;
        Ok(left.len().cmp(&right.len()))
    }
    fn insert_key(&mut self, keys: &mut Vec<String>, key: String) -> Result<(), JsonError<E>> {
        let (mut low, mut high) = (0, keys.len());
        while low < high {
            let middle = low + (high - low) / 2;
            match self.compare(&key, &keys[middle])? {
                Ordering::Equal => return Err(self.syntax(JsonSyntax::DuplicateKey)),
                Ordering::Less => high = middle,
                Ordering::Greater => low = middle + 1,
            }
        }
        if keys.len() == keys.capacity() {
            let capacity = keys
                .capacity()
                .max(1)
                .saturating_mul(2)
                .min(self.limits.max_container_items);
            // Account a conservative relocation slot for every existing key.
            self.work(keys.len())?;
            self.check()?;
            keys.try_reserve_exact(capacity - keys.len())
                .map_err(|_| JsonError::Allocation { offset: self.at })?;
        }
        self.work(keys.len() - low + 1)?;
        self.check()?;
        keys.insert(low, key);
        self.check()
    }
}

#[cfg(test)]
mod index_tests;
#[cfg(test)]
mod tests;
