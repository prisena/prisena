//! Literal, paid native discovery projections; never file revision authority.
use crate::proto::{Budget, Message, Value, text};
use crate::{Claim, Failure, Funding, ResourceKind, Result, ScopeId, TraversalEntryCeilings};
use prisena_hdfs_contract::{HdfsAbsolutePath, HdfsMountedRootV1};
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
    let name = text(s.need_bytes(2)?, 255, budget)?;
    if direct {
        if !name.is_empty() {
            return Err(Failure::Protocol);
        }
    } else if name.is_empty()
        || name.contains('/')
        || name.chars().any(char::is_control)
        || matches!(name, "." | "..")
    {
        return Err(Failure::UnsupportedPath);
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
        EntryKind::Unsupported(_) => return Err(Failure::UnsupportedPath),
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
            return Err(Failure::Limit);
        }
        checkpoint()?;
        let s = status(raw, &mut budget, false)?;
        let previous = if count == 1 {
            marker
        } else {
            &last[..last_len]
        };
        if s.name.as_bytes() <= previous {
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
            return Err(Failure::UnsupportedPath);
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
                .ok_or(Failure::UnsupportedPath)?
        };
        quote = quote
            .checked_add(std::mem::size_of::<ListingEntry>())
            .and_then(|v| v.checked_add(s.name.len()))
            .and_then(|v| v.checked_add(path_bytes))
            .ok_or(Failure::Limit)?;
        if quote > 16 * 1024 * 1024 {
            return Err(Failure::Limit);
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
                    .map_err(|_| Failure::UnsupportedPath)?,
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
