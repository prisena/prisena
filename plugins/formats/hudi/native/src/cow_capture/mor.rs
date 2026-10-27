//! Frozen MOR candidate MEMBERS only. No log/data read, framing, schema or rows.
//!
//! The original Host TableInputCapture owns every actual source and FD. This
//! private component returns data-only IDs/ordinals/observations plus original
//! working guards; caller must finish, cover/audit/seal/publish before retention.
use super::*;
use prisena_hudi::commit::mor::{self as decl, Declaration, WrittenMemberKind};
use prisena_hudi::timeline::{InstantAction, InstantState, TimelineNameDeclaration};
use std::ops::Range;

pub(crate) const MAX_GROUPS: usize = 32;
pub(crate) const MAX_LOGS: usize = 64;
pub(crate) const MAX_HELD: usize = MAX_GROUPS + MAX_LOGS;
pub(crate) const MAX_LOG_LENGTH: u64 = 8 * 1024 * 1024;
pub(crate) const MAX_TOTAL_LOG_LENGTH: u64 = 16 * 1024 * 1024;
const MAX_BASE_LENGTH: u64 = 64 * 1024 * 1024 * 1024;
const SEMANTIC_WORK: usize = 64 * 1024 * 1024;
const PROPERTIES_PATH: &str = ".hoodie/hoodie.properties";

#[derive(Clone, Debug)]
pub(crate) struct BaseOrigin {
    pub physical_ordinal: usize,
    pub metadata_member: TableMemberId,
    pub stat_source: Range<usize>,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct HeldCandidate {
    pub physical_ordinal: usize,
    pub base_physical_ordinal: usize,
    pub kind: WrittenMemberKind,
    pub member: TableMemberId,
    pub observed: LocalSourceWitness,
}
pub(crate) struct FrozenMorCandidate {
    pub latest_completed: String,
    pub physical: Vec<PhysicalEvidence>,
    pub origins: Vec<BaseOrigin>,
    pub held: Vec<HeldCandidate>,
    pub digest: [u8; 32],
}
impl FrozenMorCandidate {
    /// Inline shell belongs to the enclosing Session audit once. No source,
    /// Task, Job, runtime, callback, proof token or borrowed JSON is retained.
    pub fn heap_bytes(&self) -> Option<usize> {
        let mut n = self
            .latest_completed
            .capacity()
            .checked_add(
                self.physical
                    .capacity()
                    .checked_mul(size_of::<PhysicalEvidence>())?,
            )?
            .checked_add(
                self.origins
                    .capacity()
                    .checked_mul(size_of::<BaseOrigin>())?,
            )?
            .checked_add(
                self.held
                    .capacity()
                    .checked_mul(size_of::<HeldCandidate>())?,
            )?;
        for p in &self.physical {
            n = n.checked_add(p.relative.capacity())?;
        }
        Some(n)
    }
}
pub(crate) struct MorWorking {
    _tree: Option<CaptureReservation>,
    _native: Option<CaptureReservation>,
}
pub(crate) struct CapturedMor {
    // Candidate drops before original construction guards on every error/unwind.
    pub candidate: FrozenMorCandidate,
    pub working: MorWorking,
}
fn unavailable(axis: &'static str) -> AdapterFailure {
    AdapterFailure::new("hudiMorCandidateUnavailable", axis)
}
fn budget() -> AdapterFailure {
    AdapterFailure::new("hudiBudgetExceeded", "mor-candidate")
}
fn policy() -> decl::Limits {
    let mut l = decl::Limits::default();
    l.commit.json.max_input_bytes = timeline_capture::MAX_PAYLOAD_BYTES;
    l.commit.partitions = MAX_GROUPS;
    l.commit.writes = MAX_SELECTED;
    l.logs = MAX_SELECTED;
    l.logs_per_stat = MAX_LOGS;
    l.unadmitted_fields = MAX_SELECTED;
    l
}
fn native_quote() -> Result<u64, AdapterFailure> {
    array::<BaseOrigin>(MAX_GROUPS)
        .and_then(|n| n.checked_add(array::<HeldCandidate>(MAX_HELD)?))
        .and_then(|n| n.checked_add(32))
        .and_then(|n| {
            n.checked_add(size_of::<CapturedMor>() + size_of::<Sha256>() + size_of::<Work>())
        })
        .and_then(|n| u64::try_from(n).ok())
        .ok_or_else(budget)
}
struct Arenas {
    origins: Vec<BaseOrigin>,
    held: Vec<HeldCandidate>,
    latest: String,
    _original: CaptureReservation,
}
fn arenas(runtime: &CaptureRuntime, latest: &str) -> Result<Arenas, AdapterFailure> {
    if latest.is_empty() || latest.len() > 32 || !latest.bytes().all(|b| b.is_ascii_digit()) {
        return Err(unavailable("completed-instant"));
    }
    let original = runtime
        .reserve(ResourceDelta::default().working_bytes(native_quote()?))
        .map_err(crate::capture_failure)?;
    construct_arenas(latest, original)
}
// The only production caller validates `latest` and issues this exact original
// C reservation before entering. Keeping control issuance outside this narrow
// constructor also makes its three fallible native requests independently
// injectable; cold Runtime/Notify allocations remain a separate component.
fn construct_arenas(latest: &str, original: CaptureReservation) -> Result<Arenas, AdapterFailure> {
    let origins = reserve(MAX_GROUPS)?;
    let held = reserve(MAX_HELD)?;
    let mut value = String::new();
    value
        .try_reserve_exact(latest.len())
        .map_err(|_| budget())?;
    value.push_str(latest);
    if origins.capacity() > MAX_GROUPS || held.capacity() > MAX_HELD || value.capacity() > 32 {
        return Err(budget());
    }
    Ok(Arenas {
        origins,
        held,
        latest: value,
        _original: original,
    })
}
/// One named C component upper. SDK input/list/member/read/retained/error
/// reservations remain their actual original C, not a second allowance here.
/// Future Open must explicitly compose max(COW, MOR) plus its existing costs.
pub(crate) fn high_water_quote() -> Result<u64, AdapterFailure> {
    let props = prisena_hudi::properties_storage_quote(
        prisena_hudi::MAX_INPUT_BYTES,
        &prisena_hudi::PropertiesLimits::default(),
    )
    .map_err(|_| budget())?
    .peak_requested_bytes as u64;
    let json = decl::storage_quote::<()>(timeline_capture::MAX_PAYLOAD_BYTES, &policy())
        .map_err(|_| budget())?
        .peak_requested_bytes as u64;
    super::builder_quote()?
        .checked_add(native_quote()?)
        .and_then(|n| n.checked_add(props))
        .and_then(|n| n.checked_add(json))
        .and_then(|n| n.checked_add(timeline_capture::working_quote().ok()?))
        .ok_or_else(budget)
}
struct Work {
    used: usize,
}
impl Work {
    fn charge(
        &mut self,
        n: usize,
        check: &mut dyn FnMut() -> Result<(), AdapterFailure>,
    ) -> Result<(), AdapterFailure> {
        self.used = self
            .used
            .checked_add(n)
            .filter(|n| *n <= SEMANTIC_WORK)
            .ok_or_else(budget)?;
        check()
    }
    fn remaining(&self) -> usize {
        SEMANTIC_WORK - self.used
    }
}
fn decode_text<'b>(
    text: prisena_hudi::commit::Text<'_>,
    out: &'b mut [u8],
    w: &mut Work,
    check: &mut dyn FnMut() -> Result<(), AdapterFailure>,
) -> Result<&'b str, AdapterFailure> {
    w.charge(
        text.encoded()
            .len()
            .checked_add(text.decoded_len())
            .ok_or_else(budget)?,
        check,
    )?;
    let n = text.copy_into(out, &mut *check).map_err(|e| match e {
        prisena_json::JsonError::Interrupted(original) => original,
        _ => unavailable("declared-text"),
    })?;
    std::str::from_utf8(&out[..n]).map_err(|_| unavailable("declared-text"))
}
struct PhysicalName<'a> {
    kind: WrittenMemberKind,
    file_id: &'a str,
    base_instant: &'a str,
}
fn named<'a>(
    path: &'a str,
    w: &mut Work,
    check: &mut dyn FnMut() -> Result<(), AdapterFailure>,
) -> Result<(&'a str, PhysicalName<'a>), AdapterFailure> {
    w.charge(
        path.len()
            .checked_mul(9)
            .and_then(|n| n.checked_add(1))
            .ok_or_else(budget)?,
        check,
    )?;
    let (partition, basename) = path.rsplit_once('/').unwrap_or(("", path));
    use prisena_hudi::mor_parquet_declarations::{MemberName, member_name};
    let n = match member_name(basename).ok_or_else(|| unavailable("physical-name-profile"))? {
        MemberName::Base { file_id, instant } => PhysicalName {
            kind: WrittenMemberKind::Base,
            file_id,
            base_instant: instant,
        },
        MemberName::Log {
            file_id,
            base_instant,
            ..
        } => PhysicalName {
            kind: WrittenMemberKind::Log,
            file_id,
            base_instant,
        },
    };
    Ok((partition, n))
}
fn equal(
    a: &str,
    b: &str,
    w: &mut Work,
    check: &mut dyn FnMut() -> Result<(), AdapterFailure>,
) -> Result<bool, AdapterFailure> {
    w.charge(a.len().min(b.len()) + 1, check)?;
    Ok(a == b)
}
fn lookup(
    tree: &Tree,
    path: &str,
    w: &mut Work,
    check: &mut dyn FnMut() -> Result<(), AdapterFailure>,
) -> Result<usize, AdapterFailure> {
    for (ordinal, p) in tree.physical.iter().enumerate() {
        w.charge(1, check)?;
        if p.kind == LocalSourceEntryKind::File && equal(&p.relative, path, w, check)? {
            return Ok(ordinal);
        }
    }
    Err(unavailable("missing-declared-member"))
}
fn group(
    tree: &Tree,
    origins: &[BaseOrigin],
    partition: &str,
    file_id: &str,
    instant: &str,
    w: &mut Work,
    check: &mut dyn FnMut() -> Result<(), AdapterFailure>,
) -> Result<usize, AdapterFailure> {
    for g in origins {
        w.charge(1, check)?;
        let p = &tree.physical[g.physical_ordinal].relative;
        let (part, name) = named(p, w, check)?;
        if equal(part, partition, w, check)? && equal(name.file_id, file_id, w, check)? {
            if !equal(name.base_instant, instant, w, check)? {
                return Err(unavailable("multiple-base-instants"));
            }
            return Ok(g.physical_ordinal);
        }
    }
    Err(unavailable("missing-base-write-origin"))
}
fn declaration_failure(error: prisena_hudi::commit::Error<AdapterFailure>) -> AdapterFailure {
    use prisena_hudi::commit::Error;
    match error {
        Error::Interrupted(e) | Error::Json(prisena_json::JsonError::Interrupted(e)) => e,
        Error::Limit { .. }
        | Error::Allocation { .. }
        | Error::Policy
        | Error::Json(
            prisena_json::JsonError::Limit { .. } | prisena_json::JsonError::Allocation { .. },
        ) => budget(),
        Error::Shape { offset, .. }
        | Error::Conflict { offset, .. }
        | Error::UnsafePath { offset } => crate::offset_failure(
            "hudiMorCandidateUnavailable",
            "MOR declaration refused at original byte ",
            "",
            offset,
        ),
        _ => unavailable("metadata-json-profile"),
    }
}
fn completed<'a>(
    timeline: &'a ActiveTimeline,
    w: &mut Work,
    check: &mut dyn FnMut() -> Result<(), AdapterFailure>,
) -> Result<(prisena_hudi::timeline::TimelineNames<'a>, usize), AdapterFailure> {
    let names = timeline_capture::view(timeline, &mut *check)?;
    w.charge(names.stats().work_units as usize, check)?;
    let mut latest: Option<usize> = None;
    for (index, entry) in names.entries().iter().enumerate() {
        w.charge(1, check)?;
        let value = match entry.declaration() {
            TimelineNameDeclaration::Instant(v) => v,
            TimelineNameDeclaration::Other => {
                // Same finite non-instant control vocabulary as the COW source.
                let e = &timeline.entries[index];
                w.charge(e.name.len() + 1, check)?;
                let allowed = match e.kind {
                    LocalSourceEntryKind::Directory => matches!(
                        e.name.as_str(),
                        ".aux" | ".schema" | ".temp" | "archived" | "metadata"
                    ),
                    LocalSourceEntryKind::File => {
                        matches!(e.name.as_str(), "hoodie.properties" | ".DS_Store")
                            || e.name.ends_with(".crc")
                    }
                };
                if !allowed {
                    return Err(unavailable("unknown-active-control"));
                }
                continue;
            }
        };
        if value.action() != InstantAction::DeltaCommit || !value.matches_active_extension() {
            return Err(unavailable("delta-only-timeline"));
        }
        if value.state() == InstantState::Completed {
            let t = value.requested().as_str();
            if let Some(old) = latest {
                let TimelineNameDeclaration::Instant(prior) = names.entries()[old].declaration()
                else {
                    return Err(unavailable("timeline-invariant"));
                };
                w.charge(t.len().min(prior.requested().as_str().len()) + 1, check)?;
                if t > prior.requested().as_str() {
                    latest = Some(index);
                }
            } else {
                latest = Some(index);
            }
        }
        let mut found = false;
        for other in names.entries() {
            w.charge(1, check)?;
            if let TimelineNameDeclaration::Instant(other) = other.declaration()
                && equal(
                    value.requested().as_str(),
                    other.requested().as_str(),
                    w,
                    check,
                )?
                && other.state() == InstantState::Completed
            {
                found = true;
            }
        }
        if !found {
            return Err(unavailable("unresolved-pending-instant"));
        }
    }
    Ok((
        names,
        latest.ok_or_else(|| unavailable("no-completed-delta"))?,
    ))
}
/// One actual C capture. Caller must own the original error reservation and add
/// high_water_quote() before entering; this function reserves each real family
/// before construction and never creates a CaptureRuntime/source/Session itself.
pub(crate) fn capture(
    input: &mut TableInputCapture,
    properties_member: TableMemberId,
    timeline: &ActiveTimeline,
    runtime: &CaptureRuntime,
    caller: &mut dyn FnMut() -> Result<(), AdapterFailure>,
    observe: &mut dyn FnMut(CaptureStage),
) -> Result<CapturedMor, AdapterFailure> {
    let mut check = || {
        runtime.check_live().map_err(crate::capture_failure)?;
        caller()
    };
    check()?;
    // The fixed literal is observed through the SAME SDK input. Matching its
    // opaque ID authenticates the passed metadata ID without a new getter or
    // caller-provided source path/constructor.
    if input.observe_member(Path::new(PROPERTIES_PATH), &mut check)? != properties_member {
        return Err(changed());
    }
    let properties_observed = input.member_witness(properties_member)?;
    let mut w = Work { used: 0 };
    let mut digest = Sha256::new();
    digest.update(b"prisena-hudi-mor-candidate-members-v1\0");
    {
        let bytes = input.metadata_bytes(properties_member)?;
        let limits = prisena_hudi::PropertiesLimits::default();
        let quote =
            prisena_hudi::properties_storage_quote(bytes.len(), &limits).map_err(|_| budget())?;
        let _original = runtime
            .reserve(ResourceDelta::default().working_bytes(quote.peak_requested_bytes as u64))
            .map_err(crate::capture_failure)?;
        let properties = prisena_hudi::inspect_properties(bytes, &limits, &mut check)
            .map_err(crate::leaf_failure)?;
        let stats = properties.stats();
        let lookup_work = stats
            .decoded_bytes
            .checked_add(stats.occurrences)
            .and_then(|n| n.checked_mul(16))
            .ok_or_else(budget)?;
        w.charge(
            (stats.work_steps as usize)
                .checked_add(lookup_work)
                .ok_or_else(budget)?,
            &mut check,
        )?;
        for (key, value) in [
            ("hoodie.table.version", "6"),
            ("hoodie.timeline.layout.version", "1"),
            ("hoodie.table.type", "MERGE_ON_READ"),
        ] {
            w.charge(key.len() + value.len() + 1, &mut check)?;
            if properties.get(key) != Some(value) {
                return Err(unavailable("v6-layout1-mor"));
            }
        }
        if properties
            .get("hoodie.table.base.file.format")
            .is_some_and(|v| v != "PARQUET")
            || properties
                .get("hoodie.archivelog.folder")
                .is_some_and(|v| v != "archived")
            || properties
                .get("hoodie.bootstrap.base.path")
                .is_some_and(|v| !v.is_empty())
            || properties
                .get("hoodie.datasource.write.drop.partition.columns")
                .is_some_and(|v| v != "false")
        {
            return Err(unavailable("properties-profile"));
        }
        w.charge(bytes.len() + 1, &mut check)?;
        digest.update(bytes.as_ref());
    }
    if timeline.scope != timeline_capture::Scope::Captured
        || timeline.profile != Some(prisena_hudi::timeline::TimelineProfile::Table6Layout1)
        || timeline.directory != ".hoodie"
    {
        return Err(unavailable("complete-v6-active-namespace"));
    }
    if timeline
        .entries
        .iter()
        .find(|p| p.name == "archived")
        .is_none_or(|p| p.kind != LocalSourceEntryKind::Directory)
    {
        return Err(unavailable("fixed-archive-directory"));
    }
    let _timeline_original = runtime
        .reserve(ResourceDelta::default().working_bytes(timeline_capture::working_quote()?))
        .map_err(crate::capture_failure)?;
    let (names, latest_ordinal) = completed(timeline, &mut w, &mut check)?;
    let TimelineNameDeclaration::Instant(latest_name) =
        names.entries()[latest_ordinal].declaration()
    else {
        return Err(unavailable("timeline-invariant"));
    };
    let latest_text = latest_name.requested().as_str();
    // Declare the original owner BEFORE every covered payload. On any later
    // Err/cancel/unwind, payload locals drop before this owner refunds real C.
    let mut working = MorWorking {
        _tree: None,
        _native: None,
    };
    let (mut tree, tree_original) = begin(runtime)?;
    // No fallible operation or caller checkpoint may precede this move.
    working._tree = Some(tree_original);
    digest.update(timeline.digest);
    if !discover(input, timeline, &mut tree, &mut digest, &mut check)? {
        return Err(unavailable("nonempty-archive"));
    }
    observe(CaptureStage::DiscoveryComplete);
    check()?;
    let Arenas {
        mut origins,
        mut held,
        latest: latest_completed,
        _original: native_original,
    } = arenas(runtime, latest_text)?;
    // The arena payloads are later locals; retain their original C in the same
    // earlier owner before another checkpoint or fallible operation.
    working._native = Some(native_original);
    // First associate all ordinary BaseWrite declarations; log stats' repeated
    // baseFile references are not BaseWrites. The same physical path is deduped.
    // Different base paths for one group are explicitly outside this first profile.
    for phase in 0..2 {
        for (ordinal, name) in names.entries().iter().enumerate() {
            w.charge(1, &mut check)?;
            let TimelineNameDeclaration::Instant(instant) = name.declaration() else {
                continue;
            };
            if instant.state() != InstantState::Completed {
                continue;
            }
            let member = timeline.entries[ordinal]
                .payload
                .ok_or_else(|| unavailable("missing-completed-json"))?;
            let bytes = input.metadata_bytes(member)?;
            let mut limits = policy();
            limits.commit.work_steps = limits.commit.work_steps.min(w.remaining());
            limits.commit.json.max_work_steps =
                limits.commit.json.max_work_steps.min(w.remaining());
            let quote = decl::storage_quote::<()>(bytes.len(), &limits).map_err(|_| budget())?;
            let _json_original = runtime
                .reserve(ResourceDelta::default().working_bytes(quote.peak_requested_bytes as u64))
                .map_err(crate::capture_failure)?;
            let declarations =
                decl::decode(bytes, instant.requested().as_str(), limits, &mut check)
                    .map_err(declaration_failure)?;
            w.charge(declarations.stats.work_steps, &mut check)?;
            if !declarations.unadmitted_fields.is_empty() {
                return Err(unavailable("unadmitted-json-semantics"));
            }
            for stat in &declarations.writes {
                w.charge(1, &mut check)?;
                let mut pb = [0; 4096];
                let path = decode_text(stat.path, &mut pb, &mut w, &mut check)?;
                let (partition, file) = named(path, &mut w, &mut check)?;
                if phase == 0 && stat.kind == WrittenMemberKind::Base {
                    let physical_ordinal = lookup(&tree, path, &mut w, &mut check)?;
                    if tree.physical[physical_ordinal].witness.length > MAX_BASE_LENGTH {
                        return Err(unavailable("base-observed-length"));
                    }
                    let mut duplicate = false;
                    for old in &origins {
                        w.charge(1, &mut check)?;
                        if old.physical_ordinal == physical_ordinal {
                            duplicate = true;
                            continue;
                        }
                        let (old_partition, old_name) = named(
                            &tree.physical[old.physical_ordinal].relative,
                            &mut w,
                            &mut check,
                        )?;
                        if equal(partition, old_partition, &mut w, &mut check)?
                            && equal(file.file_id, old_name.file_id, &mut w, &mut check)?
                        {
                            return Err(unavailable("multiple-base-paths-for-group"));
                        }
                    }
                    if !duplicate {
                        if origins.len() == MAX_GROUPS {
                            return Err(budget());
                        }
                        push(
                            &mut origins,
                            BaseOrigin {
                                physical_ordinal,
                                metadata_member: member,
                                stat_source: stat.source.range.clone(),
                            },
                        )?;
                    }
                } else if phase == 1 && stat.kind == WrittenMemberKind::Log {
                    let base = group(
                        &tree,
                        &origins,
                        partition,
                        file.file_id,
                        file.base_instant,
                        &mut w,
                        &mut check,
                    )?;
                    let Some(base_file) = stat.base_file.value() else {
                        return Err(unavailable("log-only-base-unadmitted"));
                    };
                    let mut bb = [0; 512];
                    let base_name = decode_text(*base_file, &mut bb, &mut w, &mut check)?;
                    let actual = tree.physical[base]
                        .relative
                        .rsplit('/')
                        .next()
                        .ok_or_else(|| unavailable("base-name"))?;
                    if base_name.is_empty() || !equal(base_name, actual, &mut w, &mut check)? {
                        return Err(unavailable("base-file-origin-mismatch"));
                    }
                    let Declaration::Value { value: refs, .. } = &stat.log_files else {
                        return Err(unavailable("log-reference-array"));
                    };
                    // Declared references must exist, but never select the complete
                    // namespace. The later physical loop captures potential extras.
                    for log in &declarations.log_files[refs.clone()] {
                        w.charge(1, &mut check)?;
                        let mut lb = [0; 512];
                        let base = decode_text(log.basename, &mut lb, &mut w, &mut check)?;
                        let mut full = [0; 4096];
                        let n = partition.len() + usize::from(!partition.is_empty()) + base.len();
                        if n > full.len() {
                            return Err(budget());
                        }
                        w.charge(n + 1, &mut check)?;
                        full[..partition.len()].copy_from_slice(partition.as_bytes());
                        let mut at = partition.len();
                        if at != 0 {
                            full[at] = b'/';
                            at += 1;
                        }
                        full[at..n].copy_from_slice(base.as_bytes());
                        let path = std::str::from_utf8(&full[..n])
                            .map_err(|_| unavailable("declared-path"))?;
                        let _ = lookup(&tree, path, &mut w, &mut check)?;
                    }
                }
            }
        }
    }
    if origins.is_empty() {
        return Err(unavailable("no-known-base-write"));
    }
    let mut logs = 0usize;
    let mut log_bytes = 0u64;
    for (physical_ordinal, physical) in tree.physical.iter().enumerate() {
        w.charge(
            physical
                .relative
                .len()
                .checked_mul(3)
                .and_then(|n| n.checked_add(1))
                .ok_or_else(budget)?,
            &mut check,
        )?;
        if physical.kind == LocalSourceEntryKind::File
            && physical.relative.starts_with(".hoodie/.aux/.bootstrap/")
        {
            return Err(unavailable("bootstrap-index-members"));
        }
        if physical.kind == LocalSourceEntryKind::Directory
            || physical.relative.starts_with(".hoodie/")
        {
            continue;
        }
        let basename = physical
            .relative
            .rsplit('/')
            .next()
            .ok_or_else(|| unavailable("physical-name"))?;
        if matches!(basename, ".DS_Store" | ".hoodie_partition_metadata")
            || basename.ends_with(".crc")
        {
            continue;
        }
        let (partition, name) = named(&physical.relative, &mut w, &mut check)?;
        let base_physical_ordinal = group(
            &tree,
            &origins,
            partition,
            name.file_id,
            name.base_instant,
            &mut w,
            &mut check,
        )?;
        match name.kind {
            WrittenMemberKind::Base if base_physical_ordinal != physical_ordinal => {
                return Err(unavailable("unexplained-base-member"));
            }
            WrittenMemberKind::Base => {}
            WrittenMemberKind::Log => {
                logs += 1;
                if logs > MAX_LOGS
                    || physical.witness.length == 0
                    || physical.witness.length > MAX_LOG_LENGTH
                {
                    return Err(unavailable("log-observed-length-count"));
                }
                log_bytes = log_bytes
                    .checked_add(physical.witness.length)
                    .filter(|n| *n <= MAX_TOTAL_LOG_LENGTH)
                    .ok_or_else(budget)?;
            }
        }
        if physical.witness.device == properties_observed.device
            && physical.witness.inode == properties_observed.inode
        {
            return Err(unavailable("metadata-data-alias"));
        }
        for metadata in &timeline.entries {
            w.charge(1, &mut check)?;
            if metadata.kind == LocalSourceEntryKind::File
                && metadata.witness.device == physical.witness.device
                && metadata.witness.inode == physical.witness.inode
            {
                return Err(unavailable("metadata-data-alias"));
            }
        }
        for prior in &held {
            w.charge(1, &mut check)?;
            if prior.observed.device == physical.witness.device
                && prior.observed.inode == physical.witness.inode
            {
                return Err(unavailable("aliased-candidate-member"));
            }
        }
        observe(CaptureStage::BeforeSelected(held.len()));
        check()?;
        let member = input.observe_member(Path::new(&physical.relative), &mut check)?;
        if input.member_witness(member)? != physical.witness {
            return Err(changed());
        }
        push(
            &mut held,
            HeldCandidate {
                physical_ordinal,
                base_physical_ordinal,
                kind: name.kind,
                member,
                observed: physical.witness,
            },
        )?;
        hash_text(&mut digest, &physical.relative);
        hash_witness(&mut digest, physical.witness);
        digest.update((base_physical_ordinal as u64).to_le_bytes());
    }
    w.charge(latest_completed.len() + 1, &mut check)?;
    hash_text(&mut digest, &latest_completed);
    for origin in &origins {
        w.charge(1, &mut check)?;
        digest.update((origin.physical_ordinal as u64).to_le_bytes());
        digest.update((origin.stat_source.start as u64).to_le_bytes());
        digest.update((origin.stat_source.end as u64).to_le_bytes());
    }
    check()?;
    let candidate = FrozenMorCandidate {
        latest_completed,
        physical: tree.physical,
        origins,
        held,
        digest: digest.finalize().into(),
    };
    candidate.heap_bytes().ok_or_else(budget)?;
    Ok(CapturedMor { candidate, working })
}
#[cfg(test)]
#[path = "mor_tests.rs"]
mod tests;

/// Real native payload/guard constructors for OWNERSHIP unit drafts only.
/// No TableInputCapture/member ID/Job/source witness authority is constructed.
#[cfg(test)]
pub(crate) fn ownership_fixture(runtime: &CaptureRuntime) -> Result<CapturedMor, AdapterFailure> {
    let mut working = MorWorking {
        _tree: None,
        _native: None,
    };
    let (mut tree, original) = begin(runtime)?;
    working._tree = Some(original);
    let entry = LocalSourceDirectoryEntry {
        name: String::new(),
        kind: LocalSourceEntryKind::File,
        witness: LocalSourceWitness {
            device: 1,
            inode: 2,
            length: 3,
            modified_seconds: 4,
            modified_nanoseconds: 5,
            changed_seconds: 6,
            changed_nanoseconds: 7,
        },
    };
    tree.append_name("10", "owned-base", &entry, &mut || Ok(()))?;
    let Arenas {
        origins,
        held,
        latest,
        _original: native_original,
    } = arenas(runtime, "1")?;
    working._native = Some(native_original);
    Ok(CapturedMor {
        candidate: FrozenMorCandidate {
            latest_completed: latest,
            physical: tree.physical,
            origins,
            held,
            digest: [7; 32],
        },
        working,
    })
}
