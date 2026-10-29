//! Literal, paid native discovery projections; never file revision authority.
use crate::proto::{Budget, Message, Value, text};
use crate::{Claim, Failure, Funding, ResourceKind, Result, ScopeId, TraversalEntryCeilings};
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
            return Err(Failure::Limit);
        }
        checkpoint()?;
        let s = status(raw, &mut budget, false)?;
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
        let mut permission = Builder::new();
        permission.uint(1, 0o644).unwrap();
        let mut status = Builder::new();
        status.uint(1, 2).unwrap(); // IS_FILE
        status.text(2, name).unwrap(); // local name bytes
        status.uint(3, 0).unwrap(); // length
        status.bytes(4, &permission.finish()).unwrap();
        status.text(5, "hdfs").unwrap(); // owner
        status.text(6, "supergroup").unwrap(); // group
        status.uint(7, 0).unwrap(); // modification time
        status.uint(8, 0).unwrap(); // access time
        status.finish()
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
}
