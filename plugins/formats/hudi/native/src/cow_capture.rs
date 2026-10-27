//! Actual bounded source capture and held-member binding for the narrow v6 COW leaf.
//! No schema/physical reader, rows, Query funding or process-only proof is created.
use crate::timeline_capture::{self, ActiveTimeline};
use prisena_capture::{CaptureReservation, CaptureRuntime, ResourceDelta};
use prisena_format_worker_runtime::{
    AdapterFailure, LocalSourceDirectory, LocalSourceDirectoryEntry, LocalSourceEntryKind,
    LocalSourceWitness,
};
use prisena_hudi::{PropertiesInspection, cow_selection as cow};
use prisena_plugin_sdk::local_table::{ObservationVerification, TableInputCapture, TableMemberId};
use sha2::{Digest, Sha256};
use std::{alloc::Layout, mem::size_of, path::Path};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureStage {
    DiscoveryComplete,
    BeforeSelected(usize),
    BeforeFinish,
    AfterFinish,
}

pub(super) const MAX_PHYSICAL: usize = 512;
pub(super) const MAX_DIRECTORIES: usize = 32;
pub(super) const MAX_SELECTED: usize = 128;
pub(super) const MAX_PATH_BYTES: usize = 128 * 1024;
pub(super) const MAX_DEPTH: usize = 8;
pub(super) const MAX_MEMBERS: usize = 1 + timeline_capture::MAX_ENTRIES + MAX_SELECTED;
pub(super) const MAX_DESCRIPTORS: usize = 1 + MAX_MEMBERS + 4;
pub(super) const MAX_RAW_ENTRIES: usize = MAX_PHYSICAL + 2 * MAX_DIRECTORIES;
pub(super) const MAX_OBSERVATIONS: usize = MAX_MEMBERS + MAX_DIRECTORIES + MAX_PHYSICAL;
pub(super) const HEAP_CEILING: usize = 16 * 1024 * 1024;
const NATIVE_WORK: usize = 8 * 1024 * 1024;

pub(super) struct PhysicalEvidence {
    pub relative: String,
    pub kind: LocalSourceEntryKind,
    pub witness: LocalSourceWitness,
}
pub(super) struct FrozenCowRecipe {
    pub selection: cow::OwnedSelection,
    pub physical: Vec<PhysicalEvidence>,
    pub selected_members: Vec<TableMemberId>,
    pub digest: [u8; 32],
}
// Keep the arena inline: another Box would add a constructor and lifetime owner.
// The actual enclosing Session shell is independently audited once.
#[allow(clippy::large_enum_variant)]
pub(super) enum CowScope {
    MetadataOnly {
        reason: &'static str,
        observed_digest: Option<[u8; 32]>,
    },
    Frozen(FrozenCowRecipe),
}
impl CowScope {
    pub fn heap_bytes(&self) -> Option<usize> {
        match self {
            Self::MetadataOnly { .. } => Some(0),
            Self::Frozen(recipe) => recipe.physical.iter().try_fold(
                recipe
                    .physical
                    .capacity()
                    .checked_mul(size_of::<PhysicalEvidence>())?
                    .checked_add(
                        recipe
                            .selected_members
                            .capacity()
                            .checked_mul(size_of::<TableMemberId>())?,
                    )?
                    .checked_add(recipe.selection.retained_heap_bytes().ok()?)?,
                |sum, p| sum.checked_add(p.relative.capacity()),
            ),
        }
    }
}
// Original guards remain outside the retained Session and drain before seal.
pub(super) struct CowWorking {
    _builder: Option<CaptureReservation>,
    _selection: Option<CaptureReservation>,
}
pub(super) struct CapturedCow {
    pub scope: CowScope,
    pub working: CowWorking,
}
fn metadata(
    reason: &'static str,
    working: CowWorking,
    observed_digest: Option<[u8; 32]>,
) -> CapturedCow {
    CapturedCow {
        scope: CowScope::MetadataOnly {
            reason,
            observed_digest,
        },
        working,
    }
}
fn refused(reason: &'static str) -> AdapterFailure {
    super::failure("hudiCowCaptureRefused", reason)
}
fn budget() -> AdapterFailure {
    super::failure(
        "hudiBudgetExceeded",
        "COW source construction exceeds its finite allowance",
    )
}
fn changed() -> AdapterFailure {
    AdapterFailure::new("sourceChanged", "hudi-cow-recipe")
}
fn array<T>(n: usize) -> Option<usize> {
    Layout::array::<T>(n).ok().map(|v| v.size())
}
pub(super) fn builder_quote() -> Result<u64, AdapterFailure> {
    let terms = [
        array::<PhysicalEvidence>(MAX_PHYSICAL),
        Some(MAX_PATH_BYTES),
        array::<usize>(MAX_DIRECTORIES),
        array::<cow::Member<'_>>(timeline_capture::MAX_ENTRIES),
        array::<cow::Member<'_>>(MAX_PHYSICAL),
        array::<TableMemberId>(MAX_SELECTED),
        Some(size_of::<CapturedCow>() + size_of::<Tree>() + size_of::<Sha256>()),
    ];
    terms
        .into_iter()
        .try_fold(0usize, |n, v| n.checked_add(v?))
        .and_then(|n| u64::try_from(n).ok())
        .ok_or_else(budget)
}
pub(super) fn high_water_quote() -> Result<u64, AdapterFailure> {
    builder_quote()?
        .checked_add(HEAP_CEILING as u64)
        .ok_or_else(budget)
}
fn limits() -> cow::Limits {
    cow::Limits {
        active_entries: timeline_capture::MAX_ENTRIES,
        physical_members: MAX_PHYSICAL,
        metadata_bytes: prisena_hudi::MAX_INPUT_BYTES + timeline_capture::MAX_PAYLOAD_TOTAL,
        groups: MAX_SELECTED,
        writes: 512,
        replacements: 512,
        path_bytes: MAX_PATH_BYTES + timeline_capture::MAX_NAME_TOTAL,
        requested_heap_bytes: HEAP_CEILING,
        ..Default::default()
    }
}
fn reserve<T>(count: usize) -> Result<Vec<T>, AdapterFailure> {
    let mut v = Vec::new();
    v.try_reserve_exact(count).map_err(|_| budget())?;
    Ok(v)
}
fn push<T>(v: &mut Vec<T>, value: T) -> Result<(), AdapterFailure> {
    if v.len() == v.capacity() {
        return Err(budget());
    }
    v.push(value);
    Ok(())
}
fn hash_text(h: &mut Sha256, s: &str) {
    h.update((s.len() as u64).to_le_bytes());
    h.update(s.as_bytes());
}
fn hash_witness(h: &mut Sha256, w: LocalSourceWitness) {
    for n in [
        w.device,
        w.inode,
        w.length,
        w.modified_seconds as u64,
        w.modified_nanoseconds as u64,
        w.changed_seconds as u64,
        w.changed_nanoseconds as u64,
    ] {
        h.update(n.to_le_bytes());
    }
}
fn hash_entry(h: &mut Sha256, p: &PhysicalEvidence) {
    hash_text(h, &p.relative);
    h.update([match p.kind {
        LocalSourceEntryKind::File => 0,
        LocalSourceEntryKind::Directory => 1,
    }]);
    hash_witness(h, p.witness);
}
fn hash_namespace(
    hash: &mut Sha256,
    parent: &str,
    listing: &prisena_format_worker_runtime::LocalSourceDirectoryListing,
    tree: &mut Tree,
    check: &mut dyn FnMut() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    tree.charge(parent.len() + 1)?;
    hash_text(hash, parent);
    hash_witness(hash, listing.witness);
    hash.update((listing.entries.len() as u64).to_le_bytes());
    for entry in &listing.entries {
        check()?;
        tree.charge(8 * entry.name.len() + 1)?;
        hash_text(hash, &entry.name);
        hash.update([match entry.kind {
            LocalSourceEntryKind::File => 0,
            LocalSourceEntryKind::Directory => 1,
        }]);
        hash_witness(hash, entry.witness);
    }
    Ok(())
}
struct Tree {
    physical: Vec<PhysicalEvidence>,
    directories: Vec<usize>,
    path_bytes: usize,
    work: usize,
}
impl Tree {
    fn new() -> Result<Self, AdapterFailure> {
        Ok(Self {
            physical: reserve(MAX_PHYSICAL)?,
            directories: reserve(MAX_DIRECTORIES)?,
            path_bytes: 0,
            work: 0,
        })
    }
    fn charge(&mut self, n: usize) -> Result<(), AdapterFailure> {
        self.work = self
            .work
            .checked_add(n)
            .filter(|n| *n <= NATIVE_WORK)
            .ok_or_else(budget)?;
        Ok(())
    }
    fn append(
        &mut self,
        parent: &str,
        source: &LocalSourceDirectoryEntry,
        check: &mut dyn FnMut() -> Result<(), AdapterFailure>,
    ) -> Result<(), AdapterFailure> {
        self.append_name(parent, &source.name, source, check)
    }
    fn append_name(
        &mut self,
        parent: &str,
        name: &str,
        source: &LocalSourceDirectoryEntry,
        check: &mut dyn FnMut() -> Result<(), AdapterFailure>,
    ) -> Result<(), AdapterFailure> {
        check()?;
        let length = parent
            .len()
            .checked_add(usize::from(!parent.is_empty()))
            .and_then(|n| n.checked_add(name.len()))
            .ok_or_else(budget)?;
        self.charge(8 * length + 1)?;
        let depth = parent.split('/').filter(|s| !s.is_empty()).count() + 1;
        if length > 4096
            || depth > MAX_DEPTH
            || self.physical.len() == MAX_PHYSICAL
            || self
                .path_bytes
                .checked_add(length)
                .is_none_or(|n| n > MAX_PATH_BYTES)
        {
            return Err(budget());
        }
        // Root itself is the additional listing, outside this queue.
        if source.kind == LocalSourceEntryKind::Directory
            && self.directories.len() == MAX_DIRECTORIES - 1
        {
            return Err(budget());
        }
        let mut relative = String::new();
        relative.try_reserve_exact(length).map_err(|_| budget())?;
        relative.push_str(parent);
        if !parent.is_empty() {
            relative.push('/')
        }
        relative.push_str(name);
        if relative.capacity() != length {
            return Err(budget());
        }
        self.path_bytes += relative.capacity();
        if source.kind == LocalSourceEntryKind::Directory {
            push(&mut self.directories, self.physical.len())?;
        }
        push(
            &mut self.physical,
            PhysicalEvidence {
                relative,
                kind: source.kind,
                witness: source.witness,
            },
        )
    }
}
fn kind(k: LocalSourceEntryKind) -> cow::Kind {
    match k {
        LocalSourceEntryKind::File => cow::Kind::File,
        LocalSourceEntryKind::Directory => cow::Kind::Directory,
    }
}
fn semantic(error: cow::Error<()>) -> Result<&'static str, AdapterFailure> {
    match error {
        cow::Error::Quote(_) | cow::Error::Limit(_) | cow::Error::Allocation => Err(budget()),
        cow::Error::Unsupported(reason)
        | cow::Error::Incomplete(reason)
        | cow::Error::Conflict(reason) => Ok(reason),
        cow::Error::MissingPayload(_) => Ok("Required completed metadata payload was not captured"),
        cow::Error::MissingSelected(_) => {
            Ok("A selected current base is missing; no older-file fallback is allowed")
        }
        cow::Error::UnexplainedPhysical(_) | cow::Error::InvalidPhysical(_) => {
            Ok("The complete tree contains an unexplained or unsupported physical member")
        }
        cow::Error::Commit { .. } => {
            Ok("Completed commit declarations are malformed or outside the supported COW profile")
        }
        cow::Error::Properties(_) | cow::Error::Timeline(_) => {
            Ok("Captured declarations do not qualify for the supported COW profile")
        }
        cow::Error::Interrupted(()) => Err(refused(
            "COW checkpoint failed without its original failure",
        )),
    }
}

fn begin(runtime: &CaptureRuntime) -> Result<(Tree, CaptureReservation), AdapterFailure> {
    let reservation = runtime
        .reserve(ResourceDelta::default().working_bytes(builder_quote()?))
        .map_err(super::capture_failure)?;
    let tree = Tree::new()?;
    Ok((tree, reservation))
}

fn select_original(
    input: cow::Input<'_>,
    check: &mut dyn FnMut() -> Result<(), AdapterFailure>,
) -> Result<Result<cow::OwnedSelection, cow::Error<()>>, AdapterFailure> {
    let mut original = None;
    let result = cow::select(input, limits(), || match check() {
        Ok(()) => Ok(()),
        Err(error) => {
            original = Some(error);
            Err(())
        }
    });
    if let Some(error) = original {
        return Err(error);
    }
    Ok(result)
}

// Shared actual descriptor-relative Discovery tree. Caller retains the original
// begin() C reservation; false means the actually Required archive was nonempty.
fn discover(
    input: &mut TableInputCapture,
    timeline: &ActiveTimeline,
    tree: &mut Tree,
    hash: &mut Sha256,
    check: &mut dyn FnMut() -> Result<(), AdapterFailure>,
) -> Result<bool, AdapterFailure> {
    let root = input.list(
        LocalSourceDirectory::Root,
        ObservationVerification::Discovery,
        &mut *check,
    )?;
    hash_namespace(hash, "", root, tree, &mut *check)?;
    for entry in &root.entries {
        tree.append("", entry, &mut *check)?;
    }
    let metadata_parent = tree
        .physical
        .iter()
        .find(|p| p.relative == ".hoodie")
        .ok_or_else(changed)?;
    if metadata_parent.kind != LocalSourceEntryKind::Directory
        || Some(metadata_parent.witness) != timeline.namespace_witness
    {
        return Err(changed());
    }
    let mut cursor = 0;
    let mut archive_empty = false;
    while cursor < tree.directories.len() {
        check()?;
        let ordinal = tree.directories[cursor];
        cursor += 1;
        // Stack copy permits guarded Vec writes without self-borrows or a heap path clone.
        let mut name = [0u8; 4096];
        let n = tree.physical[ordinal].relative.len();
        tree.charge(n)?;
        name[..n].copy_from_slice(tree.physical[ordinal].relative.as_bytes());
        let relative = std::str::from_utf8(&name[..n]).map_err(|_| changed())?;
        hash_text(hash, relative);
        hash_witness(hash, tree.physical[ordinal].witness);
        if relative == ".hoodie" {
            for entry in &timeline.entries {
                let source = LocalSourceDirectoryEntry {
                    name: String::new(),
                    kind: entry.kind,
                    witness: entry.witness,
                };
                // Borrow the captured name; no temporary owned String is constructed.
                tree.append_name(relative, &entry.name, &source, &mut *check)?;
            }
        } else {
            let role = if relative == cow::ARCHIVE_DIRECTORY {
                ObservationVerification::Required
            } else {
                ObservationVerification::Discovery
            };
            let listing = input.list(
                LocalSourceDirectory::Descendant(Path::new(relative)),
                role,
                &mut *check,
            )?;
            hash_namespace(hash, relative, listing, tree, &mut *check)?;
            if listing.witness != tree.physical[ordinal].witness {
                return Err(changed());
            }
            if relative == cow::ARCHIVE_DIRECTORY {
                if !listing.entries.is_empty() {
                    return Ok(false);
                }
                archive_empty = true;
            }
            for entry in &listing.entries {
                tree.append(relative, entry, &mut *check)?;
            }
        }
    }
    if !archive_empty {
        return Err(changed());
    }
    for entry in &tree.physical {
        check()?;
        hash_entry(hash, entry);
    }
    Ok(true)
}

pub(super) fn capture(
    input: &mut TableInputCapture,
    properties: &[u8],
    inspection: &PropertiesInspection,
    timeline: &ActiveTimeline,
    runtime: &CaptureRuntime,
    caller: &mut dyn FnMut() -> Result<(), AdapterFailure>,
    observe: &mut dyn FnMut(CaptureStage),
) -> Result<CapturedCow, AdapterFailure> {
    let mut check = || {
        runtime.check_live().map_err(super::capture_failure)?;
        caller()
    };
    check()?;
    let mut working = CowWorking {
        _builder: None,
        _selection: None,
    };
    if inspection.get("hoodie.table.version") != Some("6")
        || inspection.get("hoodie.timeline.layout.version") != Some("1")
        || inspection.get("hoodie.table.type") != Some("COPY_ON_WRITE")
    {
        return Ok(metadata(
            "Frozen recipes currently require declared v6/layout1 Copy-on-Write",
            working,
            None,
        ));
    }
    if timeline.scope != timeline_capture::Scope::Captured || timeline.directory != ".hoodie" {
        return Ok(metadata(
            "No complete v6 active namespace was captured",
            working,
            None,
        ));
    }
    match timeline.entries.iter().find(|p| p.name == "archived") {
        None => {
            return Ok(metadata(
                "The fixed .hoodie/archived directory was not observed",
                working,
                None,
            ));
        }
        Some(p) if p.kind != LocalSourceEntryKind::Directory => {
            return Ok(metadata(
                "The fixed .hoodie/archived member is not a directory",
                working,
                None,
            ));
        }
        _ => {}
    }
    let (mut tree, original_builder) = begin(runtime)?;
    working._builder = Some(original_builder);
    let mut hash = Sha256::new();
    hash.update(b"prisena-hudi-cow-source-recipe-v1\0");
    hash.update(timeline.digest);
    if !discover(input, timeline, &mut tree, &mut hash, &mut check)? {
        return Ok(metadata(
            "Archived records require separate history admission",
            working,
            Some(hash.finalize().into()),
        ));
    }
    observe(CaptureStage::DiscoveryComplete);
    check()?;
    let selection = {
        let mut active = reserve(timeline.entries.len())?;
        for entry in &timeline.entries {
            check()?;
            push(
                &mut active,
                cow::Member {
                    name: &entry.name,
                    kind: kind(entry.kind),
                    bytes: entry.witness.length,
                    payload: entry
                        .payload
                        .map(|id| input.metadata_bytes(id).map(|b| b.as_ref()))
                        .transpose()?,
                },
            )?;
        }
        let mut physical = reserve(tree.physical.len())?;
        for p in &tree.physical {
            check()?;
            push(
                &mut physical,
                cow::Member {
                    name: &p.relative,
                    kind: kind(p.kind),
                    bytes: p.witness.length,
                    payload: None,
                },
            )?;
        }
        let declaration = cow::Input {
            properties,
            active: cow::Namespace {
                directory: ".hoodie",
                members: &active,
                truncated: false,
            },
            archive: cow::Namespace {
                directory: cow::ARCHIVE_DIRECTORY,
                members: &[],
                truncated: false,
            },
            physical: cow::PhysicalInventory {
                members: &physical,
                truncated: false,
            },
        };
        let q = cow::quote(declaration, limits()).map_err(|_| budget())?;
        working._selection = Some(
            runtime
                .reserve(ResourceDelta::default().working_bytes(q.peak_requested_bytes as u64))
                .map_err(super::capture_failure)?,
        );
        // Keep the one original failure outside private generic nesting, without a clone or conversion.
        match select_original(declaration, &mut check)? {
            Ok(selection) => selection,
            Err(error) => {
                return Ok(metadata(
                    semantic(error)?,
                    working,
                    Some(hash.finalize().into()),
                ));
            }
        }
    };
    let mut selected_members = reserve(selection.selected().len())?;
    for (ordinal, selected) in selection.selected().iter().enumerate() {
        observe(CaptureStage::BeforeSelected(ordinal));
        check()?;
        let p = tree
            .physical
            .get(selected.physical_ordinal)
            .ok_or_else(changed)?;
        let id = input.observe_member(Path::new(&p.relative), &mut check)?;
        if input.member_witness(id)? != p.witness {
            return Err(changed());
        }
        push(&mut selected_members, id)?;
    }
    hash_text(&mut hash, selection.latest().unwrap_or(""));
    for transition in selection.transitions() {
        check()?;
        hash_text(&mut hash, transition.instant.as_str());
        hash.update([match transition.action {
            cow::WriteAction::Commit => 0,
            cow::WriteAction::ReplaceCommit => 1,
        }]);
        for state in transition.states {
            hash.update(state.map(|n| n as u64).unwrap_or(u64::MAX).to_le_bytes());
        }
    }
    for selected in selection.selected() {
        check()?;
        hash_text(
            &mut hash,
            &tree.physical[selected.physical_ordinal].relative,
        );
        hash_witness(&mut hash, tree.physical[selected.physical_ordinal].witness);
        for n in [
            selected.active_ordinal,
            selected.write_ordinal,
            selected.path.start,
            selected.path.end,
            selected.partition.start,
            selected.partition.end,
            selected.file_id.start,
            selected.file_id.end,
        ] {
            hash.update((n as u64).to_le_bytes());
        }
    }
    check()?;
    let scope = CowScope::Frozen(FrozenCowRecipe {
        selection,
        physical: tree.physical,
        selected_members,
        digest: hash.finalize().into(),
    });
    if scope.heap_bytes().is_none() {
        return Err(budget());
    }
    Ok(CapturedCow { scope, working })
}

#[cfg(test)]
#[path = "cow_capture_tests.rs"]
mod tests;

// Shared discovery is called by exactly one ordinary-Open branch.
#[path = "cow_capture/mor.rs"]
pub(crate) mod mor;
