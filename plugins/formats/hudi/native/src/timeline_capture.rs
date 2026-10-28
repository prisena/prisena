//! One bounded active namespace over the original Host-delivered table root.
//! Names and raw payloads are evidence only: no transition reduction, archive,
//! schema, file-slice selection or row authority is constructed here.
use std::mem::size_of;
use std::path::Path;

use prisena_capture::CaptureRuntime;
use prisena_format_worker_runtime::{
    AdapterFailure, LocalSourceDirectory, LocalSourceDirectoryListing, LocalSourceEntryKind,
    LocalSourceWitness,
};
use prisena_hudi::PropertiesInspection;
use prisena_hudi::timeline::{
    InstantState, TimelineLimits, TimelineNameDeclaration, TimelineProfile, inspect_timeline_names,
    timeline_storage_quote,
};
use prisena_plugin_sdk::local_table::{ObservationVerification, TableInputCapture, TableMemberId};
use sha2::{Digest, Sha256};

pub(super) const MAX_ENTRIES: usize = 128;
pub(super) const MAX_NAME_BYTES: usize = 255;
pub(super) const MAX_NAME_TOTAL: usize = MAX_ENTRIES * MAX_NAME_BYTES;
pub(super) const MAX_PAYLOAD_BYTES: usize = 32 * 1024;
pub(super) const MAX_PAYLOAD_TOTAL: usize = 128 * 1024;
const METADATA_DIRECTORY: &str = ".hoodie";
const LAYOUT_TWO_DIRECTORY: &str = ".hoodie/timeline";
const MAX_MEMBER_REFERENCE_BYTES: usize = LAYOUT_TWO_DIRECTORY.len() + 1 + MAX_NAME_BYTES;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Scope {
    PropertiesOnly(&'static str),
    Absent,
    Captured,
}

pub(super) struct Entry {
    /// Ordinal in the captured SDK listing, not POSIX iteration or commit order.
    pub ordinal: usize,
    pub name: String,
    pub kind: LocalSourceEntryKind,
    pub witness: LocalSourceWitness,
    pub canonical: bool,
    pub completed: bool,
    pub payload: Option<TableMemberId>,
}

pub(super) struct ActiveTimeline {
    pub scope: Scope,
    pub profile: Option<TimelineProfile>,
    pub directory: &'static str,
    pub namespace_witness: Option<LocalSourceWitness>,
    pub entries: Vec<Entry>,
    pub payload_bytes: usize,
    pub payloads: usize,
    /// Original namespace/member observations and captured bytes, without paths
    /// conferring fresh I/O authority. The final SDK fence must still succeed.
    pub digest: [u8; 32],
}

fn refused(reason: &'static str) -> AdapterFailure {
    AdapterFailure::new("hudiTimelineCaptureRefused", "hudi-active-timeline").with_diagnostic(
        prisena_format_plugin_contract::OperationDiagnosticV1::public_message(
            prisena_format_plugin_contract::OperationFailureStage::Execution,
            reason,
        ),
    )
}

fn limits() -> TimelineLimits {
    TimelineLimits {
        max_entries: MAX_ENTRIES,
        max_name_bytes: MAX_NAME_BYTES,
        max_total_name_bytes: MAX_NAME_TOTAL,
        ..TimelineLimits::default()
    }
}

/// One retained entry's name declaration, re-read without allocating under
/// the admitted profile and limits; `None` without a captured profile.
pub(super) fn declaration<'a>(
    timeline: &ActiveTimeline,
    entry: &'a Entry,
) -> Option<TimelineNameDeclaration<'a>> {
    prisena_hudi::timeline::timeline_name_declaration(timeline.profile?, &entry.name, &limits())
        .ok()
}

pub(super) fn view<'a>(
    timeline: &'a ActiveTimeline,
    mut check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<prisena_hudi::timeline::TimelineNames<'a>, AdapterFailure> {
    let profile = timeline
        .profile
        .ok_or_else(|| refused("No active-name profile was captured"))?;
    let mut names = Vec::new();
    names
        .try_reserve_exact(timeline.entries.len())
        .map_err(|_| refused("Active timeline reference allocation refused"))?;
    for entry in &timeline.entries {
        check()?;
        names.push(entry.name.as_str());
    }
    inspect_timeline_names(profile, &names, &limits(), &mut check).map_err(|error| match error {
        prisena_hudi::timeline::TimelineError::Interrupted(error) => error,
        _ => refused("Retained active names do not match their admitted profile"),
    })
}

/// Named component requests: owned entries/names, borrowed parser references,
/// the leaf's exact slot quote, one temporary literal member reference and the
/// returned shell. SDK listings/reads and caller error ownership are separate.
pub(super) fn working_quote() -> Result<u64, AdapterFailure> {
    let parser = timeline_storage_quote(MAX_ENTRIES, &limits())
        .map_err(|_| refused("Active timeline parser quote refused"))?;
    let bytes = MAX_ENTRIES
        .checked_mul(size_of::<Entry>() + size_of::<&str>())
        .and_then(|n| n.checked_add(MAX_NAME_TOTAL))
        .and_then(|n| n.checked_add(parser.peak_requested_bytes))
        .and_then(|n| n.checked_add(MAX_MEMBER_REFERENCE_BYTES))
        .and_then(|n| n.checked_add(size_of::<ActiveTimeline>()))
        .ok_or_else(|| refused("Active timeline storage quote overflowed"))?;
    u64::try_from(bytes).map_err(|_| refused("Active timeline storage quote overflowed"))
}

impl ActiveTimeline {
    /// The enclosing Session counts this inline shell; only owned heap here.
    pub fn heap_bytes(&self) -> Option<usize> {
        self.entries.iter().try_fold(
            self.entries.capacity().checked_mul(size_of::<Entry>())?,
            |n, entry| n.checked_add(entry.name.capacity()),
        )
    }

    fn unsupported(reason: &'static str) -> Self {
        Self {
            scope: Scope::PropertiesOnly(reason),
            profile: None,
            directory: "",
            namespace_witness: None,
            entries: Vec::new(),
            payload_bytes: 0,
            payloads: 0,
            digest: [0; 32],
        }
    }
}

fn selected(inspection: &PropertiesInspection) -> Result<TimelineProfile, &'static str> {
    // Fixed spellings avoid interpreting an unbounded property as an integer
    // or a source reference. Other declarations remain inspectable properties.
    let profile = match (
        inspection.get("hoodie.table.version"),
        inspection.get("hoodie.timeline.layout.version"),
    ) {
        (Some("6"), Some("1")) => TimelineProfile::Table6Layout1,
        (Some("8"), Some("2")) => TimelineProfile::Table8Layout2,
        (Some("9"), Some("2")) => TimelineProfile::Table9Layout2,
        _ => {
            return Err(
                "Table version/layout declarations are outside the active-name capture profile",
            );
        }
    };
    if profile.layout_version() == 2
        && inspection
            .get("hoodie.timeline.path")
            .is_some_and(|path| path != "timeline")
    {
        return Err("The declared non-default timeline path is not admitted for source capture");
    }
    Ok(profile)
}

fn witness(digest: &mut Sha256, value: LocalSourceWitness) {
    for n in [
        value.device,
        value.inode,
        value.length,
        value.modified_seconds as u64,
        value.modified_nanoseconds as u64,
        value.changed_seconds as u64,
        value.changed_nanoseconds as u64,
    ] {
        digest.update(n.to_le_bytes());
    }
}

fn namespace_digest(digest: &mut Sha256, directory: &str, listing: &LocalSourceDirectoryListing) {
    digest.update((directory.len() as u64).to_le_bytes());
    digest.update(directory.as_bytes());
    witness(digest, listing.witness);
    digest.update((listing.entries.len() as u64).to_le_bytes());
    for entry in &listing.entries {
        digest.update((entry.name.len() as u64).to_le_bytes());
        digest.update(entry.name.as_bytes());
        digest.update([match entry.kind {
            LocalSourceEntryKind::File => 0,
            LocalSourceEntryKind::Directory => 1,
        }]);
        witness(digest, entry.witness);
    }
}

fn entries(
    listing: &LocalSourceDirectoryListing,
    profile: TimelineProfile,
    mut check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<Vec<Entry>, AdapterFailure> {
    check()?;
    if listing.entries.len() > MAX_ENTRIES {
        return Err(refused(
            "Active timeline entry count exceeds its finite capture allowance",
        ));
    }
    let mut names = Vec::new();
    names
        .try_reserve_exact(listing.entries.len())
        .map_err(|_| refused("Active timeline reference allocation refused"))?;
    for entry in &listing.entries {
        check()?;
        names.push(entry.name.as_str());
    }
    let parsed =
        inspect_timeline_names(profile, &names, &limits(), &mut check).map_err(|error| {
            use prisena_hudi::timeline::TimelineError;
            match error {
                TimelineError::Interrupted(error) => error,
                _ => refused(
                    "An active namespace name is malformed, unsupported or exceeds its allowance",
                ),
            }
        })?;
    // Validate every selected payload family before owned output construction.
    let mut total = 0_u64;
    for (source, parsed) in listing.entries.iter().zip(parsed.entries()) {
        check()?;
        if let TimelineNameDeclaration::Instant(instant) = parsed.declaration()
            && instant.matches_active_extension()
        {
            if source.kind != LocalSourceEntryKind::File {
                return Err(refused(
                    "An active instant name does not identify a regular file",
                ));
            }
            if source.witness.length > MAX_PAYLOAD_BYTES as u64 {
                return Err(refused(
                    "An active instant payload exceeds its finite byte allowance",
                ));
            }
            total = total
                .checked_add(source.witness.length)
                .filter(|n| *n <= MAX_PAYLOAD_TOTAL as u64)
                .ok_or_else(|| {
                    refused("Active instant payloads exceed their aggregate byte allowance")
                })?;
        }
    }
    let mut owned = Vec::new();
    owned
        .try_reserve_exact(listing.entries.len())
        .map_err(|_| refused("Active timeline entry allocation refused"))?;
    for (source, parsed) in listing.entries.iter().zip(parsed.entries()) {
        check()?;
        let mut name = String::new();
        name.try_reserve_exact(source.name.len())
            .map_err(|_| refused("Active timeline name allocation refused"))?;
        name.push_str(&source.name);
        let (canonical, completed) = match parsed.declaration() {
            TimelineNameDeclaration::Instant(value) => (
                value.matches_active_extension(),
                value.state() == InstantState::Completed,
            ),
            TimelineNameDeclaration::Other => (false, false),
        };
        owned.push(Entry {
            ordinal: parsed.source_ordinal(),
            name,
            kind: source.kind,
            witness: source.witness,
            canonical,
            completed,
            payload: None,
        });
    }
    check()?;
    Ok(owned)
}

pub(super) fn capture(
    input: &mut TableInputCapture,
    inspection: &PropertiesInspection,
    runtime: &CaptureRuntime,
    check: &mut dyn FnMut() -> Result<(), AdapterFailure>,
) -> Result<ActiveTimeline, AdapterFailure> {
    let caller_check = check;
    let mut gate = || {
        runtime.check_live().map_err(super::capture_failure)?;
        caller_check()
    };
    let check = &mut gate;
    check()?;
    let profile = match selected(inspection) {
        Ok(profile) => profile,
        Err(reason) => return Ok(ActiveTimeline::unsupported(reason)),
    };
    let mut digest = Sha256::new();
    digest.update(b"prisena-hudi-active-metadata-v1\0");
    let mut result = ActiveTimeline {
        scope: Scope::Captured,
        profile: Some(profile),
        directory: if profile.layout_version() == 1 {
            METADATA_DIRECTORY
        } else {
            LAYOUT_TWO_DIRECTORY
        },
        namespace_witness: None,
        entries: Vec::new(),
        payload_bytes: 0,
        payloads: 0,
        digest: [0; 32],
    };
    let metadata = input.list(
        LocalSourceDirectory::Descendant(Path::new(METADATA_DIRECTORY)),
        ObservationVerification::Discovery,
        &mut *check,
    )?;
    namespace_digest(&mut digest, METADATA_DIRECTORY, metadata);
    if profile.layout_version() == 1 {
        result.namespace_witness = Some(metadata.witness);
        result.entries = entries(metadata, profile, &mut *check)?;
    } else {
        match metadata
            .entries
            .iter()
            .find(|entry| entry.name == "timeline")
        {
            None => result.scope = Scope::Absent,
            Some(entry) if entry.kind != LocalSourceEntryKind::Directory => {
                return Err(refused(
                    "The fixed active timeline member is not a directory",
                ));
            }
            Some(_) => {
                let active = input.list(
                    LocalSourceDirectory::Descendant(Path::new(LAYOUT_TWO_DIRECTORY)),
                    ObservationVerification::Discovery,
                    &mut *check,
                )?;
                namespace_digest(&mut digest, LAYOUT_TWO_DIRECTORY, active);
                result.namespace_witness = Some(active.witness);
                result.entries = entries(active, profile, &mut *check)?;
            }
        }
    }
    for entry in &mut result.entries {
        runtime.check_live().map_err(super::capture_failure)?;
        check()?;
        if !entry.canonical {
            continue;
        }
        let length = result.directory.len() + 1 + entry.name.len();
        let mut reference = String::new();
        reference
            .try_reserve_exact(length)
            .map_err(|_| refused("Active member reference allocation refused"))?;
        reference.push_str(result.directory);
        reference.push('/');
        reference.push_str(&entry.name);
        // Completed artifacts remain Required. Pending markers are Discovery:
        // finishing still verifies them, but a later transition cannot advance
        // an already published metadata capture. This is not a row recipe.
        let member = if entry.completed {
            input.capture_metadata(Path::new(&reference), MAX_PAYLOAD_BYTES as u64, &mut *check)?
        } else {
            input.capture_discovery_metadata(
                Path::new(&reference),
                MAX_PAYLOAD_BYTES as u64,
                &mut *check,
            )?
        };
        let bytes = input.metadata_bytes(member)?;
        result.payload_bytes = result
            .payload_bytes
            .checked_add(bytes.len())
            .filter(|n| *n <= MAX_PAYLOAD_TOTAL)
            .ok_or_else(|| refused("Captured active payloads exceed their aggregate allowance"))?;
        digest.update((entry.ordinal as u64).to_le_bytes());
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(bytes);
        witness(&mut digest, input.member_witness(member)?);
        entry.payload = Some(member);
        result.payloads += 1;
    }
    check()?;
    result.digest = digest.finalize().into();
    Ok(result)
}

#[cfg(test)]
#[path = "timeline_capture_tests.rs"]
mod tests;
