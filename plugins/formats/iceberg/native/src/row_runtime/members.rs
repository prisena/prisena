//! Original-Open descriptor closure for live data/delete declarations. Bodies
//! are not decoded/read here; the later checked execution owns that authority.
use std::cell::RefCell;
use std::fmt;
use std::mem::size_of;
use std::path::Path;

use iceberg::spec::{DataContentType, DataFileFormat, ManifestContentType};
use prisena_capture::CaptureReservation;
use prisena_format_worker_runtime::{AdapterFailure, JobExecutionContext};
use prisena_ocf::complete::CompleteControl;
use prisena_plugin_sdk::local_table::{TableInputCapture, TableMemberId};

use crate::local_reference::{ReferenceError, local_member_path};
use crate::snapshot_capture::ManifestOccurrence;
use crate::source_control::{OriginalCaptureControl, SourceControlFailure};

pub const MAX_REFERENCES: usize = 4096;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemberRole {
    Data,
    PositionDelete,
    EqualityDelete,
}
#[derive(Clone, Copy, Debug)]
pub struct BoundMember {
    pub occurrence: usize,
    pub entry: usize,
    pub member: TableMemberId,
    pub role: MemberRole,
    pub length: u64,
}
pub(crate) struct CapturedMembers {
    entries: Vec<BoundMember>,
    payment: CaptureReservation,
}
#[derive(Debug)]
pub(crate) enum Error {
    Current(SourceControlFailure),
    Reference(ReferenceError<SourceControlFailure>),
    Source(AdapterFailure),
    Refused(&'static str),
}
impl CapturedMembers {
    pub(crate) fn as_slice(&self) -> &[BoundMember] {
        &self.entries
    }
    pub(crate) fn capacity(&self) -> usize {
        self.entries.capacity()
    }
    pub(crate) fn into_retained(
        self,
        _paid: &crate::snapshot_capture::RetainedTransfer,
    ) -> (Vec<BoundMember>, CaptureReservation) {
        (self.entries, self.payment)
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Current(e) => e.fmt(f),
            Self::Reference(e) => e.fmt(f),
            Self::Source(e) => write!(f, "{}: {}", e.code, e.subject),
            Self::Refused(v) => f.write_str(v),
        }
    }
}
impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Current(e) => Some(e),
            Self::Reference(e) => Some(e),
            _ => None,
        }
    }
}
fn role(content: DataContentType, parent: ManifestContentType) -> Result<MemberRole, Error> {
    match (content, parent) {
        (DataContentType::Data, ManifestContentType::Data) => Ok(MemberRole::Data),
        (DataContentType::PositionDeletes, ManifestContentType::Deletes) => {
            Ok(MemberRole::PositionDelete)
        }
        (DataContentType::EqualityDeletes, ManifestContentType::Deletes) => {
            Ok(MemberRole::EqualityDelete)
        }
        _ => Err(Error::Refused(
            "Manifest and live data-file content disagree",
        )),
    }
}
pub(crate) fn capture(
    root: &Path,
    manifests: &[ManifestOccurrence<CaptureReservation>],
    input: &mut TableInputCapture,
    control: &mut OriginalCaptureControl,
    current: &JobExecutionContext,
) -> Result<CapturedMembers, Error> {
    let mut count = 0usize;
    for manifest in manifests {
        for entry in manifest.manifest().entries() {
            control.checkpoint().map_err(Error::Current)?;
            if entry.is_alive() {
                count = count
                    .checked_add(1)
                    .filter(|&v| v <= MAX_REFERENCES)
                    .ok_or(Error::Refused("Live data/delete reference limit"))?;
                if entry.file_format() != DataFileFormat::Parquet {
                    return Err(Error::Refused(
                        "Live file needs the supported checked Parquet execution profile",
                    ));
                }
                let _ = role(entry.content_type(), manifest.manifest().metadata().content)?;
            }
        }
    }
    let bytes = count
        .checked_mul(size_of::<BoundMember>())
        .ok_or(Error::Refused("Live reference storage overflow"))?;
    let payment = control
        .reserve_working(bytes as u64)
        .map_err(Error::Current)?;
    let mut entries = Vec::new();
    entries
        .try_reserve_exact(count)
        .map_err(|_| Error::Refused("Cannot allocate admitted live references"))?;
    if entries.capacity() != count {
        return Err(Error::Refused("Live reference capacity differs"));
    }
    for (occurrence, manifest) in manifests.iter().enumerate() {
        for (index, entry) in manifest.manifest().entries().iter().enumerate() {
            control.checkpoint().map_err(Error::Current)?;
            if !entry.is_alive() {
                continue;
            }
            let path = {
                let cell = RefCell::new(&mut *control);
                local_member_path(
                    root,
                    entry.file_path(),
                    || cell.borrow_mut().checkpoint(),
                    |n| cell.borrow_mut().reserve_working(n as u64),
                )
                .map_err(Error::Reference)?
            };
            let member = input
                .observe_member(path.path(), &mut || current.authorize_read_attempt())
                .map_err(Error::Source)?;
            let length = input.member_witness(member).map_err(Error::Source)?.length;
            if length != entry.file_size_in_bytes() {
                return Err(Error::Refused(
                    "Live file size differs from its held member",
                ));
            }
            let role = role(entry.content_type(), manifest.manifest().metadata().content)?;
            if entries
                .iter()
                .any(|v: &BoundMember| v.member == member && (v.role != role || v.length != length))
            {
                return Err(Error::Refused(
                    "One held member has conflicting live roles or extents",
                ));
            }
            entries.push(BoundMember {
                occurrence,
                entry: index,
                member,
                role,
                length,
            });
        }
    }
    Ok(CapturedMembers { entries, payment })
}
