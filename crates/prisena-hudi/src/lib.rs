//! Source-neutral Hudi properties, timeline/commit declarations and COW selection. This grants
//! no Hudi table, source, snapshot, row-reader or Query authority.

pub mod commit;
pub mod cow_schema;
pub mod cow_selection;
pub mod delete_v3;
pub mod log_framing;
pub mod merge_selection;
pub mod mor_parquet_declarations;
mod properties;
#[cfg(test)]
mod requested_layout;
pub mod timeline;

use std::convert::Infallible;
use std::fmt;
use std::mem::size_of;
use std::ops::Range;

pub const MAX_INPUT_BYTES: usize = 64 * 1024;
pub const MAX_OCCURRENCES: usize = 256;
pub const MAX_KEY_BYTES: usize = 512;
pub const MAX_VALUE_BYTES: usize = 8 * 1024;
pub const MAX_DECODED_BYTES: usize = 64 * 1024;
pub const MAX_WORK_STEPS: u64 = 2 * 1024 * 1024;

/// Limits count UTF-8 bytes after Latin-1/escape decoding. Duplicate
/// occurrences consume their complete allowance. Every ceiling may be
/// narrowed, including to zero, but cannot be raised.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PropertiesLimits {
    pub max_input_bytes: usize,
    pub max_occurrences: usize,
    pub max_key_bytes: usize,
    pub max_value_bytes: usize,
    pub max_decoded_bytes: usize,
    pub max_work_steps: u64,
}

impl Default for PropertiesLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: MAX_INPUT_BYTES,
            max_occurrences: MAX_OCCURRENCES,
            max_key_bytes: MAX_KEY_BYTES,
            max_value_bytes: MAX_VALUE_BYTES,
            max_decoded_bytes: MAX_DECODED_BYTES,
            max_work_steps: MAX_WORK_STEPS,
        }
    }
}

impl PropertiesLimits {
    fn valid(self) -> bool {
        self.max_input_bytes <= MAX_INPUT_BYTES
            && self.max_occurrences <= MAX_OCCURRENCES
            && self.max_key_bytes <= MAX_KEY_BYTES
            && self.max_value_bytes <= MAX_VALUE_BYTES
            && self.max_decoded_bytes <= MAX_DECODED_BYTES
            && self.max_work_steps <= MAX_WORK_STEPS
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LimitAxis {
    InputBytes,
    Occurrences,
    KeyBytes,
    ValueBytes,
    DecodedBytes,
    WorkSteps,
}

impl fmt::Display for LimitAxis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InputBytes => "input bytes",
            Self::Occurrences => "property occurrences",
            Self::KeyBytes => "decoded key bytes",
            Self::ValueBytes => "decoded value bytes",
            Self::DecodedBytes => "aggregate decoded bytes",
            Self::WorkSteps => "parser work steps",
        })
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum PropertiesError<E> {
    /// Preserves the original caller's cancellation/deadline/error value.
    Interrupted(E),
    InvalidLimits,
    Limit(LimitAxis),
    Allocation,
    /// Offset of the original source backslash, never a decoded offset.
    MalformedUnicode {
        offset: usize,
    },
    /// Java Strings can retain these UTF-16 values; this scalar-only parser
    /// explicitly refuses them rather than replacing or reinterpreting them.
    /// Both fields' Unicode-escape syntax is checked first for that occurrence.
    UnpairedSurrogate {
        offset: usize,
    },
}

impl<E: fmt::Display> fmt::Display for PropertiesError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(error) => write!(f, "Properties parsing interrupted: {error}"),
            Self::InvalidLimits => f.write_str("Properties limits exceed a fixed parser ceiling"),
            Self::Limit(axis) => write!(f, "Properties {axis} limit exceeded"),
            Self::Allocation => f.write_str("Properties bounded allocation failed"),
            Self::MalformedUnicode { offset } => {
                write!(
                    f,
                    "Malformed properties Unicode escape at source byte {offset}"
                )
            }
            Self::UnpairedSurrogate { offset } => {
                write!(
                    f,
                    "Unpaired properties UTF-16 surrogate at source byte {offset}"
                )
            }
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for PropertiesError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Interrupted(error) => Some(error),
            _ => None,
        }
    }
}

/// One occurrence in source order, including overwritten duplicates. Private
/// strings prevent callers from changing values or hiding spare capacity.
#[derive(Debug)]
pub struct PropertyOccurrence {
    key: String,
    value: String,
    source_range: Range<usize>,
}

impl PropertyOccurrence {
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    /// Original byte interval from the first physical line's leading white
    /// space through the final physical line's content. Intermediate line
    /// terminators/continuation markers are included; the final terminator is
    /// excluded. The caller retains the immutable original source separately.
    pub fn source_range(&self) -> Range<usize> {
        self.source_range.clone()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PropertiesStats {
    pub input_bytes: usize,
    pub occurrences: usize,
    pub decoded_bytes: usize,
    pub work_steps: u64,
}

/// Prior requested-Layout component for this parser's own storage. The two
/// Vecs each reserve once; every String reserves its measured UTF-8 length
/// once. No old/new buffer-growth overlap is included because growth is
/// forbidden. This is not allocator/RSS, Complete/C or caller-source funding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PropertiesStorageQuote {
    pub logical_scratch_bytes: usize,
    pub occurrence_slots_bytes: usize,
    pub decoded_strings_bytes: usize,
    pub inspection_shell_bytes: usize,
    pub peak_requested_bytes: usize,
}

/// Allocation-free validation and prior quote for a source length. Caller
/// source bytes, checkpoint/error values and allocator overhead are excluded.
/// Limits and source length are checked before the checked Layout arithmetic.
pub fn properties_storage_quote(
    input_bytes: usize,
    limits: &PropertiesLimits,
) -> Result<PropertiesStorageQuote, PropertiesError<Infallible>> {
    properties::storage_quote(input_bytes, limits)
}

/// Immutable decoded evidence. No raw source is cloned or retained here.
#[derive(Debug)]
pub struct PropertiesInspection {
    occurrences: Vec<PropertyOccurrence>,
    stats: PropertiesStats,
}

impl PropertiesInspection {
    pub fn occurrences(&self) -> &[PropertyOccurrence] {
        &self.occurrences
    }

    /// Java Properties overwrite an earlier decoded key with a later value.
    /// The bounded linear lookup keeps all source occurrences inspectable.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.occurrences
            .iter()
            .rev()
            .find(|occurrence| occurrence.key == key)
            .map(|occurrence| occurrence.value.as_str())
    }

    pub fn stats(&self) -> PropertiesStats {
        self.stats
    }

    /// Actual surviving Rust container/string capacities and this shell only.
    /// Excludes caller source, allocator overhead and all application accounts.
    pub fn retained_storage_bytes(&self) -> Option<usize> {
        self.occurrences
            .capacity()
            .checked_mul(size_of::<PropertyOccurrence>())?
            .checked_add(size_of::<Self>())?
            .checked_add(
                self.occurrences
                    .iter()
                    .try_fold(0_usize, |sum, occurrence| {
                        sum.checked_add(occurrence.key.capacity())?
                            .checked_add(occurrence.value.capacity())
                    })?,
            )
    }
}

/// Parse the Java `Properties.load(InputStream)` Latin-1 grammar, with one
/// explicit restriction: unpaired UTF-16 surrogates are refused. This validates
/// properties syntax only. Every source/scan/decode step is metered; checkpoint
/// runs before allocation, at most 256 work steps apart, and before success.
pub fn inspect_properties<E>(
    bytes: &[u8],
    limits: &PropertiesLimits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<PropertiesInspection, PropertiesError<E>> {
    properties::inspect(bytes, limits, checkpoint)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod commit_layout_tests;
#[cfg(test)]
mod commit_tests;

#[cfg(test)]
mod commit_fixture_sources;

#[cfg(test)]
mod cow_selection_fixture_sources;
#[cfg(test)]
mod cow_selection_layout_tests;
#[cfg(test)]
mod cow_selection_tests;
