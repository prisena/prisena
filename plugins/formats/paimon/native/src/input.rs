//! Descriptor-only capture of one immutable metadata recipe. No data/DV reads.
//!
//! The outer Open prepays 64 MiB: at most 32 MiB cumulative semantic quotes
//! plus 32 MiB current construction scratch. JSON lexical scratch is bounded
//! by 64 KiB * 256; its <=4096-node candidate/tree allowance fits the latter
//! compartment. OCF framing <=8 MiB, all <=262144 Datum slots, array old/new
//! overlap <=65536 Datum slots, a 1 MiB decoded buffer, <=1 MiB static Zstd
//! workspace and <=2 MiB schema/current-normalization storage also fit it.
//! Neutral schema/Value construction runs earlier under its own derived
//! scratch envelope; it is not inferred from framing's retained-size cap.
//! Runtime layout checks below fail closed before any semantic construction.
//! Reconciliation's bounded index/sort/output <=1 MiB uses that same scratch,
//! after decoder scratch drains. Source bytes, descriptors and Arc control
//! blocks belong to the SDK's independent original capture account. Our Arc
//! clones add only their inline slots, counted in Member/Vec capacity audits.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::mem::{size_of, size_of_val};
use std::ops::Range;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::Arc;

use prisena_capture::{CaptureRuntime, ResourceDelta};
use prisena_format_worker_runtime::{
    AdapterFailure, JobExecutionContext, LocalSourceDirectory, LocalSourceDirectoryEntry,
    LocalSourceDirectoryListing, LocalSourceEntryKind, LocalSourceTreeLimits, LocalSourceWitness,
};
use prisena_paimon::{avro, json, manifest, normalize, ocf};
use prisena_plugin_sdk::local_table::{
    ObservationVerification, TableInputCapture, TableInputLimits,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub(super) const MAX_MEMBERS: usize = 128;
pub(super) const MAX_LISTINGS: usize = 3;
pub(super) const MAX_RAW_ENTRIES: usize = 2048;
pub(super) const MAX_METADATA_BYTES: usize = 8 * 1024 * 1024;
pub(super) const MAX_DECODED_BYTES: usize = 16 * 1024 * 1024;
pub(super) const MAX_SCHEMAS: usize = 16;
pub(super) const MAX_MANIFESTS: usize = 96;
pub(super) const MAX_ENTRIES: usize = 16384;
const MIB: usize = 1024 * 1024;
const SEMANTIC_RETAINED_QUOTE: usize = 32 * MIB;
const SEMANTIC_SCRATCH: usize = 32 * MIB;
// Exact source/artifact C qualification and platform assumptions are recorded
// in docs/research/paimon-zstd-native-qualification-20261026.md. The measured
// scoped C body used 34832 stack bytes; admit a 48 KiB C ceiling plus 16 KiB
// for the qualified platform memory/probe leaves, not a generic RSS margin.
const ZSTD_NATIVE_STACK: usize = 64 * 1024;
const JSON_NODE_QUOTE: usize = 2048;
// The unified native cohort enables serde_json/preserve_order: Value is
// exactly 72 bytes on the qualified 64-bit target (Map/IndexMap is the largest
// variant). This gate fits inside the unchanged 2048-byte per-node allowance,
// including its separately quoted map storage; it adds no working allowance.
const JSON_VALUE_LAYOUT_MAX: usize = 72;
// Freshly parsed maps retain their original bounded construction shape. This
// conservative component allowance includes hidden BTree/IndexMap nodes; it
// is separate from the visible recursive String/Vec capacity observations.
const MAP_ENTRY_QUOTE: usize = 1024;
// The selected leaf preflight admits <=32 original number bytes. In pinned
// serde_json 1.0.151, arbitrary_precision scans from String::with_capacity(16)
// and NumberFromString reparses that bounded lexeme; fixed-number mode owns no
// number heap. The 128-byte number allowance includes <=64 string capacity,
// rather than assuming Number is always an inline float/integer. Number keys
// that could bypass the lexical gate are rejected by the leaf before serde.
const JSON_NUMBER_BYTES: usize = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ListRole {
    Base,
    Delta,
    Changelog,
}
impl ListRole {
    fn tag(self) -> u8 {
        match self {
            Self::Base => 0,
            Self::Delta => 1,
            Self::Changelog => 2,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MemberKind {
    LatestHint,
    Snapshot,
    Schema,
    ManifestList,
    Manifest,
    IndexManifest,
}
impl MemberKind {
    fn tag(self) -> u8 {
        match self {
            Self::LatestHint => 0,
            Self::Snapshot => 1,
            Self::Schema => 2,
            Self::ManifestList => 3,
            Self::Manifest => 4,
            Self::IndexManifest => 5,
        }
    }
}
#[derive(Debug)]
pub(super) struct Member {
    pub relative: String,
    pub witness: LocalSourceWitness,
    pub kind: MemberKind,
    pub bytes: Arc<[u8]>,
}
#[derive(Debug)]
pub(super) struct SchemaCapture {
    pub member: usize,
    pub schema: json::Schema,
}
#[derive(Debug)]
pub(super) struct ListCapture {
    pub role: ListRole,
    pub member: usize,
    pub entries: Vec<manifest::ManifestListEntry>,
}
#[derive(Debug)]
pub(super) struct ManifestCapture {
    pub role: ListRole,
    pub list: usize,
    pub list_entry: usize,
    pub member: usize,
    pub entries: Range<usize>,
}
#[derive(Debug)]
pub(super) struct IndexCapture {
    pub member: usize,
    pub entries: Vec<normalize::IndexManifestEntry>,
}
#[derive(Debug)]
pub(super) struct Inspection {
    pub source_revision: String,
    pub snapshot: Option<json::Snapshot>,
    pub snapshot_member: Option<usize>,
    pub schemas: Vec<SchemaCapture>,
    pub members: Vec<Member>,
    pub lists: Vec<ListCapture>,
    pub manifests: Vec<ManifestCapture>,
    pub entries: Vec<manifest::ManifestEntry>,
    pub changelog_entries: Vec<manifest::ManifestEntry>,
    pub indexes: Vec<IndexCapture>,
    pub files: manifest::SnapshotFiles,
    pub latest_hint: Option<i64>,
    pub decoded_bytes: usize,
}
impl Inspection {
    pub(super) fn schema(&self) -> &json::Schema {
        &self.schemas[0].schema
    }
    pub(super) fn retained_bytes(&self) -> Result<u64, AdapterFailure> {
        audit(self).map(|bytes| bytes as u64)
    }
}

fn budget(subject: &'static str) -> AdapterFailure {
    super::budget_failure(
        subject,
        "Paimon's complete bounded metadata recipe exceeds its admitted limit.",
    )
}
fn invalid(subject: &'static str) -> AdapterFailure {
    super::diagnostic(
        "paimonInvalidMetadata",
        subject,
        "Paimon metadata does not form a complete consistent selected-Snapshot recipe.",
    )
}
fn unsupported(subject: &'static str) -> AdapterFailure {
    super::diagnostic(
        "paimonUnsupported",
        subject,
        "This metadata dependency is outside the admitted local Paimon profile.",
    )
}
fn copied(value: &str) -> Result<String, AdapterFailure> {
    let mut result = String::new();
    result
        .try_reserve_exact(value.len())
        .map_err(|_| budget("allocation"))?;
    result.push_str(value);
    Ok(result)
}
fn push<T>(values: &mut Vec<T>, value: T, limit: usize) -> Result<(), AdapterFailure> {
    if values.len() >= limit {
        return Err(budget("collection"));
    }
    if values.len() == values.capacity() {
        let target = values.capacity().saturating_mul(2).max(4).min(limit);
        values
            .try_reserve_exact(target.saturating_sub(values.len()))
            .map_err(|_| budget("allocation"))?;
    }
    values.push(value);
    Ok(())
}

pub(super) fn table_input_limits() -> TableInputLimits {
    TableInputLimits {
        max_metadata_file_bytes: MIB as u64,
        max_metadata_bytes: MAX_METADATA_BYTES as u64,
        max_listings: MAX_LISTINGS,
        max_raw_entries: MAX_RAW_ENTRIES,
        max_members: MAX_MEMBERS,
        max_path_bytes: MIB,
        max_descriptors: 133,
        max_read_bytes: MIB,
        directory: LocalSourceTreeLimits {
            raw_entries: 1024,
            retained_bytes: 512 * 1024,
            name_bytes: 255,
            depth: 2,
        },
    }
}
fn working_layout() -> Result<usize, AdapterFailure> {
    if size_of::<avro::Datum<'static>>() > 32
        || size_of::<avro::Node>() > 64
        || size_of::<avro::Field>() > 128
        || size_of::<json::SchemaField>() > 128
        || size_of::<json::Schema>() > 512
        || size_of::<manifest::ManifestEntry>() > 1024
        || size_of::<manifest::ManifestListEntry>() > 512
        || size_of::<normalize::IndexManifestEntry>() > 512
        || size_of::<ocf::MetadataObservation>() > 2048
        || size_of::<serde_json::Number>() > 32
        || size_of::<Value>() > JSON_VALUE_LAYOUT_MAX
        || ocf::FRAMING_SCHEMA_NODE_BYTES > 256
    {
        return Err(budget("metadata-layout"));
    }
    let workspace = prisena_paimon::zstd::workspace_bytes().map_err(|_| budget("zstd-layout"))?;
    if workspace > MIB {
        return Err(budget("zstd-layout"));
    }
    let ocf_scratch = 8 * MIB
        + avro::MAX_VALUES * size_of::<avro::Datum<'static>>()
        + avro::MAX_ITEMS * size_of::<avro::Datum<'static>>()
        + MIB
        + workspace
        + ZSTD_NATIVE_STACK
        + 2 * MIB;
    let json_scratch = json::MAX_JSON_DOCUMENT_BYTES * 256
        + json::MAX_JSON_NODES * JSON_NODE_QUOTE
        + 2 * json::MAX_JSON_DOCUMENT_BYTES
        + MIB;
    if ocf_scratch > SEMANTIC_SCRATCH
        || json_scratch > SEMANTIC_SCRATCH
        || neutral_schema_scratch() > SEMANTIC_SCRATCH
    {
        return Err(budget("semantic-working"));
    }
    let native = MAX_RAW_ENTRIES * (size_of::<LocalSourceDirectoryEntry>() + 2 * 255)
        + MAX_MEMBERS * (size_of::<Member>() + 2 * 512)
        + 64 * 1024;
    if native > 2 * MIB {
        return Err(budget("native-input-working"));
    }
    Ok(native)
}

// Prior neutral inspect phase, BEFORE Datum/Zstd buffers exist. This does not
// substitute the post-construction 8 MiB retained cap for a construction bound.
// Source sites: prisena-ocf/{capture,schema}.rs; requested map/Vec terms follow
// its complete/{capture_costs,requested_layouts}.rs for the pinned Rust/serde/
// IndexMap cohort. BTree internal nodes for these String/u32 and str-set keys
// are <=512 bytes, including the temporary split node. Value tree maps use
// the larger 752-byte BTree allowance, which also covers IndexMap2.14 growth.
fn neutral_schema_scratch() -> usize {
    let h = avro::MAX_SCHEMA_BYTES;
    let j = avro::MAX_SCHEMA_NODES * 16;
    let n = avro::MAX_SCHEMA_NODES;
    let d = avro::MAX_DEPTH;
    let s = ocf::MAX_FRAMING_STRING_BYTES;
    // An inherited namespace is <=S: a dotted definition supplies its whole
    // name; an undotted child keeps its parent's namespace. Thus a generated
    // fullname <=2*S+1 even before any retained check. References retain IDs,
    // never expand definitions. A path is checked at every visit entry.
    let full = 2 * s + 1;
    let serialized = h + j * 24;
    let value_tree = j * 6 * size_of::<Value>() + (j + 1) * 752 + h * 4 + j * 8;
    // Every graph owner, even the entire graph before a late retained check:
    // node slots; names/kinds; paths; format-grown fullnames; logical strings;
    // attribute slots/keys/serialized values; child slots. Attribute source
    // subtrees are disjoint from recursively visited type/fields/items/values.
    let graph = n * 256
        + (h + n * 32)
        + (h + n * 9)
        + n * s
        + n * (2 * full + 8)
        + h
        + j * 48
        + h
        + (j * 128 + 2 * serialized)
        + n * 4;
    let named = 512 * (n + 1) + n * full;
    // Borrowed record/enum names and owned union identities. Raw occurrences
    // bound all insertions; at most D active sets add their split/root slots.
    let sets = 512 * (j + d) + n * (full + 32);
    let paths_and_namespaces = d * (2 * s + 8)
        + d * full
        + 3 * (2 * s + 32) // current path format old/new, before its entry check
        + 3 * full;
    let graph_realloc = n * 256 + j * 48 + n * 4 + (j * 128 + serialized) + full;
    // Current bounded format error growth and all Header owners coexist with
    // the tree/graph on failure. Cursor IO cannot invent an external error.
    let errors = 3 * (6 * (h + d) + 512);
    let header = 6 * h + 2 * 64 * 48 + 2 * ocf::MAX_BLOCKS * 64 + 512;
    // The lexical key preflight runs/drops BEFORE Value/graph construction.
    (h * 256).max(
        value_tree + graph + named + sets + paths_and_namespaces + graph_realloc + errors + header,
    )
}

trait Access {
    fn check(&mut self) -> Result<(), AdapterFailure>;
    fn list(
        &mut self,
        directory: Option<&str>,
    ) -> Result<LocalSourceDirectoryListing, AdapterFailure>;
    fn read(
        &mut self,
        relative: &str,
        kind: MemberKind,
        limit: usize,
        expected: Option<LocalSourceWitness>,
        declared: Option<i64>,
    ) -> Result<Member, AdapterFailure>;
}
struct NativeAccess<'a> {
    capture: TableInputCapture,
    context: &'a JobExecutionContext,
    runtime: &'a CaptureRuntime,
}
impl Access for NativeAccess<'_> {
    fn check(&mut self) -> Result<(), AdapterFailure> {
        self.runtime.check_live().map_err(super::capture_failure)?;
        self.context.authorize_read_attempt()
    }
    fn list(
        &mut self,
        directory: Option<&str>,
    ) -> Result<LocalSourceDirectoryListing, AdapterFailure> {
        self.check()?;
        let context = self.context;
        let listing = self.capture.list(
            directory.map_or(LocalSourceDirectory::Root, |path| {
                LocalSourceDirectory::Descendant(Path::new(path))
            }),
            ObservationVerification::Discovery,
            &mut || context.authorize_read_attempt(),
        )?;
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(listing.entries.len())
            .map_err(|_| budget("listing-allocation"))?;
        for entry in &listing.entries {
            entries.push(LocalSourceDirectoryEntry {
                name: copied(&entry.name)?,
                kind: entry.kind,
                witness: entry.witness,
            });
        }
        Ok(LocalSourceDirectoryListing {
            witness: listing.witness,
            entries,
            raw_entries: listing.raw_entries,
            retained_bytes: listing.retained_bytes,
        })
    }
    fn read(
        &mut self,
        relative: &str,
        kind: MemberKind,
        limit: usize,
        expected: Option<LocalSourceWitness>,
        declared: Option<i64>,
    ) -> Result<Member, AdapterFailure> {
        self.check()?;
        let context = self.context;
        let path = Path::new(relative);
        let id = if kind == MemberKind::LatestHint {
            self.capture
                .capture_discovery_metadata(path, limit as u64, &mut || {
                    context.authorize_read_attempt()
                })?
        } else {
            let observed = self
                .capture
                .observe_member(path, &mut || context.authorize_read_attempt())?;
            let witness = self.capture.member_witness(observed)?;
            if expected.is_some_and(|value| value != witness)
                || declared.is_some_and(|value| value < 0 || value as u64 != witness.length)
            {
                return Err(AdapterFailure::new(
                    "sourceChanged",
                    "paimon-metadata-member",
                ));
            }
            self.capture
                .capture_metadata(path, limit as u64, &mut || context.authorize_read_attempt())?
        };
        let witness = self.capture.member_witness(id)?;
        if expected.is_some_and(|value| value != witness) {
            return Err(AdapterFailure::new(
                "sourceChanged",
                "paimon-metadata-member",
            ));
        }
        let bytes = Arc::clone(self.capture.metadata_bytes(id)?);
        context.admit_read_completion()?;
        Ok(Member {
            relative: copied(relative)?,
            witness,
            kind,
            bytes,
        })
    }
}

struct Counts {
    json: usize,
    decoded: usize,
    records: usize,
    semantic: usize,
    source: usize,
    raw_entries: usize,
}
impl Counts {
    fn new() -> Self {
        Self {
            json: 0,
            decoded: 0,
            records: 0,
            semantic: MIB,
            source: 0,
            raw_entries: 0,
        }
    }
    fn retain(&mut self, quote: usize) -> Result<(), AdapterFailure> {
        self.semantic = self
            .semantic
            .checked_add(quote)
            .filter(|value| *value <= SEMANTIC_RETAINED_QUOTE)
            .ok_or_else(|| budget("semantic-bytes"))?;
        Ok(())
    }
    fn record(&mut self, datum: &avro::Datum<'_>, typed: usize) -> Result<(), AdapterFailure> {
        if self.records >= MAX_ENTRIES {
            return Err(budget("metadata-records"));
        }
        let quote = datum_quote(datum, 0)?
            .checked_add(typed * 4)
            .ok_or_else(|| budget("semantic-bytes"))?;
        self.retain(quote)?;
        self.records += 1;
        Ok(())
    }
}
fn datum_quote(datum: &avro::Datum<'_>, depth: usize) -> Result<usize, AdapterFailure> {
    if depth > avro::MAX_DEPTH {
        return Err(budget("datum-depth"));
    }
    let mut bytes = 128_usize;
    match datum {
        avro::Datum::Bytes(value) => {
            bytes = bytes
                .checked_add(value.len().saturating_mul(2))
                .ok_or_else(|| budget("semantic-bytes"))?
        }
        avro::Datum::String(value) => {
            bytes = bytes
                .checked_add(value.len().saturating_mul(2))
                .ok_or_else(|| budget("semantic-bytes"))?
        }
        avro::Datum::Array(values) | avro::Datum::Record(values) => {
            if values.len() > avro::MAX_VALUES {
                return Err(budget("datum-items"));
            }
            for value in values {
                bytes = bytes
                    .checked_add(datum_quote(value, depth + 1)?)
                    .filter(|value| *value <= SEMANTIC_RETAINED_QUOTE)
                    .ok_or_else(|| budget("semantic-bytes"))?;
            }
        }
        _ => (),
    }
    Ok(bytes)
}

fn json_error(error: json::JsonError<AdapterFailure>) -> AdapterFailure {
    match error {
        json::JsonError::Interrupted(error) => error,
        json::JsonError::Limit(_) => budget("json"),
        json::JsonError::Preflight(prisena_json::JsonError::Interrupted(error)) => error,
        json::JsonError::Preflight(
            prisena_json::JsonError::Limit { .. }
            | prisena_json::JsonError::Allocation { .. }
            | prisena_json::JsonError::UnsupportedDepthLimit { .. },
        ) => budget("json"),
        json::JsonError::UnsupportedVersion | json::JsonError::UnsupportedConstructedType => {
            unsupported("json-profile")
        }
        _ => invalid("json"),
    }
}
fn normalized(error: normalize::NormalizeError) -> AdapterFailure {
    match error {
        normalize::NormalizeError::Limit(_) | normalize::NormalizeError::Allocation => {
            budget("normalization")
        }
        _ => invalid("metadata-record"),
    }
}
fn metadata_error(error: ocf::MetadataError<AdapterFailure>) -> AdapterFailure {
    match error {
        ocf::MetadataError::Interrupted(error) | ocf::MetadataError::Callback(error) => error,
        ocf::MetadataError::Records(avro::AvroError::Interrupted(error)) => error,
        ocf::MetadataError::Records(avro::AvroError::Limit(_) | avro::AvroError::Allocation) => {
            budget("avro-records")
        }
        ocf::MetadataError::Zstd(prisena_paimon::zstd::ZstdError::Interrupted(error)) => error,
        ocf::MetadataError::Zstd(prisena_paimon::zstd::ZstdError::Invalid(error)) => {
            zstd_error(error)
        }
        ocf::MetadataError::Limit(_) | ocf::MetadataError::Allocation => budget("ocf"),
        ocf::MetadataError::UnsupportedCodec => unsupported("metadata-codec"),
        _ => invalid("ocf"),
    }
}
fn zstd_error(error: prisena_paimon::zstd::Error) -> AdapterFailure {
    use prisena_paimon::zstd::Error;
    match error {
        Error::StoredLimit
        | Error::OutputLimit
        | Error::WorkspaceEstimate
        | Error::WorkspaceLimit
        | Error::WorkspaceTooSmall
        | Error::WindowLimit
        | Error::InternalBlockLimit
        | Error::DeclaredOutputLimit
        | Error::DecodedOutputLimit
        | Error::NativeMemoryDenied => budget("zstd"),
        Error::RuntimeVersion
        | Error::WorkspaceAlignment
        | Error::ContextInitialization
        | Error::UnsupportedFrame
        | Error::Dictionary => unsupported("zstd-profile"),
        _ => invalid("zstd"),
    }
}
fn manifest_error(error: manifest::ManifestError<AdapterFailure>) -> AdapterFailure {
    match error {
        manifest::ManifestError::Interrupted(error) => error,
        manifest::ManifestError::Limit(_) | manifest::ManifestError::Allocation => {
            budget("manifest")
        }
        _ => invalid("manifest"),
    }
}

fn legal_id(name: &str, prefix: &str, first: i64) -> Option<i64> {
    let text = name.strip_prefix(prefix)?;
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value = text.parse::<i64>().ok()?;
    (value >= first && value.to_string() == text).then_some(value)
}
fn maximum(
    listing: &LocalSourceDirectoryListing,
    prefix: &str,
    first: i64,
) -> Result<Option<(i64, LocalSourceWitness)>, AdapterFailure> {
    let mut result = None;
    for entry in &listing.entries {
        if let Some(id) = legal_id(&entry.name, prefix, first) {
            if entry.kind != LocalSourceEntryKind::File {
                return Err(invalid("metadata-member-kind"));
            }
            if result.is_none_or(|(previous, _)| id > previous) {
                result = Some((id, entry.witness));
            }
        }
    }
    Ok(result)
}
fn listing<A: Access>(
    access: &mut A,
    directory: Option<&str>,
    counts: &mut Counts,
) -> Result<LocalSourceDirectoryListing, AdapterFailure> {
    access.check()?;
    let listing = access.list(directory)?;
    counts.raw_entries = counts
        .raw_entries
        .checked_add(listing.raw_entries)
        .filter(|count| *count <= MAX_RAW_ENTRIES)
        .ok_or_else(|| budget("raw-entries"))?;
    if listing.raw_entries > 1024 || listing.entries.len() > 1024 {
        return Err(budget("listing"));
    }
    Ok(listing)
}
#[derive(Default)]
struct MemberExpectation {
    witness: Option<LocalSourceWitness>,
    declared_size: Option<i64>,
}
fn member<A: Access>(
    access: &mut A,
    inspection: &mut Inspection,
    counts: &mut Counts,
    relative: &str,
    kind: MemberKind,
    limit: usize,
    expectation: MemberExpectation,
) -> Result<usize, AdapterFailure> {
    let MemberExpectation {
        witness: expected,
        declared_size: declared,
    } = expectation;
    if let Some((index, member)) = inspection
        .members
        .iter()
        .enumerate()
        .find(|(_, member)| member.relative == relative)
    {
        if member.kind != kind {
            return Err(invalid("metadata-role"));
        }
        if expected.is_some_and(|value| value != member.witness)
            || declared.is_some_and(|value| value < 0 || value as usize != member.bytes.len())
        {
            return Err(invalid("metadata-declaration"));
        }
        return Ok(index);
    }
    if inspection.members.len() >= MAX_MEMBERS {
        return Err(budget("members"));
    }
    let remaining = MAX_METADATA_BYTES
        .checked_sub(counts.source)
        .ok_or_else(|| budget("source-bytes"))?;
    let value = access.read(relative, kind, limit.min(remaining), expected, declared)?;
    if value.bytes.len() > limit.min(remaining) {
        return Err(budget("source-bytes"));
    }
    counts.source += value.bytes.len();
    if kind == MemberKind::Snapshot || kind == MemberKind::Schema {
        counts.json = counts
            .json
            .checked_add(value.bytes.len())
            .filter(|count| *count <= json::MAX_AGGREGATE_JSON_BYTES)
            .ok_or_else(|| budget("aggregate-json"))?;
    }
    let index = inspection.members.len();
    push(&mut inspection.members, value, MAX_MEMBERS)?;
    Ok(index)
}
fn schema<A: Access>(
    access: &mut A,
    inspection: &mut Inspection,
    counts: &mut Counts,
    schemas: &LocalSourceDirectoryListing,
    id: i64,
) -> Result<(), AdapterFailure> {
    if inspection.schemas.iter().any(|value| value.schema.id == id) {
        return Ok(());
    }
    if inspection.schemas.len() >= MAX_SCHEMAS {
        return Err(budget("schemas"));
    }
    let name = format!("schema-{id}");
    let observed = schemas
        .entries
        .iter()
        .find(|entry| entry.name == name && entry.kind == LocalSourceEntryKind::File)
        .ok_or_else(|| invalid("referenced-schema"))?;
    let remaining = json::MAX_AGGREGATE_JSON_BYTES
        .checked_sub(counts.json)
        .ok_or_else(|| budget("aggregate-json"))?;
    let index = member(
        access,
        inspection,
        counts,
        &format!("schema/{name}"),
        MemberKind::Schema,
        json::MAX_JSON_DOCUMENT_BYTES.min(remaining),
        MemberExpectation {
            witness: Some(observed.witness),
            ..Default::default()
        },
    )?;
    let parsed = json::parse_schema(&inspection.members[index].bytes, id, || access.check())
        .map_err(json_error)?;
    counts.retain(
        parsed.admission.nodes * JSON_NODE_QUOTE
            + parsed.admission.string_source_bytes * 4
            + size_of::<SchemaCapture>() * 4,
    )?;
    push(
        &mut inspection.schemas,
        SchemaCapture {
            member: index,
            schema: parsed,
        },
        MAX_SCHEMAS,
    )
}

fn inspect<A: Access>(access: &mut A, root_label: &Path) -> Result<Inspection, AdapterFailure> {
    let mut counts = Counts::new();
    let root = listing(access, None, &mut counts)?;
    if !root
        .entries
        .iter()
        .any(|entry| entry.name == "schema" && entry.kind == LocalSourceEntryKind::Directory)
    {
        return Err(invalid("schema-directory"));
    }
    let schemas = listing(access, Some("schema"), &mut counts)?;
    let latest_schema =
        maximum(&schemas, "schema-", 0)?.ok_or_else(|| invalid("schema-directory"))?;
    let has_snapshots = root.entries.iter().find(|entry| entry.name == "snapshot");
    if has_snapshots.is_some_and(|entry| entry.kind != LocalSourceEntryKind::Directory) {
        return Err(invalid("snapshot-directory"));
    }
    let snapshots = if has_snapshots.is_some() {
        Some(listing(access, Some("snapshot"), &mut counts)?)
    } else {
        None
    };
    let selected = snapshots
        .as_ref()
        .map(|listing| maximum(listing, "snapshot-", 1))
        .transpose()?
        .flatten();
    let mut inspection = Inspection {
        source_revision: String::new(),
        snapshot: None,
        snapshot_member: None,
        schemas: Vec::new(),
        members: Vec::new(),
        lists: Vec::new(),
        manifests: Vec::new(),
        entries: Vec::new(),
        changelog_entries: Vec::new(),
        indexes: Vec::new(),
        files: manifest::SnapshotFiles::default(),
        latest_hint: None,
        decoded_bytes: 0,
    };
    if let Some(listing) = &snapshots
        && let Some(hint) = listing.entries.iter().find(|entry| entry.name == "LATEST")
    {
        if hint.kind != LocalSourceEntryKind::File {
            return Err(invalid("latest-hint"));
        }
        let index = member(
            access,
            &mut inspection,
            &mut counts,
            "snapshot/LATEST",
            MemberKind::LatestHint,
            64,
            MemberExpectation {
                witness: Some(hint.witness),
                ..Default::default()
            },
        )?;
        inspection.latest_hint = std::str::from_utf8(&inspection.members[index].bytes)
            .ok()
            .and_then(|text| legal_id(text, "", 1));
    }
    let selected_schema = if let Some((id, witness)) = selected {
        let index = member(
            access,
            &mut inspection,
            &mut counts,
            &format!("snapshot/snapshot-{id}"),
            MemberKind::Snapshot,
            json::MAX_JSON_DOCUMENT_BYTES,
            MemberExpectation {
                witness: Some(witness),
                ..Default::default()
            },
        )?;
        let parsed = json::parse_snapshot(&inspection.members[index].bytes, id, || access.check())
            .map_err(json_error)?;
        counts.retain(
            parsed.admission.nodes * JSON_NODE_QUOTE
                + parsed.admission.string_source_bytes * 4
                + size_of::<json::Snapshot>() * 4,
        )?;
        if parsed.statistics.is_some() {
            return Err(unsupported("snapshot-statistics"));
        }
        inspection.snapshot_member = Some(index);
        let schema_id = parsed.schema_id;
        inspection.snapshot = Some(parsed);
        schema_id
    } else {
        latest_schema.0
    };
    schema(
        access,
        &mut inspection,
        &mut counts,
        &schemas,
        selected_schema,
    )?;
    if inspection.snapshot.is_some() {
        if !root
            .entries
            .iter()
            .any(|entry| entry.name == "manifest" && entry.kind == LocalSourceEntryKind::Directory)
        {
            return Err(invalid("manifest-directory"));
        }
        capture_lists(access, &mut inspection, &mut counts)?;
        validate_list_roles(&inspection.lists, || access.check())?;
        capture_manifests(access, &mut inspection, &mut counts)?;
        capture_index(access, &mut inspection, &mut counts)?;
        inspection.files = manifest::reconcile(
            &inspection.entries,
            manifest::ManifestLimits::default(),
            || access.check(),
        )
        .map_err(manifest_error)?;
        manifest::validate_entries(
            &inspection.changelog_entries,
            manifest::ManifestLimits::default(),
            || access.check(),
        )
        .map_err(manifest_error)?;
        let mut ids = Vec::new();
        for list in &inspection.lists {
            for entry in &list.entries {
                if !ids.contains(&entry.schema_id) {
                    push(&mut ids, entry.schema_id, MAX_SCHEMAS)?;
                }
            }
        }
        for entry in inspection
            .entries
            .iter()
            .chain(&inspection.changelog_entries)
        {
            if !ids.contains(&entry.file.schema_id) {
                push(&mut ids, entry.file.schema_id, MAX_SCHEMAS)?;
            }
        }
        ids.sort_unstable();
        for id in ids {
            schema(access, &mut inspection, &mut counts, &schemas, id)?;
        }
    }
    inspection.decoded_bytes = counts.decoded;
    inspection.source_revision = revision(
        &inspection,
        root_label,
        root.witness,
        schemas.witness,
        snapshots.as_ref().map(|value| value.witness),
        || access.check(),
    )?;
    if inspection.retained_bytes()? as usize > counts.semantic
        || inspection.retained_bytes()? as usize > SEMANTIC_RETAINED_QUOTE
    {
        return Err(budget("semantic-audit"));
    }
    access.check()?;
    Ok(inspection)
}

fn capture_lists<A: Access>(
    access: &mut A,
    inspection: &mut Inspection,
    counts: &mut Counts,
) -> Result<(), AdapterFailure> {
    for role in [ListRole::Base, ListRole::Delta, ListRole::Changelog] {
        let reference = {
            let snapshot = inspection
                .snapshot
                .as_ref()
                .ok_or_else(|| invalid("snapshot"))?;
            match role {
                ListRole::Base => Some(&snapshot.base_manifest_list),
                ListRole::Delta => Some(&snapshot.delta_manifest_list),
                ListRole::Changelog => snapshot.changelog_manifest_list.as_ref(),
            }
            .map(|value| (value.name.clone(), value.declared_size))
        };
        let Some((name, declared)) = reference else {
            continue;
        };
        let member = member(
            access,
            inspection,
            counts,
            &format!("manifest/{name}"),
            MemberKind::ManifestList,
            MIB,
            MemberExpectation {
                declared_size: declared,
                ..Default::default()
            },
        )?;
        let bytes = Arc::clone(&inspection.members[member].bytes);
        let remaining = MAX_DECODED_BYTES - counts.decoded;
        let shared = RefCell::new(&mut *counts);
        let mut entries = Vec::new();
        let observation = ocf::visit_records_with_decoded_limit(
            &bytes,
            remaining,
            || access.check(),
            |schema| normalize::validate_list_schema(schema).map_err(normalized),
            |schema, datum| {
                if entries.len() >= MAX_MANIFESTS {
                    return Err(budget("manifest-list-entries"));
                }
                shared
                    .borrow_mut()
                    .record(datum, size_of::<manifest::ManifestListEntry>())?;
                let entry = normalize::normalize_list(schema, datum).map_err(normalized)?;
                if entry
                    .extra_files
                    .as_ref()
                    .is_some_and(|files| !files.is_empty())
                {
                    return Err(unsupported("manifest-sidecars"));
                }
                push(&mut entries, entry, MAX_MANIFESTS)
            },
        )
        .map_err(metadata_error)?;
        shared.borrow_mut().decoded += observation.decoded_bytes;
        manifest::validate_manifest_list(&entries, manifest::ManifestLimits::default(), || {
            access.check()
        })
        .map_err(manifest_error)?;
        push(
            &mut inspection.lists,
            ListCapture {
                role,
                member,
                entries,
            },
            3,
        )?;
    }
    Ok(())
}
fn capture_manifests<A: Access>(
    access: &mut A,
    inspection: &mut Inspection,
    counts: &mut Counts,
) -> Result<(), AdapterFailure> {
    for list_index in 0..inspection.lists.len() {
        for entry_index in 0..inspection.lists[list_index].entries.len() {
            if inspection.manifests.len() >= MAX_MANIFESTS {
                return Err(budget("manifests"));
            }
            let list = &inspection.lists[list_index];
            let role = list.role;
            let name = copied(&list.entries[entry_index].file_name)?;
            json::validate_reference::<AdapterFailure>(&name).map_err(json_error)?;
            let declared = list.entries[entry_index].file_size;
            let member = member(
                access,
                inspection,
                counts,
                &format!("manifest/{name}"),
                MemberKind::Manifest,
                MIB,
                MemberExpectation {
                    declared_size: Some(declared),
                    ..Default::default()
                },
            )?;
            let bytes = Arc::clone(&inspection.members[member].bytes);
            let remaining = MAX_DECODED_BYTES - counts.decoded;
            let entries = if role == ListRole::Changelog {
                &mut inspection.changelog_entries
            } else {
                &mut inspection.entries
            };
            let start = entries.len();
            let shared = RefCell::new(&mut *counts);
            let observation = ocf::visit_records_with_decoded_limit(
                &bytes,
                remaining,
                || access.check(),
                |schema| normalize::validate_entry_schema(schema).map_err(normalized),
                |schema, datum| {
                    shared
                        .borrow_mut()
                        .record(datum, size_of::<manifest::ManifestEntry>())?;
                    push(
                        entries,
                        normalize::normalize_entry(schema, datum).map_err(normalized)?,
                        MAX_ENTRIES,
                    )
                },
            )
            .map_err(metadata_error)?;
            shared.borrow_mut().decoded += observation.decoded_bytes;
            let end = entries.len();
            check_manifest_counts(
                &inspection.lists[list_index].entries[entry_index],
                &entries[start..end],
            )?;
            push(
                &mut inspection.manifests,
                ManifestCapture {
                    role,
                    list: list_index,
                    list_entry: entry_index,
                    member,
                    entries: start..end,
                },
                MAX_MANIFESTS,
            )?;
        }
    }
    Ok(())
}

fn check_manifest_counts(
    declared: &manifest::ManifestListEntry,
    entries: &[manifest::ManifestEntry],
) -> Result<(), AdapterFailure> {
    let adds = entries
        .iter()
        .filter(|entry| entry.kind == manifest::FileKind::Add)
        .count();
    let deletes = entries.len() - adds;
    if adds as i64 != declared.num_added_files || deletes as i64 != declared.num_deleted_files {
        return Err(invalid("manifest-record-counts"));
    }
    Ok(())
}

// Retained Document routes identify a member, not an occurrence/role pair.
// Refuse cross-list aliases explicitly, including empty manifests that would
// otherwise leave no entry for the reconciler to notice. No scratch allocation.
fn validate_list_roles(
    lists: &[ListCapture],
    mut checkpoint: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    let total = lists
        .iter()
        .try_fold(0_usize, |sum, list| sum.checked_add(list.entries.len()))
        .ok_or_else(|| budget("manifests"))?;
    if total > MAX_MANIFESTS {
        return Err(budget("manifests"));
    }
    for (index, list) in lists.iter().enumerate() {
        for previous in &lists[..index] {
            checkpoint()?;
            if previous.member == list.member {
                return Err(unsupported("manifest-list-role-alias"));
            }
            for left in &previous.entries {
                for right in &list.entries {
                    checkpoint()?;
                    if left.file_name == right.file_name {
                        return Err(unsupported("manifest-role-alias"));
                    }
                }
            }
        }
    }
    Ok(())
}
fn capture_index<A: Access>(
    access: &mut A,
    inspection: &mut Inspection,
    counts: &mut Counts,
) -> Result<(), AdapterFailure> {
    let Some(name) = inspection
        .snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.index_manifest.as_deref())
        .map(copied)
        .transpose()?
    else {
        return Ok(());
    };
    let member = member(
        access,
        inspection,
        counts,
        &format!("manifest/{name}"),
        MemberKind::IndexManifest,
        MIB,
        MemberExpectation::default(),
    )?;
    let bytes = Arc::clone(&inspection.members[member].bytes);
    let remaining = MAX_DECODED_BYTES - counts.decoded;
    let mut entries = Vec::new();
    let shared = RefCell::new(&mut *counts);
    let observation = ocf::visit_records_with_decoded_limit(
        &bytes,
        remaining,
        || access.check(),
        |schema| normalize::validate_index_schema(schema).map_err(normalized),
        |schema, datum| {
            shared
                .borrow_mut()
                .record(datum, size_of::<normalize::IndexManifestEntry>())?;
            let entry = normalize::normalize_index(schema, datum).map_err(normalized)?;
            validate_index(&entry)?;
            push(&mut entries, entry, MAX_ENTRIES)
        },
    )
    .map_err(metadata_error)?;
    shared.borrow_mut().decoded += observation.decoded_bytes;
    push(&mut inspection.indexes, IndexCapture { member, entries }, 1)
}
fn validate_index(entry: &normalize::IndexManifestEntry) -> Result<(), AdapterFailure> {
    if entry.version != 1 || entry.bucket < 0 || entry.file_size < 0 || entry.row_count < -1 {
        return Err(invalid("index-record"));
    }
    json::validate_reference::<AdapterFailure>(&entry.file_name).map_err(json_error)?;
    if let Some(ranges) = &entry.deletion_vector_ranges {
        for range in ranges.iter().flatten() {
            json::validate_reference::<AdapterFailure>(&range.data_file_name)
                .map_err(json_error)?;
            if range.offset < 0
                || range.length <= 0
                || i64::from(range.offset) + i64::from(range.length) > entry.file_size
                || range.cardinality.is_some_and(|value| value < 0)
            {
                return Err(invalid("deletion-vector-declaration"));
            }
        }
    }
    Ok(())
}

fn hash_text(hash: &mut Sha256, value: &[u8]) {
    hash.update((value.len() as u64).to_le_bytes());
    hash.update(value);
}
fn hash_witness(hash: &mut Sha256, value: LocalSourceWitness) {
    for value in [value.device, value.inode, value.length] {
        hash.update(value.to_le_bytes());
    }
    for value in [
        value.modified_seconds,
        value.modified_nanoseconds,
        value.changed_seconds,
        value.changed_nanoseconds,
    ] {
        hash.update(value.to_le_bytes());
    }
}
fn revision(
    inspection: &Inspection,
    root_label: &Path,
    root: LocalSourceWitness,
    schema: LocalSourceWitness,
    snapshots: Option<LocalSourceWitness>,
    mut checkpoint: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<String, AdapterFailure> {
    let mut hash = Sha256::new();
    hash.update(b"prisena-paimon-metadata-source-v1\0");
    hash_text(&mut hash, root_label.as_os_str().as_bytes());
    for value in [root, schema] {
        hash.update(value.device.to_le_bytes());
        hash.update(value.inode.to_le_bytes());
    }
    if let Some(value) = snapshots {
        hash.update([1]);
        hash.update(value.device.to_le_bytes());
        hash.update(value.inode.to_le_bytes());
    } else {
        hash.update([0]);
    }
    if let Some(snapshot) = &inspection.snapshot {
        hash.update([1]);
        hash.update(snapshot.id.to_le_bytes());
        hash.update(snapshot.schema_id.to_le_bytes());
    } else {
        hash.update([0]);
        hash.update(inspection.schema().id.to_le_bytes());
    }
    for member in inspection
        .members
        .iter()
        .filter(|member| member.kind != MemberKind::LatestHint)
    {
        checkpoint()?;
        hash.update([member.kind.tag()]);
        hash_text(&mut hash, member.relative.as_bytes());
        hash_witness(&mut hash, member.witness);
        hash.update((member.bytes.len() as u64).to_le_bytes());
        for bytes in member.bytes.chunks(64 * 1024) {
            checkpoint()?;
            hash.update(bytes);
        }
    }
    for list in &inspection.lists {
        hash.update([list.role.tag()]);
        hash_text(
            &mut hash,
            inspection.members[list.member].relative.as_bytes(),
        );
        hash.update((list.entries.len() as u64).to_le_bytes());
    }
    for manifest in &inspection.manifests {
        hash.update([manifest.role.tag()]);
        hash_text(
            &mut hash,
            inspection.members[inspection.lists[manifest.list].member]
                .relative
                .as_bytes(),
        );
        hash_text(
            &mut hash,
            inspection.members[manifest.member].relative.as_bytes(),
        );
        for value in [
            manifest.list_entry,
            manifest.entries.start,
            manifest.entries.end,
        ] {
            hash.update((value as u64).to_le_bytes());
        }
    }
    checkpoint()?;
    Ok(format!("rev·paimon-metadata-v1·{:x}", hash.finalize()))
}

pub(super) fn capture(
    capture: TableInputCapture,
    context: &JobExecutionContext,
    runtime: &CaptureRuntime,
    root_label: &Path,
) -> Result<(Inspection, TableInputCapture), AdapterFailure> {
    let native = working_layout()?;
    let _scratch = runtime
        .reserve(ResourceDelta::default().working_bytes(native as u64))
        .map_err(super::capture_failure)?;
    let mut access = NativeAccess {
        capture,
        context,
        runtime,
    };
    let inspection = inspect(&mut access, root_label)?;
    Ok((inspection, access.capture))
}

// Independent retained audit. Arc payload/control ownership remains with SDK;
// only the inline Arc clone is part of Member's already-counted shell.
struct Audit(usize);
impl Audit {
    fn add(&mut self, bytes: usize) -> Result<(), AdapterFailure> {
        self.0 = self
            .0
            .checked_add(bytes)
            .filter(|value| *value <= SEMANTIC_RETAINED_QUOTE)
            .ok_or_else(|| budget("retained-audit"))?;
        Ok(())
    }
    fn vec<T>(&mut self, values: &Vec<T>) -> Result<(), AdapterFailure> {
        self.add(
            values
                .capacity()
                .checked_mul(size_of::<T>())
                .ok_or_else(|| budget("retained-audit"))?,
        )
    }
    fn string(&mut self, value: &String) -> Result<(), AdapterFailure> {
        self.add(value.capacity())
    }
    fn strings(&mut self, values: &Vec<String>) -> Result<(), AdapterFailure> {
        self.vec(values)?;
        for value in values {
            self.string(value)?;
        }
        Ok(())
    }
    fn optional_strings(&mut self, values: &Option<Vec<String>>) -> Result<(), AdapterFailure> {
        if let Some(values) = values {
            self.strings(values)?;
        }
        Ok(())
    }
    fn value(&mut self, value: &Value) -> Result<(), AdapterFailure> {
        match value {
            Value::String(value) => self.string(value)?,
            Value::Array(values) => {
                self.vec(values)?;
                for value in values {
                    self.value(value)?;
                }
            }
            Value::Object(values) => {
                self.add(256 + values.len() * MAP_ENTRY_QUOTE)?;
                for (key, value) in values {
                    self.string(key)?;
                    self.value(value)?;
                }
            }
            Value::Number(number) => {
                number_extent(number)?;
                self.add(128)?;
            }
            _ => (),
        }
        Ok(())
    }
    fn stats(&mut self, value: &Option<manifest::BinaryTableStats>) -> Result<(), AdapterFailure> {
        if let Some(value) = value {
            self.vec(&value.min_values)?;
            self.vec(&value.max_values)?;
            if let Some(counts) = &value.null_counts {
                self.vec(counts)?;
            }
        }
        Ok(())
    }
    fn entry(&mut self, value: &manifest::ManifestEntry) -> Result<(), AdapterFailure> {
        self.vec(&value.partition)?;
        let value = &value.file;
        self.string(&value.file_name)?;
        self.vec(&value.min_key)?;
        self.vec(&value.max_key)?;
        self.stats(&value.key_stats)?;
        self.stats(&value.value_stats)?;
        self.strings(&value.extra_files)?;
        if let Some(value) = &value.embedded_index {
            self.vec(value)?;
        }
        if let Some(value) = &value.external_path {
            self.string(value)?;
        }
        self.optional_strings(&value.value_stats_cols)?;
        self.optional_strings(&value.write_cols)?;
        if let Some(value) = &value.write_cols_sequences {
            self.vec(value)?;
        }
        Ok(())
    }
}

fn number_extent(number: &serde_json::Number) -> Result<(), AdapterFailure> {
    struct Length(usize);
    impl std::fmt::Write for Length {
        fn write_str(&mut self, value: &str) -> std::fmt::Result {
            self.0 = self
                .0
                .checked_add(value.len())
                .filter(|bytes| *bytes <= JSON_NUMBER_BYTES)
                .ok_or(std::fmt::Error)?;
            Ok(())
        }
    }
    // Display writes to a bounded counting sink: the audit itself never
    // constructs a potentially long temporary String to inspect a Number.
    write!(&mut Length(0), "{number}").map_err(|_| budget("json-number-layout"))
}
fn audit(value: &Inspection) -> Result<usize, AdapterFailure> {
    let mut audit = Audit(size_of_val(value));
    audit.string(&value.source_revision)?;
    audit.vec(&value.members)?;
    for member in &value.members {
        audit.string(&member.relative)?;
    }
    audit.vec(&value.schemas)?;
    for captured in &value.schemas {
        let schema = &captured.schema;
        audit.vec(&schema.fields)?;
        for field in &schema.fields {
            audit.string(&field.name)?;
            if let Some(value) = &field.description {
                audit.string(value)?;
            }
            match &field.logical_type {
                json::LogicalType::Scalar(value) => audit.string(value)?,
                json::LogicalType::Constructed(value) => audit.value(value)?,
            }
        }
        audit.strings(&schema.partition_keys)?;
        audit.strings(&schema.primary_keys)?;
        audit.add(schema.options.len() * MAP_ENTRY_QUOTE)?;
        for (key, value) in &schema.options {
            audit.string(key)?;
            audit.string(value)?;
        }
        if let Some(value) = &schema.comment {
            audit.string(value)?;
        }
    }
    if let Some(snapshot) = &value.snapshot {
        audit.string(&snapshot.base_manifest_list.name)?;
        audit.string(&snapshot.delta_manifest_list.name)?;
        if let Some(value) = &snapshot.changelog_manifest_list {
            audit.string(&value.name)?;
        }
        for value in [
            &snapshot.index_manifest,
            &snapshot.uuid,
            &snapshot.writer_version,
            &snapshot.statistics,
        ]
        .into_iter()
        .flatten()
        {
            audit.string(value)?;
        }
        audit.string(&snapshot.commit_user)?;
        audit.string(&snapshot.commit_kind)?;
        audit
            .add(snapshot.properties.len() * MAP_ENTRY_QUOTE + snapshot.log_offsets.len() * 128)?;
        for (key, value) in &snapshot.properties {
            audit.string(key)?;
            audit.string(value)?;
        }
    }
    audit.vec(&value.lists)?;
    for list in &value.lists {
        audit.vec(&list.entries)?;
        for entry in &list.entries {
            audit.string(&entry.file_name)?;
            audit.stats(&entry.partition_stats)?;
            audit.optional_strings(&entry.extra_files)?;
        }
    }
    audit.vec(&value.manifests)?;
    audit.vec(&value.entries)?;
    audit.vec(&value.changelog_entries)?;
    for entry in value.entries.iter().chain(&value.changelog_entries) {
        audit.entry(entry)?;
    }
    audit.vec(&value.indexes)?;
    for index in &value.indexes {
        audit.vec(&index.entries)?;
        for entry in &index.entries {
            audit.vec(&entry.partition)?;
            audit.string(&entry.index_type)?;
            audit.string(&entry.file_name)?;
            if let Some(value) = &entry.external_path {
                audit.string(value)?;
            }
            if let Some(ranges) = &entry.deletion_vector_ranges {
                audit.vec(ranges)?;
                for range in ranges.iter().flatten() {
                    audit.string(&range.data_file_name)?;
                }
            }
            if let Some(global) = &entry.global_index {
                if let Some(value) = &global.extra_field_ids {
                    audit.vec(value)?;
                }
                for value in [&global.index_meta, &global.source_meta]
                    .into_iter()
                    .flatten()
                {
                    audit.vec(value)?;
                }
            }
        }
    }
    audit.vec(&value.files.active_indices)?;
    audit.vec(&value.files.row_limitations)?;
    Ok(audit.0)
}

#[cfg(test)]
#[path = "input_tests.rs"]
mod tests;
