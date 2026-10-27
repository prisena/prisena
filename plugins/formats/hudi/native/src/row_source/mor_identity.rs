//! Finite borrowed identity projection over caller-owned Arrow batches.
//!
//! PRIVATE UNAPPLIED SOURCE CANDIDATE. This inspects ordinary values; it neither
//! produces checked records nor establishes capture/schema/source/P/W authority.
//! The future closed binder must first admit the SAME captured table profile,
//! every base/log record and every deletion/control route. Hold each original
//! checked batch lease and real execution W through every borrowed identity.
use arrow_array::{Array, Int64Array, RecordBatch, StringArray};
use arrow_schema::DataType;
use prisena_hudi::PropertiesInspection;
use prisena_hudi::merge_selection::{self, RowIdentity, Side};

const META: [&str; 5] = [
    "_hoodie_commit_time",
    "_hoodie_commit_seqno",
    "_hoodie_record_key",
    "_hoodie_partition_path",
    "_hoodie_file_name",
];
const OVERWRITE: &str = "org.apache.hudi.common.model.OverwriteWithLatestAvroPayload";
const LEGACY_STRATEGY: &str = "eeb8d96f-b1e4-49fd-bbf8-28ac514178e5";
const PROFILE_WORK: usize = 4 * 1024 * 1024;
pub(crate) const MAX_BATCHES: usize = 128;
pub(crate) const MAX_FIELDS: usize = 64;
pub(crate) const MAX_NAME_BYTES: usize = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProfileDeclaration {
    /// Literal v6 legacy configuration only, never a checked-record token.
    V6SimpleStoredKeyLegacyOverwrite,
    V6TripsStoredKeyLegacyOverwrite,
}
impl ProfileDeclaration {
    pub(crate) fn ordering_field(self) -> &'static str {
        match self {
            Self::V6SimpleStoredKeyLegacyOverwrite => "longField",
            Self::V6TripsStoredKeyLegacyOverwrite => "ts",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ProfileStats {
    pub declaration: ProfileDeclaration,
    pub occurrences: usize,
    pub work: usize,
}
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Error<E> {
    Policy,
    Limit(&'static str),
    Profile(&'static str),
    UnknownProperty,
    Schema(&'static str),
    NullIdentity(At),
    EmptyKey(At),
    PartitionMismatch(At),
    Interrupted(E),
    Visitor(E),
}
struct Meter<F> {
    check: F,
    used: usize,
    cap: usize,
}
impl<E, F: FnMut() -> Result<(), E>> Meter<F> {
    fn charge(&mut self, units: usize) -> Result<(), Error<E>> {
        self.used = self
            .used
            .checked_add(units)
            .filter(|n| *n <= self.cap)
            .ok_or(Error::Limit("identity work"))?;
        (self.check)().map_err(Error::Interrupted)
    }
    fn equal(&mut self, a: &str, b: &str) -> Result<bool, Error<E>> {
        self.charge(a.len().min(b.len()) + 1)?;
        Ok(a == b)
    }
}

struct PropertyRule {
    key: &'static str,
    expected: Option<&'static str>,
    required: bool,
}
const RULES: &[PropertyRule] = &[
    PropertyRule {
        key: "hoodie.table.version",
        expected: Some("6"),
        required: true,
    },
    PropertyRule {
        key: "hoodie.timeline.layout.version",
        expected: Some("1"),
        required: true,
    },
    PropertyRule {
        key: "hoodie.table.type",
        expected: Some("MERGE_ON_READ"),
        required: true,
    },
    PropertyRule {
        key: "hoodie.compaction.payload.class",
        expected: Some(OVERWRITE),
        required: true,
    },
    PropertyRule {
        key: "hoodie.table.precombine.field",
        expected: Some("longField"),
        required: true,
    },
    PropertyRule {
        key: "hoodie.table.recordkey.fields",
        expected: Some("id"),
        required: true,
    },
    PropertyRule {
        key: "hoodie.table.partition.fields",
        expected: Some("byteField"),
        required: true,
    },
    PropertyRule {
        key: "hoodie.datasource.write.drop.partition.columns",
        expected: Some("false"),
        required: true,
    },
    PropertyRule {
        key: "hoodie.datasource.write.hive_style_partitioning",
        expected: Some("false"),
        required: true,
    },
    PropertyRule {
        key: "hoodie.datasource.write.partitionpath.urlencode",
        expected: Some("false"),
        required: true,
    },
    PropertyRule {
        key: "hoodie.table.keygenerator.class",
        expected: Some("org.apache.hudi.keygen.SimpleKeyGenerator"),
        required: true,
    },
    PropertyRule {
        key: "hoodie.archivelog.folder",
        expected: Some("archived"),
        required: true,
    },
    PropertyRule {
        key: "hoodie.populate.meta.fields",
        expected: Some("true"),
        required: false,
    },
    PropertyRule {
        key: "hoodie.table.base.file.format",
        expected: Some("PARQUET"),
        required: false,
    },
    PropertyRule {
        key: "hoodie.table.log.file.format",
        expected: Some("PARQUET"),
        required: false,
    },
    PropertyRule {
        key: "hoodie.logfile.data.block.format",
        expected: Some("parquet"),
        required: false,
    },
    // Pre-v8 inference uses the explicit payload class before this legacy UUID.
    // This exact persisted fixture combination is admitted; new mode/strategy
    // aliases and arbitrary overrides remain outside this finite profile.
    PropertyRule {
        key: "hoodie.compaction.record.merger.strategy",
        expected: Some(LEGACY_STRATEGY),
        required: false,
    },
    PropertyRule {
        key: "hoodie.table.ordering.fields",
        expected: Some("longField"),
        required: false,
    },
    PropertyRule {
        key: "hoodie.datasource.write.payload.class",
        expected: Some(OVERWRITE),
        required: false,
    },
    PropertyRule {
        key: "hoodie.table.legacy.payload.class",
        expected: Some(OVERWRITE),
        required: false,
    },
    // Opaque display/source evidence only. In particular, create.schema is NOT
    // a substitute for the actual latest completed commit/block writer schema.
    PropertyRule {
        key: "hoodie.table.create.schema",
        expected: None,
        required: false,
    },
    PropertyRule {
        key: "hoodie.table.checksum",
        expected: None,
        required: false,
    },
    PropertyRule {
        key: "hoodie.table.name",
        expected: None,
        required: false,
    },
    PropertyRule {
        key: "hoodie.database.name",
        expected: None,
        required: false,
    },
];

/// Reuses the original decoded Java Properties evidence. No decoder, I/O,
/// String/Vec/Arc, schema constructor, original account or proof is created.
/// The closed property list intentionally refuses delete/operation/custom merge
/// settings and unknown future semantics. Java last-decoded-key-wins is retained.
/// Default populated meta/base format must still be physically checked later;
/// absent log-format properties do not admit a log block of any type.
pub(crate) fn inspect_profile<E>(
    inspection: &PropertiesInspection,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<ProfileStats, Error<E>> {
    let mut meter = Meter {
        check: checkpoint,
        used: 0,
        cap: PROFILE_WORK,
    };
    meter.charge(1)?;
    let occurrences = inspection.occurrences();
    if occurrences.len() > prisena_hudi::MAX_OCCURRENCES {
        return Err(Error::Limit("property occurrences"));
    }
    // Inspect the last original decoded record-key declaration once. This only
    // chooses which CLOSED literal rule variant must subsequently match in full.
    meter.charge(
        occurrences
            .len()
            .checked_mul("hoodie.table.recordkey.fields".len() + 1)
            .ok_or(Error::Limit("property lookup work"))?,
    )?;
    let declaration = if inspection.get("hoodie.table.recordkey.fields") == Some("uuid") {
        ProfileDeclaration::V6TripsStoredKeyLegacyOverwrite
    } else {
        ProfileDeclaration::V6SimpleStoredKeyLegacyOverwrite
    };
    let mut values = [None; RULES.len()];
    let mut text = 0usize;
    for occurrence in occurrences {
        let key = occurrence.key();
        let value = occurrence.value();
        text = text
            .checked_add(key.len())
            .and_then(|n| n.checked_add(value.len()))
            .filter(|n| *n <= prisena_hudi::MAX_DECODED_BYTES)
            .ok_or(Error::Limit("property text"))?;
        meter.charge(key.len() + value.len() + 1)?;
        let mut matched = false;
        for (ordinal, rule) in RULES.iter().enumerate() {
            if meter.equal(key, rule.key)? {
                values[ordinal] = Some(value);
                matched = true;
                break;
            }
        }
        if !matched {
            return Err(Error::UnknownProperty);
        }
    }
    for (rule, value) in RULES.iter().zip(values) {
        meter.charge(1)?;
        let expected = if declaration == ProfileDeclaration::V6TripsStoredKeyLegacyOverwrite {
            match rule.key {
                "hoodie.table.precombine.field" | "hoodie.table.ordering.fields" => Some("ts"),
                "hoodie.table.recordkey.fields" => Some("uuid"),
                "hoodie.table.partition.fields" => Some("city"),
                "hoodie.datasource.write.hive_style_partitioning" => Some("true"),
                _ => rule.expected,
            }
        } else {
            rule.expected
        };
        match (expected, value) {
            (_, None) if rule.required => return Err(Error::Profile(rule.key)),
            (Some(expected), Some(value)) if !meter.equal(value, expected)? => {
                return Err(Error::Profile(rule.key));
            }
            _ => {}
        }
    }
    meter.charge(1)?;
    Ok(ProfileStats {
        declaration,
        occurrences: occurrences.len(),
        work: meter.used,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Limits {
    pub batches: usize,
    pub fields: usize,
    pub name_bytes: usize,
    pub rows: usize,
    pub key_bytes: usize,
    pub partition_bytes: usize,
    pub text_bytes: usize,
    pub work: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            batches: MAX_BATCHES,
            fields: MAX_FIELDS,
            name_bytes: MAX_NAME_BYTES,
            rows: merge_selection::MAX_ROWS,
            key_bytes: merge_selection::MAX_KEY_BYTES,
            partition_bytes: merge_selection::MAX_PARTITION_BYTES,
            text_bytes: merge_selection::MAX_TEXT_BYTES,
            work: merge_selection::MAX_WORK,
        }
    }
}
impl Limits {
    fn narrow(self) -> bool {
        let max = Self::default();
        self.batches <= max.batches
            && self.fields <= max.fields
            && self.name_bytes <= max.name_bytes
            && self.rows <= max.rows
            && self.key_bytes <= max.key_bytes
            && self.partition_bytes <= max.partition_bytes
            && self.text_bytes <= max.text_bytes
            && self.work <= max.work
    }
}
/// Ordinary caller declarations. Partition/group must come from the SAME held
/// captured slice; an arbitrary caller string/ordinal establishes no source ID.
/// No readable source, strong Session/Task owner or buffer alias is retained.
#[derive(Clone, Copy)]
pub(crate) struct BatchDeclaration<'a> {
    pub batch: &'a RecordBatch,
    pub partition: &'a str,
    pub file_group: u32,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct At {
    pub side: Side,
    pub batch: usize,
    pub row: usize,
    /// Side-relative ordinal, suitable for the existing selector's input slices.
    pub ordinal: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Stats {
    pub batches: usize,
    pub rows: usize,
    pub text_bytes: usize,
    pub work: usize,
}
struct Columns<'a> {
    key: &'a StringArray,
    partition: &'a StringArray,
    ordering: &'a Int64Array,
}
fn ordering_index<E, F: FnMut() -> Result<(), E>>(
    fields: &[arrow_schema::FieldRef],
    limits: Limits,
    meter: &mut Meter<F>,
    profile: ProfileDeclaration,
) -> Result<Option<usize>, Error<E>> {
    if fields.len() < META.len() || fields.len() > limits.fields {
        return Err(Error::Limit("top-level fields"));
    }
    let mut ordering = None;
    for (i, field) in fields.iter().enumerate() {
        meter.charge(1)?;
        let name = field.name().as_str();
        if name.len() > limits.name_bytes {
            return Err(Error::Limit("field name bytes"));
        }
        if i < META.len() {
            if !meter.equal(name, META[i])? || field.data_type() != &DataType::Utf8 {
                return Err(Error::Schema("stored metadata prefix"));
            }
        } else {
            meter.charge(8)?;
            if name.starts_with("_hoodie_") {
                // This also refuses built-in _hoodie_is_deleted and operation
                // fields, even when their particular values look harmless.
                return Err(Error::Schema("deletion or unknown metadata field"));
            }
        }
        for prior in &fields[..i] {
            if meter.equal(name, prior.name())? {
                return Err(Error::Schema("duplicate top-level field"));
            }
        }
        if meter.equal(name, profile.ordering_field())? {
            if field.data_type() != &DataType::Int64 {
                return Err(Error::Schema("ordering must be Int64"));
            }
            ordering = Some(i);
        }
    }
    Ok(ordering)
}
/// Actual checked physical schema only; no value/null/key/record/source proof.
/// This same field walker is also used by every borrowed checked batch below.
pub(crate) fn inspect_schema_for<E>(
    profile: ProfileDeclaration,
    schema: &arrow_schema::Schema,
    limits: Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<(), Error<E>> {
    if !limits.narrow() {
        return Err(Error::Policy);
    }
    let mut meter = Meter {
        check: checkpoint,
        used: 0,
        cap: limits.work,
    };
    meter.charge(1)?;
    ordering_index(schema.fields(), limits, &mut meter, profile)?
        .ok_or(Error::Schema("ordering array"))?;
    Ok(())
}
fn columns<'a, E, F: FnMut() -> Result<(), E>>(
    input: BatchDeclaration<'a>,
    limits: Limits,
    meter: &mut Meter<F>,
    profile: ProfileDeclaration,
) -> Result<Columns<'a>, Error<E>> {
    let ordering = ordering_index(input.batch.schema_ref().fields(), limits, meter, profile)?;
    let key = input
        .batch
        .columns()
        .get(2)
        .and_then(|a| a.as_any().downcast_ref::<StringArray>())
        .ok_or(Error::Schema("stored record key array"))?;
    let partition = input
        .batch
        .columns()
        .get(3)
        .and_then(|a| a.as_any().downcast_ref::<StringArray>())
        .ok_or(Error::Schema("stored partition array"))?;
    let ordering = ordering
        .and_then(|i| input.batch.columns().get(i))
        .and_then(|a| a.as_any().downcast_ref::<Int64Array>())
        .ok_or(Error::Schema("ordering array"))?;
    Ok(Columns {
        key,
        partition,
        ordering,
    })
}
fn walk<'a, E, F: FnMut() -> Result<(), E>>(
    base: &[BatchDeclaration<'a>],
    logs: &[BatchDeclaration<'a>],
    limits: Limits,
    meter: &mut Meter<F>,
    profile: ProfileDeclaration,
    mut visitor: impl FnMut(At, RowIdentity<'a>) -> Result<(), Error<E>>,
) -> Result<Stats, Error<E>> {
    let batches = base
        .len()
        .checked_add(logs.len())
        .filter(|n| *n <= limits.batches)
        .ok_or(Error::Limit("input-wide batches"))?;
    let mut rows = 0usize;
    let mut text_bytes = 0usize;
    for (side, inputs) in [(Side::Base, base), (Side::Log, logs)] {
        let mut ordinal = 0usize;
        for (batch, input) in inputs.iter().copied().enumerate() {
            meter.charge(1)?;
            if input.partition.is_empty() {
                return Err(Error::Schema("empty partition for partitioned profile"));
            }
            if input.partition.len() > limits.partition_bytes {
                return Err(Error::Limit("declared partition bytes"));
            }
            rows = rows
                .checked_add(input.batch.num_rows())
                .filter(|n| *n <= limits.rows)
                .ok_or(Error::Limit("input-wide rows"))?;
            let columns = columns(input, limits, meter, profile)?;
            for row in 0..input.batch.num_rows() {
                meter.charge(1)?;
                let at = At {
                    side,
                    batch,
                    row,
                    ordinal,
                };
                if columns.key.is_null(row)
                    || columns.partition.is_null(row)
                    || columns.ordering.is_null(row)
                {
                    return Err(Error::NullIdentity(at));
                }
                let key = columns.key.value(row);
                let partition = columns.partition.value(row);
                if key.is_empty() {
                    return Err(Error::EmptyKey(at));
                }
                if key.len() > limits.key_bytes || partition.len() > limits.partition_bytes {
                    return Err(Error::Limit("identity bytes"));
                }
                text_bytes = text_bytes
                    .checked_add(key.len())
                    .and_then(|n| n.checked_add(partition.len()))
                    .filter(|n| *n <= limits.text_bytes)
                    .ok_or(Error::Limit("input-wide identity text"))?;
                meter.charge(key.len() + partition.len() + 1)?;
                if !meter.equal(partition, input.partition)? {
                    return Err(Error::PartitionMismatch(at));
                }
                meter.charge(1)?;
                visitor(
                    at,
                    RowIdentity {
                        key,
                        partition,
                        file_group: input.file_group,
                        ordering: columns.ordering.value(row),
                        // No row deletion fields exist in this schema. This does
                        // NOT prove the complete source has no dedicated Delete,
                        // rollback, log-only group or other unadmitted block.
                        deleted: false,
                    },
                )?;
                ordinal += 1;
            }
        }
    }
    Ok(Stats {
        batches,
        rows,
        text_bytes,
        work: meter.used,
    })
}

/// Two input-wide passes. Every batch schema/identity value is inspected before
/// the first caller callback; the full measured replay is prepaid. Borrowed
/// StringArray/Int64Array views never clone a buffer or allocate an owner.
/// Callbacks may collect ordinary identities into already-paid storage. They may
/// NOT publish rows: call existing merge_selection::visit over ALL collected
/// base/log identities to reject late duplicates before selecting any output,
/// then apply SQL filters/projection. This function does not check uniqueness,
/// complete-source membership, full user schema or absence of Delete blocks.
/// Every caller/callback/error allocation and input lease remains separately paid.
pub(crate) fn visit_identities_for<'a, E>(
    profile: ProfileDeclaration,
    base: &[BatchDeclaration<'a>],
    logs: &[BatchDeclaration<'a>],
    limits: Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
    mut visitor: impl FnMut(At, RowIdentity<'a>) -> Result<(), E>,
) -> Result<Stats, Error<E>> {
    if !limits.narrow() {
        return Err(Error::Policy);
    }
    let mut meter = Meter {
        check: checkpoint,
        used: 0,
        cap: limits.work,
    };
    meter.charge(1)?;
    let before = meter.used;
    let first = walk(base, logs, limits, &mut meter, profile, |_, _| Ok(()))?;
    let replay = meter.used - before;
    meter
        .used
        .checked_add(replay)
        .filter(|n| *n <= meter.cap)
        .ok_or(Error::Limit("complete identity replay work"))?;
    let second = walk(base, logs, limits, &mut meter, profile, |at, value| {
        visitor(at, value).map_err(Error::Visitor)
    })?;
    debug_assert_eq!(
        (first.batches, first.rows, first.text_bytes),
        (second.batches, second.rows, second.text_bytes)
    );
    Ok(second)
}

/// Original compatibility entrypoint: fixed original id/longField/byteField
/// literal profile. It cannot silently choose ts or infer another record form.
#[cfg(test)]
pub(crate) fn visit_identities<'a, E>(
    base: &[BatchDeclaration<'a>],
    logs: &[BatchDeclaration<'a>],
    limits: Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
    visitor: impl FnMut(At, RowIdentity<'a>) -> Result<(), E>,
) -> Result<Stats, Error<E>> {
    visit_identities_for(
        ProfileDeclaration::V6SimpleStoredKeyLegacyOverwrite,
        base,
        logs,
        limits,
        checkpoint,
        visitor,
    )
}

#[cfg(test)]
#[path = "mor_identity_tests.rs"]
mod tests;
