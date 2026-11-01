//! Literal, paid native discovery projections; never file revision authority.
use crate::proto::{Budget, Message, Value, text};
use crate::{
    Claim, DiscoveryScope, Failure, Funding, LimitReason, Limits, ResourceKind, Result, ScopeId,
    TraversalEntryCeilings,
};
use prisena_hdfs_contract::{HdfsAbsolutePath, HdfsMountedRootV1};
use std::cmp::Ordering;
use std::sync::Arc;
use std::time::Instant;

/// Private strong aliases only: no raw Arc or Weak escapes. The last wrapper
/// frees ArcInner before dropping the moved value and its original payment.
pub(crate) struct PaidArc<T>(Option<Arc<T>>);
impl<T> PaidArc<T> {
    pub(crate) fn new(value: T) -> Self {
        Self(Some(Arc::new(value)))
    }
}
impl<T> Clone for PaidArc<T> {
    fn clone(&self) -> Self {
        Self(Some(Arc::clone(
            self.0
                .as_ref()
                .expect("paid Arc is live until wrapper Drop"),
        )))
    }
}
impl<T> std::ops::Deref for PaidArc<T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        self.0
            .as_deref()
            .expect("paid Arc is live until wrapper Drop")
    }
}
impl<T> Drop for PaidArc<T> {
    fn drop(&mut self) {
        if let Some(arc) = self.0.take() {
            // Rust 1.98.1 into_inner frees the last ArcInner before returning T.
            // There are no external Weak aliases to keep that backing alive.
            drop(Arc::into_inner(arc));
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnsupportedEntry {
    Symlink,
    Encrypted,
    ErasureCoded,
    ForeignNamespace,
    ReservedName,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntryKind {
    Directory,
    RegularFileHint,
    Unsupported(UnsupportedEntry),
}
/// Listing evidence only. Path absent for a reserved namespace child; no URI or
/// target is invented, and no symlink target is followed or retained.
pub struct ListingEntry {
    pub name: String,
    pub path: Option<HdfsAbsolutePath>,
    pub kind: EntryKind,
    pub length: u64,
    pub modified_millis: u64,
    pub permission: u16,
    pub file_id: Option<u64>,
}
pub(crate) struct DirectoryState<P> {
    pub scope: ScopeId,
    pub root: HdfsMountedRootV1,
    pub path: HdfsAbsolutePath,
    pub file_id: Option<u64>,
    pub modified: u64,
    pub origin_client: [u8; 16],
    pub original_deadline: Instant,
    pub entry_ceilings: TraversalEntryCeilings,
    pub _payment: P,
}
pub struct Directory<P> {
    pub(crate) state: PaidArc<DirectoryState<P>>,
}
impl<P> Directory<P> {
    pub fn path(&self) -> &HdfsAbsolutePath {
        &self.state.path
    }
    pub fn scope(&self) -> ScopeId {
        self.state.scope
    }
    pub fn observed_file_id(&self) -> Option<u64> {
        self.state.file_id
    }
    pub fn observed_modified_millis(&self) -> u64 {
        self.state.modified
    }
}
pub(crate) fn retain_directory<F: Funding>(
    observation: (Option<u64>, u64),
    scope: DiscoveryScope<'_>,
    path: &HdfsAbsolutePath,
    origin_client: [u8; 16],
    limits: Limits,
    funding: &F,
) -> Result<Directory<F::Permit>> {
    let mut claim = Claim::bytes(
        ResourceKind::Directory,
        16 * 1024 + std::mem::size_of::<DirectoryState<F::Permit>>(),
    );
    claim.directories = 1;
    let payment = funding.reserve(claim)?;
    Ok(Directory {
        state: PaidArc::new(DirectoryState {
            scope: scope.id,
            root: scope.mounted_root.clone(),
            path: path.clone(),
            file_id: observation.0,
            modified: observation.1,
            origin_client,
            original_deadline: limits.deadline,
            entry_ceilings: limits.traversal_entries,
            _payment: payment,
        }),
    })
}
pub(crate) struct Retained<P> {
    pub entries: Vec<ListingEntry>,
    pub directory: PaidArc<DirectoryState<P>>,
    pub remaining: u32,
    pub marker: [u8; 255],
    pub marker_len: usize,
    pub inspected: u32,
    pub visible: u32,
    pub batches: u32,
    pub _payment: P,
}
pub struct ListingBatch<P> {
    pub(crate) retained: PaidArc<Retained<P>>,
}
/// One public page and private one-consumption continuations.
pub struct ListingPages<P> {
    pub page: ListingPage<P>,
    pub next_page: Option<PageCursor<P>>,
    pub next_server: Option<ServerCursor<P>>,
}

pub struct ListingPage<P> {
    retained: PaidArc<Retained<P>>,
    start: usize,
    end: usize,
}
impl<P> ListingPage<P> {
    pub fn entries(&self) -> &[ListingEntry] {
        &self.retained.entries[self.start..self.end]
    }
    pub fn scope(&self) -> ScopeId {
        self.retained.directory.scope
    }
    pub fn directory(&self) -> &HdfsAbsolutePath {
        &self.retained.directory.path
    }
    pub fn server_remaining_entries(&self) -> u32 {
        self.retained.remaining
    }
}
pub struct PageCursor<P> {
    retained: PaidArc<Retained<P>>,
    next: usize,
    _cursor_payment: P,
}
impl<P> PageCursor<P> {
    pub fn next_page(self) -> (ListingPage<P>, Option<Self>) {
        let end = (self.next + 500).min(self.retained.entries.len());
        let page = ListingPage {
            retained: self.retained.clone(),
            start: self.next,
            end,
        };
        let next = (end < self.retained.entries.len()).then(|| Self {
            retained: self.retained,
            next: end,
            _cursor_payment: self._cursor_payment,
        });
        (page, next)
    }
}
/// One-consumption native server continuation. It contains no credential and
/// exposes no raw startAfter setter. Native registry still verifies Root epochs.
pub struct ServerCursor<P> {
    pub(crate) directory: PaidArc<DirectoryState<P>>,
    pub(crate) marker: [u8; 255],
    pub(crate) marker_len: usize,
    pub(crate) inspected: u32,
    pub(crate) visible: u32,
    pub(crate) batches: u32,
    pub(crate) original_deadline: Instant,
    pub(crate) _cursor_payment: P,
}
impl<P> ListingBatch<P> {
    pub fn entry_count(&self) -> usize {
        self.retained.entries.len()
    }
    pub fn server_remaining_entries(&self) -> u32 {
        self.retained.remaining
    }
    pub fn into_pages<F: Funding<Permit = P>>(self, funding: &F) -> Result<ListingPages<P>> {
        let end = self.retained.entries.len().min(500);
        let local = if end < self.retained.entries.len() {
            let mut claim =
                Claim::bytes(ResourceKind::Cursor, std::mem::size_of::<PageCursor<P>>());
            claim.cursors = 1;
            Some(PageCursor {
                retained: self.retained.clone(),
                next: end,
                _cursor_payment: funding.reserve(claim)?,
            })
        } else {
            None
        };
        let server = if self.retained.remaining > 0 {
            let mut claim =
                Claim::bytes(ResourceKind::Cursor, std::mem::size_of::<ServerCursor<P>>());
            claim.cursors = 1;
            Some(ServerCursor {
                directory: self.retained.directory.clone(),
                marker: self.retained.marker,
                marker_len: self.retained.marker_len,
                inspected: self.retained.inspected,
                visible: self.retained.visible,
                batches: self.retained.batches,
                original_deadline: self.retained.directory.original_deadline,
                _cursor_payment: funding.reserve(claim)?,
            })
        } else {
            None
        };
        Ok(ListingPages {
            page: ListingPage {
                retained: self.retained,
                start: 0,
                end,
            },
            next_page: local,
            next_server: server,
        })
    }
}
pub(crate) struct Status<'a> {
    pub name: &'a str,
    pub kind: EntryKind,
    pub length: u64,
    pub modified: u64,
    pub permission: u16,
    pub file_id: Option<u64>,
}
pub(crate) fn status<'a>(raw: &'a [u8], budget: &mut Budget, direct: bool) -> Result<Status<'a>> {
    let s = Message(raw);
    s.verify(
        &[
            1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19,
        ],
        &[],
        true,
        budget,
    )?;
    let kind = s.need_uint(1)?;
    if !(1..=3).contains(&kind) {
        return Err(Failure::Protocol);
    }
    let name_bytes = s.need_bytes(2)?;
    if name_bytes.len() > 255 {
        return Err(Failure::Limit(LimitReason::ChildNameBytes));
    }
    let length = s.need_uint(3)?;
    let modified = s.need_uint(7)?;
    let access = s.need_uint(8)?;
    if length > i64::MAX as u64 || modified > i64::MAX as u64 || access > i64::MAX as u64 {
        return Err(Failure::Protocol);
    }
    let perm = Message(s.need_bytes(4)?);
    perm.verify(&[1], &[], true, budget)?;
    let permission = u16::try_from(perm.need_uint(1)?).map_err(|_| Failure::Protocol)?;
    let _ = text(s.need_bytes(5)?, 4096, budget)?;
    let _ = text(s.need_bytes(6)?, 4096, budget)?;
    let symlink = s.bytes(9)?;
    if (kind == 3) != symlink.is_some() {
        return Err(Failure::Protocol);
    }
    if let Some(v) = symlink {
        budget.leaf(v, 4096)?;
    }
    if s.uint(10)?.is_some_and(|v| v > u64::from(u16::MAX))
        || s.uint(11)?.is_some_and(|v| v > i64::MAX as u64)
        || s.bytes(12)?.is_some()
    {
        return Err(Failure::Protocol);
    }
    let file_id = s.uint(13)?;
    if file_id.is_some_and(|v| v > i64::MAX as u64) {
        return Err(Failure::Protocol);
    }
    if s.uint(14)?
        .is_some_and(|v| v > i32::MAX as u64 && v != u64::MAX)
    {
        return Err(Failure::Protocol);
    }
    if s.uint(16)?.is_some_and(|v| v > u64::from(u32::MAX)) {
        return Err(Failure::Protocol);
    }
    let flags = s.uint(18)?.unwrap_or(0);
    if flags & !15 != 0 {
        return Err(Failure::Protocol);
    }
    let crypt = s.bytes(15)?;
    let ec = s.bytes(17)?;
    if let Some(v) = crypt {
        budget.leaf(v, 4096)?;
    }
    if let Some(v) = ec {
        budget.leaf(v, 4096)?;
    }
    let foreign = if let Some(v) = s.bytes(19)? {
        !text(v, 4096, budget)?.is_empty()
    } else {
        false
    };
    let name = text(name_bytes, 255, budget)?;
    if direct {
        if !name.is_empty() {
            return Err(Failure::Protocol);
        }
    } else if name.is_empty() && kind == 2 {
        // Hadoop getListing returns the file itself with an empty local name
        // when the directory was replaced. Validate the full status first.
        return Err(Failure::NotDirectory);
    } else if name.is_empty()
        || name.contains('/')
        || name.chars().any(char::is_control)
        || matches!(name, "." | "..")
    {
        return Err(Failure::InvalidChildName);
    }
    let kind = if matches!(name, ".snapshot" | ".reserved") {
        EntryKind::Unsupported(UnsupportedEntry::ReservedName)
    } else if foreign {
        EntryKind::Unsupported(UnsupportedEntry::ForeignNamespace)
    } else if kind == 3 {
        EntryKind::Unsupported(UnsupportedEntry::Symlink)
    } else if kind == 1 {
        EntryKind::Directory
    } else if flags & 2 != 0 || crypt.is_some() {
        EntryKind::Unsupported(UnsupportedEntry::Encrypted)
    } else if flags & 4 != 0 || ec.is_some() {
        EntryKind::Unsupported(UnsupportedEntry::ErasureCoded)
    } else {
        EntryKind::RegularFileHint
    };
    Ok(Status {
        name,
        kind,
        length,
        modified,
        permission,
        file_id: file_id.filter(|v| *v != 0),
    })
}
pub(crate) fn directory_status(raw: &[u8]) -> Result<(Option<u64>, u64)> {
    let mut budget = Budget::default();
    let response = Message(raw);
    response.verify(&[1], &[], true, &mut budget)?;
    let status = status(
        response.bytes(1)?.ok_or(Failure::NotFound)?,
        &mut budget,
        true,
    )?;
    match status.kind {
        EntryKind::Directory => {}
        EntryKind::Unsupported(kind) => return Err(Failure::UnsupportedEntry(kind)),
        EntryKind::RegularFileHint => return Err(Failure::NotDirectory),
    }
    Ok((status.file_id, status.modified))
}
pub(crate) struct ListingPreflight {
    pub count: usize,
    pub remaining: u32,
    pub retained_quote: usize,
    pub last: [u8; 255],
    pub last_len: usize,
}
impl ListingPreflight {
    pub(crate) fn claim<P>(&self) -> Result<Claim> {
        let quote = self
            .retained_quote
            .checked_add(std::mem::size_of::<Retained<P>>())
            .filter(|quote| *quote <= 16 * 1024 * 1024)
            .ok_or(Failure::Limit(LimitReason::RetainedBytes))?;
        let mut claim = Claim::bytes(ResourceKind::Listing, quote);
        claim.entries = self.count;
        Ok(claim)
    }
}
/// NameNode child order and `startAfter` resolution (`INode.compareTo`) use
/// Hadoop 3.5.0 `DFSUtilClient.compareBytes` (hadoop-hdfs-client
/// `DFSUtilClient.java` lines 334-341), Guava's
/// `SignedBytes.lexicographicalComparator()`. Bytes compare as Java `byte`
/// (`i8`), so a UTF-8 lead byte of 0x80 or above sorts before ASCII, and a
/// proper prefix sorts first. Rust's unsigned `[u8]` order differs.
fn hdfs_name_order(left: &[u8], right: &[u8]) -> Ordering {
    left.iter()
        .map(|byte| byte.cast_signed())
        .cmp(right.iter().map(|byte| byte.cast_signed()))
}
pub(crate) fn listing_preflight(
    raw: &[u8],
    directory: &HdfsAbsolutePath,
    marker: &[u8],
    mut checkpoint: impl FnMut() -> Result<()>,
) -> Result<ListingPreflight> {
    let mut budget = Budget::default();
    let root = Message(raw);
    root.verify(&[1], &[], true, &mut budget)?;
    let list = Message(root.bytes(1)?.ok_or(Failure::NotFound)?);
    list.verify(&[1, 2], &[1], true, &mut budget)?;
    let remaining = u32::try_from(list.need_uint(2)?).map_err(|_| Failure::Protocol)?;
    let mut count = 0usize;
    let mut quote = 64 * 1024usize;
    let mut last = [0u8; 255];
    let mut last_len = 0;
    for field in list.iter() {
        let field = field?;
        if field.tag != 1 {
            continue;
        }
        let Value::Bytes(raw) = field.value else {
            return Err(Failure::Protocol);
        };
        count += 1;
        if count > 4096 {
            return Err(Failure::Limit(LimitReason::StatusesPerBatch));
        }
        checkpoint()?;
        let s = match status(raw, &mut budget, false) {
            Err(Failure::NotDirectory) => {
                // A file listing is exactly one empty-name status and no
                // remaining children. Incoherent replies prove no replacement.
                if count != 1 || remaining != 0 {
                    return Err(Failure::Protocol);
                }
                let mut statuses = 0;
                for field in list.iter() {
                    if field?.tag == 1 {
                        statuses += 1;
                        if statuses > 1 {
                            return Err(Failure::Protocol);
                        }
                    }
                }
                return Err(Failure::NotDirectory);
            }
            result => result?,
        };
        let previous = if count == 1 {
            marker
        } else {
            &last[..last_len]
        };
        // Strictly after the marker or the previous child; equal is a repeat.
        if hdfs_name_order(s.name.as_bytes(), previous).is_le() {
            return Err(Failure::Protocol);
        }
        last_len = s.name.len();
        last[..last_len].copy_from_slice(s.name.as_bytes());
        if directory.depth() >= 128
            && !matches!(
                s.kind,
                EntryKind::Unsupported(UnsupportedEntry::ReservedName)
            )
        {
            return Err(Failure::Limit(LimitReason::PathDepth));
        }
        let path_bytes = if matches!(
            s.kind,
            EntryKind::Unsupported(UnsupportedEntry::ReservedName)
        ) {
            0
        } else {
            directory
                .as_str()
                .len()
                .checked_add(usize::from(directory.as_str() != "/"))
                .and_then(|v| v.checked_add(s.name.len()))
                .filter(|v| *v <= 4096)
                .ok_or(Failure::Limit(LimitReason::PathBytes))?
        };
        quote = quote
            .checked_add(std::mem::size_of::<ListingEntry>())
            .and_then(|v| v.checked_add(s.name.len()))
            .and_then(|v| v.checked_add(path_bytes))
            .ok_or(Failure::Limit(LimitReason::RetainedBytes))?;
        if quote > 16 * 1024 * 1024 {
            return Err(Failure::Limit(LimitReason::RetainedBytes));
        }
    }
    if count == 0 && remaining != 0 {
        return Err(Failure::Protocol);
    }
    Ok(ListingPreflight {
        count,
        remaining,
        retained_quote: quote,
        last,
        last_len,
    })
}
pub(crate) struct TraversalCounts {
    pub inspected: u32,
    pub visible: u32,
    pub batches: u32,
}
impl TraversalCounts {
    pub(crate) fn advance(self, count: usize, ceilings: TraversalEntryCeilings) -> Result<Self> {
        let batches = self
            .batches
            .checked_add(1)
            .filter(|n| *n <= 64)
            .ok_or(Failure::Limit(LimitReason::Batches))?;
        let count =
            u32::try_from(count).map_err(|_| Failure::Limit(LimitReason::StatusesPerBatch))?;
        let inspected = self
            .inspected
            .checked_add(count)
            .filter(|n| *n <= ceilings.max_inspected_entries)
            .ok_or(Failure::Limit(LimitReason::InspectedEntries))?;
        let visible = self
            .visible
            .checked_add(count)
            .filter(|n| *n <= ceilings.max_directory_entries)
            .ok_or(Failure::Limit(LimitReason::VisibleEntries))?;
        Ok(Self {
            inspected,
            visible,
            batches,
        })
    }
}
pub(crate) fn materialize<P>(
    raw: &[u8],
    directory: PaidArc<DirectoryState<P>>,
    proof: ListingPreflight,
    counts: TraversalCounts,
    payment: P,
    mut checkpoint: impl FnMut() -> Result<()>,
) -> Result<ListingBatch<P>> {
    let list = Message(Message(raw).need_bytes(1)?);
    let mut entries = Vec::new();
    entries
        .try_reserve_exact(proof.count)
        .map_err(|_| Failure::Funding)?;
    for field in list.iter() {
        let field = field?;
        if field.tag != 1 {
            continue;
        }
        let Value::Bytes(raw) = field.value else {
            return Err(Failure::Protocol);
        };
        checkpoint()?;
        let s = status(raw, &mut Budget::default(), false)?;
        let path = if matches!(
            s.kind,
            EntryKind::Unsupported(UnsupportedEntry::ReservedName)
        ) {
            None
        } else {
            Some(
                directory
                    .path
                    .child(s.name)
                    .map_err(|_| Failure::Protocol)?,
            )
        };
        if path
            .as_ref()
            .is_some_and(|p| !directory.root.absolute_path().contains(p))
        {
            return Err(Failure::InvalidScope);
        }
        entries.push(ListingEntry {
            name: s.name.to_owned(),
            path,
            kind: s.kind,
            length: s.length,
            modified_millis: s.modified,
            permission: s.permission,
            file_id: s.file_id,
        });
    }
    Ok(ListingBatch {
        retained: PaidArc::new(Retained {
            entries,
            directory,
            remaining: proof.remaining,
            marker: proof.last,
            marker_len: proof.last_len,
            inspected: counts.inspected,
            visible: counts.visible,
            batches: counts.batches,
            _payment: payment,
        }),
    })
}

/// Opt-in synthetic response constructors. They run the real bounded parser,
/// materializer and payments without a socket, credential or caller marker.
/// Their output is test evidence only, never native source qualification.
/// Encoded input is borrowed test-owned memory; retained outputs request the
/// ordinary leaf claims from the supplied test Funding account.
#[cfg(any(test, feature = "test-support"))]
pub mod test_support {
    use super::*;

    fn bounded(raw: &[u8]) -> Result<()> {
        if raw.len() > crate::proto::MAX_LOGICAL {
            return Err(Failure::Limit(LimitReason::Frame));
        }
        Ok(())
    }

    /// Construct a paid directory from a location-free getFileInfo response.
    /// Scope, path and original traversal limits must already be native values.
    pub fn directory<F: Funding>(
        raw: &[u8],
        scope: DiscoveryScope<'_>,
        path: &HdfsAbsolutePath,
        limits: Limits,
        funding: &F,
    ) -> Result<Directory<F::Permit>> {
        bounded(raw)?;
        limits.validate()?;
        if scope.id.root_generation == 0
            || scope.id.authorization_nonce == [0; 16]
            || !scope.mounted_root.absolute_path().contains(path)
        {
            return Err(Failure::InvalidScope);
        }
        retain_directory(
            directory_status(raw)?,
            scope,
            path,
            [0; 16],
            limits,
            funding,
        )
    }

    /// Construct a first paid batch. The response uses the ordinary leaf bounds.
    pub fn listing<F: Funding>(
        raw: &[u8],
        directory: Directory<F::Permit>,
        funding: &F,
    ) -> Result<ListingBatch<F::Permit>> {
        batch(
            raw,
            directory.state,
            &[],
            TraversalCounts {
                inspected: 0,
                visible: 0,
                batches: 0,
            },
            funding,
        )
    }

    /// Consume the real opaque cursor once; preserve its counters and deadline.
    pub fn continue_listing<F: Funding>(
        raw: &[u8],
        cursor: ServerCursor<F::Permit>,
        funding: &F,
    ) -> Result<ListingBatch<F::Permit>> {
        batch(
            raw,
            cursor.directory,
            &cursor.marker[..cursor.marker_len],
            TraversalCounts {
                inspected: cursor.inspected,
                visible: cursor.visible,
                batches: cursor.batches,
            },
            funding,
        )
    }

    fn batch<F: Funding>(
        raw: &[u8],
        directory: PaidArc<DirectoryState<F::Permit>>,
        marker: &[u8],
        counts: TraversalCounts,
        funding: &F,
    ) -> Result<ListingBatch<F::Permit>> {
        bounded(raw)?;
        if counts.batches >= 64 {
            return Err(Failure::Limit(LimitReason::Batches));
        }
        if counts.inspected >= directory.entry_ceilings.max_inspected_entries {
            return Err(Failure::Limit(LimitReason::InspectedEntries));
        }
        if counts.visible >= directory.entry_ceilings.max_directory_entries {
            return Err(Failure::Limit(LimitReason::VisibleEntries));
        }
        let mut inspected = counts.inspected;
        let proof = listing_preflight(raw, &directory.path, marker, || {
            if inspected >= directory.entry_ceilings.max_inspected_entries {
                return Err(Failure::Limit(LimitReason::InspectedEntries));
            }
            funding.record(crate::Spending::InspectedEntry);
            inspected += 1;
            Ok(())
        })?;
        let counts = counts.advance(proof.count, directory.entry_ceilings)?;
        let payment = funding.reserve(proof.claim::<F::Permit>()?)?;
        let _projection = funding.reserve(Claim::bytes(ResourceKind::Control, 64 * 1024))?;
        materialize(raw, directory, proof, counts, payment, || Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::Builder;
    use crate::{ConnectionAllowance, Spending};

    /// Guava `SignedBytes.lexicographicalComparator().compare`, step by step:
    /// the first differing Java byte decides, otherwise the shorter array.
    fn guava_order(left: &[u8], right: &[u8]) -> Ordering {
        for (l, r) in left.iter().zip(right) {
            let result = i32::from(l.cast_signed()) - i32::from(r.cast_signed());
            if result != 0 {
                return result.cmp(&0);
            }
        }
        left.len().cmp(&right.len())
    }

    /// A minimal ordinary-file `HdfsFileStatusProto` with only required fields.
    fn file_status(name: &str) -> Vec<u8> {
        status_record(name, EntryKind::RegularFileHint)
    }

    fn status_record(name: &str, kind: EntryKind) -> Vec<u8> {
        let mut permission = Builder::new();
        permission.uint(1, 0o644).unwrap();
        let mut status = Builder::new();
        let file_type = match kind {
            EntryKind::Directory => 1,
            EntryKind::Unsupported(UnsupportedEntry::Symlink) => 3,
            _ => 2,
        };
        status.uint(1, file_type).unwrap();
        status.text(2, name).unwrap(); // local name bytes
        status.uint(3, 0).unwrap(); // length
        status.bytes(4, &permission.finish()).unwrap();
        status.text(5, "hdfs").unwrap(); // owner
        status.text(6, "supergroup").unwrap(); // group
        status.uint(7, 0).unwrap(); // modification time
        status.uint(8, 0).unwrap(); // access time
        match kind {
            EntryKind::Unsupported(UnsupportedEntry::Symlink) => {
                status.text(9, "/synthetic-target").unwrap();
            }
            EntryKind::Unsupported(UnsupportedEntry::Encrypted) => {
                status.uint(18, 2).unwrap();
            }
            EntryKind::Unsupported(UnsupportedEntry::ErasureCoded) => {
                status.uint(18, 4).unwrap();
            }
            EntryKind::Unsupported(UnsupportedEntry::ForeignNamespace) => {
                status.text(19, "synthetic-namespace").unwrap();
            }
            _ => {}
        }
        status.finish()
    }

    fn direct_response(kind: EntryKind) -> Vec<u8> {
        let mut response = Builder::new();
        response.bytes(1, &status_record("", kind)).unwrap();
        response.finish()
    }

    /// One `GetListingResponseProto` carrying `names` in exactly this server order.
    fn listing(names: &[&str], remaining: u64) -> Vec<u8> {
        let mut list = Builder::new();
        for name in names {
            list.bytes(1, &file_status(name)).unwrap();
        }
        list.uint(2, remaining).unwrap();
        let mut response = Builder::new();
        response.bytes(1, &list.finish()).unwrap();
        response.finish()
    }

    fn preflight(names: &[&str], remaining: u64, marker: &[u8]) -> Result<ListingPreflight> {
        let directory = HdfsAbsolutePath::new("/warehouse").unwrap();
        listing_preflight(&listing(names, remaining), &directory, marker, || Ok(()))
    }

    fn last(proof: &ListingPreflight) -> &[u8] {
        &proof.last[..proof.last_len]
    }

    /// Order and continuation only: these tests pay nothing.
    struct Unpaid;
    impl Funding for Unpaid {
        type Permit = ();
        fn reserve_connection(&self, _: Claim, _: ConnectionAllowance) -> Result<()> {
            Ok(())
        }
        fn reserve(&self, _: Claim) -> Result<()> {
            Ok(())
        }
        fn record(&self, _: Spending) {}
    }

    #[test]
    fn name_order_is_java_signed_bytes_not_rust_unsigned_bytes() {
        let cjk = "报表.parquet".as_bytes(); // E6 8A A5 E8 A1 A8 2E ...
        assert_eq!(hdfs_name_order(cjk, b"a.parquet"), Ordering::Less);
        // Shared prefix, then a non-ASCII (E4) versus an ASCII (62) byte.
        assert_eq!(hdfs_name_order("a中".as_bytes(), b"ab"), Ordering::Less);
        // A proper prefix sorts first; the empty first-batch marker is lowest.
        assert_eq!(hdfs_name_order(b"a", b"ab"), Ordering::Less);
        assert_eq!(hdfs_name_order(b"a", "a中".as_bytes()), Ordering::Less);
        assert_eq!(hdfs_name_order(b"", b"a"), Ordering::Less);
        assert_eq!(hdfs_name_order(cjk, cjk), Ordering::Equal);
        // Rust's unsigned slice order reverses exactly these pairs.
        assert_eq!(cjk.cmp(b"a.parquet".as_slice()), Ordering::Greater);
        assert_eq!("a中".as_bytes().cmp(b"ab".as_slice()), Ordering::Greater);
    }

    #[test]
    fn name_order_matches_guava_across_the_sign_boundary() {
        let bytes = [
            0x00, 0x01, 0x2e, 0x61, 0x62, 0x7e, 0x7f, 0x80, 0x81, 0xe4, 0xe6, 0xfe, 0xff,
        ];
        let mut names = vec![Vec::new()];
        for first in bytes {
            names.push(vec![first]);
            names.extend(bytes.iter().map(|second| vec![first, *second]));
        }
        for left in &names {
            for right in &names {
                assert_eq!(
                    hdfs_name_order(left, right),
                    guava_order(left, right),
                    "{left:02x?} {right:02x?}"
                );
            }
        }
    }

    #[test]
    fn mixed_cjk_and_ascii_batch_is_admitted_in_java_order() {
        let names = ["报表.parquet", "数据", "a", "a中", "ab", "b.parquet"];
        // The former unsigned check refused this NameNode order at "a".
        assert!(
            !names
                .windows(2)
                .all(|pair| pair[0].as_bytes() < pair[1].as_bytes())
        );
        let proof = preflight(&names, 0, b"").unwrap();
        assert_eq!(proof.count, names.len());
        assert_eq!(last(&proof), b"b.parquet");
    }

    #[test]
    fn continuation_marker_progress_uses_java_order() {
        // A CJK marker is followed by ASCII children; an ASCII marker never by CJK.
        let after_cjk = preflight(&["a.parquet"], 0, "数据".as_bytes());
        assert_eq!(after_cjk.map(|proof| proof.count), Ok(1));
        let after_ascii = preflight(&["报表.parquet"], 0, b"a.parquet");
        assert_eq!(after_ascii.err(), Some(Failure::Protocol));
        // Shared prefixes: "a" < "a中" < "ab".
        let after_prefix = preflight(&["a中"], 0, b"a");
        assert_eq!(after_prefix.map(|proof| proof.count), Ok(1));
        let after_non_ascii = preflight(&["ab"], 0, "a中".as_bytes());
        assert_eq!(after_non_ascii.map(|proof| proof.count), Ok(1));
        let behind_ascii = preflight(&["a中"], 0, b"ab");
        assert_eq!(behind_ascii.err(), Some(Failure::Protocol));
    }

    #[test]
    fn server_cursor_resumes_after_a_cjk_marker_with_ascii_children() {
        let root = HdfsMountedRootV1::new("/warehouse").unwrap();
        let path = root.absolute_path().clone();
        let directory = PaidArc::new(DirectoryState {
            scope: ScopeId {
                root_generation: 1,
                authorization_nonce: [7; 16],
            },
            root,
            path: path.clone(),
            file_id: Some(16_386),
            modified: 0,
            origin_client: [9; 16],
            original_deadline: Instant::now(),
            entry_ceilings: TraversalEntryCeilings {
                max_inspected_entries: 10_000,
                max_directory_entries: 5_000,
            },
            _payment: (),
        });
        // Batch 1 ends with a CJK name and reports two more children.
        let first = listing(&["报表.parquet", "数据"], 2);
        let proof = listing_preflight(&first, &path, b"", || Ok(())).unwrap();
        let counts = TraversalCounts {
            inspected: 2,
            visible: 2,
            batches: 1,
        };
        let batch = materialize(&first, directory, proof, counts, (), || Ok(())).unwrap();
        let cursor = batch.into_pages(&Unpaid).unwrap().next_server.unwrap();
        let marker = &cursor.marker[..cursor.marker_len];
        assert_eq!(marker, "数据".as_bytes());
        // Batch 2 resumes after that marker with ASCII names: progress, not a repeat.
        let second = listing(&["a.parquet", "b.parquet"], 0);
        let proof = listing_preflight(&second, &path, marker, || Ok(())).unwrap();
        assert_eq!((proof.count, last(&proof)), (2, b"b.parquet".as_slice()));
    }

    #[test]
    fn repeated_or_reversed_children_remain_protocol_failures() {
        let cases: [(&[&str], &[u8]); 6] = [
            (&["a", "a"], b""),
            (&["b", "a"], b""),
            (&["数据", "报表"], b""),
            (&["ab", "a中"], b""),
            (&["数据"], "数据".as_bytes()),
            (&["报表"], "数据".as_bytes()),
        ];
        for (names, marker) in cases {
            let result = preflight(names, 0, marker);
            assert_eq!(result.err(), Some(Failure::Protocol), "{names:?}");
        }
    }

    /// B-HD8/B26: a file's empty local name proves replacement, while malformed
    /// child names refuse the response and never materialize an empty-name row.
    #[test]
    fn file_replacement_and_invalid_child_names_have_distinct_reasons() {
        assert_eq!(preflight(&[""], 0, b"").err(), Some(Failure::NotDirectory));
        for (names, remaining) in [(&[""][..], 1), (&["", "a"][..], 0), (&["a", ""][..], 0)] {
            assert_eq!(
                preflight(names, remaining, b"").err(),
                Some(Failure::Protocol),
                "replacement needs a coherent singleton file listing"
            );
        }
        for name in ["", "a/b", "a\n", "a\u{0085}", ".", ".."] {
            let raw = status_record(name, EntryKind::Directory);
            assert_eq!(
                status(&raw, &mut Budget::default(), false).err(),
                Some(Failure::InvalidChildName)
            );
        }
        let mut incomplete = Builder::new();
        incomplete.uint(1, 2).unwrap();
        incomplete.text(2, "").unwrap();
        assert_eq!(
            status(&incomplete.finish(), &mut Budget::default(), false).err(),
            Some(Failure::Protocol),
            "replacement requires a structurally valid status"
        );
        let mut located = file_status("");
        located.extend_from_slice(&[0x62, 0]); // forbidden locations, tag 12
        assert_eq!(
            status(&located, &mut Budget::default(), false).err(),
            Some(Failure::Protocol)
        );
    }

    #[test]
    fn direct_status_preserves_unsupported_kind_and_missing_path() {
        assert_eq!(directory_status(&[]), Err(Failure::NotFound));
        assert_eq!(
            directory_status(&direct_response(EntryKind::RegularFileHint)),
            Err(Failure::NotDirectory)
        );
        for kind in [
            UnsupportedEntry::Symlink,
            UnsupportedEntry::ForeignNamespace,
            UnsupportedEntry::Encrypted,
            UnsupportedEntry::ErasureCoded,
        ] {
            let raw = direct_response(EntryKind::Unsupported(kind));
            assert_eq!(directory_status(&raw), Err(Failure::UnsupportedEntry(kind)));
        }
        assert_eq!(
            directory_status(&direct_response(EntryKind::Directory)),
            Ok((None, 0))
        );
    }

    #[test]
    fn child_name_depth_and_path_bytes_keep_existing_boundaries() {
        let name = "a".repeat(255);
        assert!(preflight(&[&name], 0, b"").is_ok());
        assert_eq!(
            preflight(&[&"a".repeat(256)], 0, b"").err(),
            Some(Failure::Limit(LimitReason::ChildNameBytes))
        );
        assert_eq!(
            preflight(&[&"中".repeat(86)], 0, b"").err(),
            Some(Failure::Limit(LimitReason::ChildNameBytes))
        );
        let deep = HdfsAbsolutePath::new(&format!("/{}", vec!["a"; 128].join("/"))).unwrap();
        assert_eq!(
            listing_preflight(&listing(&["x"], 0), &deep, b"", || Ok(())).err(),
            Some(Failure::Limit(LimitReason::PathDepth))
        );
        // Reserved children retain their unsupported evidence without a path.
        assert!(listing_preflight(&listing(&[".snapshot"], 0), &deep, b"", || Ok(())).is_ok());
        let prefix = format!("/{}", vec!["a".repeat(255); 15].join("/"));
        let at_boundary = HdfsAbsolutePath::new(&format!("{prefix}/{}", "b".repeat(253))).unwrap();
        assert_eq!(at_boundary.as_str().len(), 4094);
        assert!(listing_preflight(&listing(&["x"], 0), &at_boundary, b"", || Ok(())).is_ok());
        let too_long = HdfsAbsolutePath::new(&format!("{prefix}/{}", "b".repeat(255))).unwrap();
        assert_eq!(
            listing_preflight(&listing(&["x"], 0), &too_long, b"", || Ok(())).err(),
            Some(Failure::Limit(LimitReason::PathBytes))
        );
    }

    #[test]
    fn status_and_protobuf_limits_are_not_traversal_entry_limits() {
        let names: Vec<_> = (0..4097).map(|i| format!("a{i:04}")).collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        assert!(preflight(&names[..4096], 0, b"").is_ok());
        assert_eq!(
            preflight(&names, 0, b"").err(),
            Some(Failure::Limit(LimitReason::StatusesPerBatch))
        );
        let mut budget = Budget::default();
        assert_eq!(
            budget.leaf(&[0; 4097], 4096),
            Err(Failure::Limit(LimitReason::Protobuf))
        );
        budget.fields = 262_144;
        assert_eq!(
            Message(&[8, 0]).verify(&[1], &[], false, &mut budget),
            Err(Failure::Limit(LimitReason::Protobuf))
        );
    }

    #[test]
    fn traversal_and_retained_claim_limits_preserve_exact_causes() {
        let ceilings = TraversalEntryCeilings {
            max_inspected_entries: 10_000,
            max_directory_entries: 5_000,
        };
        for (inspected, visible, batches, expected) in [
            (10_000, 0, 0, LimitReason::InspectedEntries),
            (0, 5_000, 0, LimitReason::VisibleEntries),
            (0, 0, 64, LimitReason::Batches),
        ] {
            assert_eq!(
                TraversalCounts {
                    inspected,
                    visible,
                    batches
                }
                .advance(1, ceilings)
                .err(),
                Some(Failure::Limit(expected))
            );
        }
        let mut proof = preflight(&["a"], 0, b"").unwrap();
        proof.retained_quote = 16 * 1024 * 1024 - std::mem::size_of::<Retained<()>>();
        assert_eq!(proof.claim::<()>().unwrap().bytes, 16 * 1024 * 1024);
        proof.retained_quote += 1;
        assert_eq!(
            proof.claim::<()>().err(),
            Some(Failure::Limit(LimitReason::RetainedBytes))
        );
    }

    mod constructors {
        use super::*;
        use std::sync::atomic::{AtomicUsize, Ordering};

        #[derive(Default)]
        struct Account {
            live: Arc<AtomicUsize>,
            inspected: AtomicUsize,
            refuse: Option<ResourceKind>,
        }
        struct Payment(Arc<AtomicUsize>);
        impl Drop for Payment {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        impl Funding for Account {
            type Permit = Payment;
            fn reserve_connection(&self, _: Claim, _: ConnectionAllowance) -> Result<Payment> {
                panic!("synthetic metadata constructors must never request a connection")
            }
            fn reserve(&self, claim: Claim) -> Result<Payment> {
                if self.refuse == Some(claim.kind) {
                    return Err(Failure::Funding);
                }
                self.live.fetch_add(1, Ordering::SeqCst);
                Ok(Payment(Arc::clone(&self.live)))
            }
            fn record(&self, spending: Spending) {
                assert_eq!(spending, Spending::InspectedEntry);
                self.inspected.fetch_add(1, Ordering::SeqCst);
            }
        }

        fn directory(account: &Account, inspected: u32, visible: u32) -> Directory<Payment> {
            let root = HdfsMountedRootV1::new("/warehouse").unwrap();
            test_support::directory(
                &direct_response(EntryKind::Directory),
                DiscoveryScope {
                    id: ScopeId {
                        root_generation: 1,
                        authorization_nonce: [7; 16],
                    },
                    mounted_root: &root,
                },
                root.absolute_path(),
                Limits {
                    deadline: Instant::now() + std::time::Duration::from_secs(15),
                    connection: ConnectionAllowance {
                        max_calls: 64,
                        max_stream_bytes: 64 * 1024 * 1024,
                        max_admitted_logical_bytes: 64 * 1024 * 1024,
                    },
                    traversal_entries: TraversalEntryCeilings {
                        max_inspected_entries: inspected,
                        max_directory_entries: visible,
                    },
                },
                account,
            )
            .unwrap()
        }

        /// The public constructor runs real paging, consumes the real cursor,
        /// preserves its original limits and retires every final paid alias.
        #[test]
        fn paid_pages_and_cursor_retain_original_traversal() {
            let account = Account::default();
            let directory = directory(&account, 10_000, 5_000);
            let deadline = directory.state.original_deadline;
            let names: Vec<_> = (0..4096).map(|i| format!("a{i:04}")).collect();
            let refs: Vec<_> = names.iter().map(String::as_str).collect();
            let batch = test_support::listing(&listing(&refs, 1), directory, &account).unwrap();
            let ListingPages {
                mut page,
                mut next_page,
                next_server,
            } = batch.into_pages(&account).unwrap();
            let mut actual = Vec::new();
            loop {
                assert!(page.entries().len() <= 500);
                actual.extend(page.entries().iter().map(|entry| entry.name.clone()));
                let Some(cursor) = next_page.take() else {
                    break;
                };
                (page, next_page) = cursor.next_page();
            }
            assert_eq!(actual, names);
            drop(page);
            assert_eq!(account.live.load(Ordering::SeqCst), 2); // directory + server cursor
            let cursor = next_server.unwrap();
            assert_eq!(cursor.original_deadline, deadline);
            assert_eq!(
                (cursor.inspected, cursor.visible, cursor.batches),
                (4096, 4096, 1)
            );
            let last =
                test_support::continue_listing(&listing(&["b"], 0), cursor, &account).unwrap();
            assert_eq!(last.retained.directory.original_deadline, deadline);
            assert_eq!(
                (last.entry_count(), last.server_remaining_entries()),
                (1, 0)
            );
            drop(last);
            assert_eq!(account.live.load(Ordering::SeqCst), 0);
            assert_eq!(account.inspected.load(Ordering::SeqCst), 4097);
        }

        #[test]
        fn bounded_constructors_preserve_failures_and_release_owners() {
            let account = Account::default();
            let oversized_directory = directory(&account, 10_000, 5_000);
            assert_eq!(
                test_support::listing(
                    &vec![0; crate::proto::MAX_LOGICAL + 1],
                    oversized_directory,
                    &account
                )
                .err(),
                Some(Failure::Limit(LimitReason::Frame))
            );
            assert_eq!(account.live.load(Ordering::SeqCst), 0);
            for (inspected, visible, expected) in [
                (1, 2, LimitReason::InspectedEntries),
                (2, 1, LimitReason::VisibleEntries),
            ] {
                let directory = directory(&account, inspected, visible);
                let pages = test_support::listing(&listing(&["a"], 1), directory, &account)
                    .unwrap()
                    .into_pages(&account)
                    .unwrap();
                let cursor = pages.next_server.unwrap();
                drop(pages.page);
                assert_eq!(
                    test_support::continue_listing(&listing(&["b"], 0), cursor, &account).err(),
                    Some(Failure::Limit(expected))
                );
                assert_eq!(account.live.load(Ordering::SeqCst), 0);
            }
            for kind in [ResourceKind::Listing, ResourceKind::Cursor] {
                let account = Account {
                    refuse: Some(kind),
                    ..Account::default()
                };
                let names: Vec<_> = (0..501).map(|i| format!("a{i:04}")).collect();
                let refs: Vec<_> = names.iter().map(String::as_str).collect();
                let result = test_support::listing(
                    &listing(&refs, 0),
                    directory(&account, 10_000, 5_000),
                    &account,
                )
                .and_then(|batch| batch.into_pages(&account));
                assert_eq!(result.err(), Some(Failure::Funding));
                assert_eq!(account.inspected.load(Ordering::SeqCst), 501);
                assert_eq!(account.live.load(Ordering::SeqCst), 0);
            }
        }
    }
}
