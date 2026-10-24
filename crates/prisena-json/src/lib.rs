//! Complete JSON syntax admission before a semantic parser allocates its tree.
//!
//! Extracted from the Avro leaf's lexical/string/duplicate-key preflight and
//! strengthened to validate the entire grammar. This module retains no Values,
//! schemas, source authority or format semantics. Successful syntax admission
//! does not admit a later parser's schema/default expansion or numeric range.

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

struct Parser<'a, F> {
    bytes: &'a [u8],
    at: usize,
    limits: &'a JsonLimits,
    checkpoint: F,
    rejected_keys: &'a [&'a str],
    checkpoint_at: usize,
    stats: JsonStats,
}

#[derive(Clone, Copy)]
struct StringToken {
    quote: usize,
    decoded_bytes: usize,
}

impl<E, F: FnMut() -> Result<(), E>> Parser<'_, F> {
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
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => self.string(true, None).map(|_| ()),
            Some(b't') => self.literal(b"true"),
            Some(b'f') => self.literal(b"false"),
            Some(b'n') => self.literal(b"null"),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => Err(self.syntax(JsonSyntax::UnexpectedToken)),
            None => Err(self.syntax(JsonSyntax::UnexpectedEnd)),
        }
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
mod tests;
