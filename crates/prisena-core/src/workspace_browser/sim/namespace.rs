//! The mutable "real namespace" behind every fake Driver.
//!
//! Directories hold entries keyed by their server's native listing order
//! (`NativeOrder`): unsigned bytes (S3 general buckets), Java signed bytes
//! (HDFS) or a stable hash order (APFS/SFTP/FTP, no global name order).
//! Entries carry a simulated object identity that survives renames and
//! changes on same-name replacement. Lookup follows the volume's actual
//! behavior (byte-exact, normalization-insensitive, or also ASCII-case-
//! insensitive), which a source may declare or leave Unknown.
//!
//! Every mutation after genesis is journaled with its Tick. The journal is the
//! oracle the properties use to judge truthfulness: "was this name bound to
//! that object at some instant of an evidence interval?". Fakes read the model
//! at their server instants; nothing here knows about Drivers.

use std::collections::{BTreeMap, HashMap};
use std::num::NonZeroU64;
use std::ops::Bound;
use std::sync::{Arc, Mutex};

use crate::workspace_browser::contract::{NameLookup, ObservationInterval, Tick};
use crate::workspace_browser::wire::{BrowserComparator, BrowserEntryKind, BrowserFacet};

use super::clock::SimClock;
use super::ledger::lock;
use super::rng::{SimRng, fnv1a, splitmix64};

/// Simulated object identity (inode, HDFS fileId analogue); never reused.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub(crate) struct ObjectId(pub NonZeroU64);

impl ObjectId {
    pub(crate) fn get(self) -> u64 {
        self.0.get()
    }
}

/// Raw path components from the namespace root; empty is the root.
pub(crate) type SimPath = Vec<Vec<u8>>;

pub(crate) fn sim_path(components: &[&[u8]]) -> SimPath {
    components
        .iter()
        .map(|component| component.to_vec())
        .collect()
}

/// A server's native child order for one namespace.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NativeOrder {
    /// S3 general buckets: UTF-8 unsigned byte order.
    Utf8Unsigned,
    /// HDFS: Java signed byte order (`DFSUtilClient.compareBytes`).
    JavaSigned,
    /// A stable pseudo-random order with no global name order (APFS readdir,
    /// SFTP/FTP servers).
    Hashed { seed: u64 },
}

/// Position in a native order; prefixes sort first.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub(crate) struct OrderKey(Vec<u8>);

impl NativeOrder {
    pub(crate) fn key(self, name: &[u8]) -> OrderKey {
        match self {
            Self::Utf8Unsigned => OrderKey(name.to_vec()),
            // b ^ 0x80 maps i8 order monotonically onto u8 order, so unsigned
            // comparison of the mapped bytes is Java's signed comparison.
            Self::JavaSigned => OrderKey(name.iter().map(|byte| byte ^ 0x80).collect()),
            Self::Hashed { seed } => {
                let mut state = seed ^ fnv1a(name);
                let mut key = splitmix64(&mut state).to_be_bytes().to_vec();
                key.extend_from_slice(name);
                OrderKey(key)
            }
        }
    }

    /// The comparator a source listing in this order may truthfully declare.
    pub(crate) fn comparator(self) -> BrowserComparator {
        match self {
            Self::Utf8Unsigned => BrowserComparator::Utf8UnsignedBytes,
            Self::JavaSigned => BrowserComparator::JavaSignedBytes,
            Self::Hashed { .. } => BrowserComparator::NoGlobalOrder,
        }
    }
}

/// A volume's actual lookup behavior. Sources declare it (Local) or report
/// `NameLookup::Unknown` (SFTP/FTP) independently of how the model behaves.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LookupBehavior {
    ByteExact,
    /// APFS case-sensitive: normalization-insensitive, normalization-preserving.
    #[allow(dead_code, reason = "Volume variant for platform Driver harnesses")]
    NormalizationInsensitive,
    /// APFS default: also ASCII-case-insensitive, spelling-preserving.
    CaseAndNormalizationInsensitive,
}

impl LookupBehavior {
    pub(crate) fn declared(self) -> NameLookup {
        match self {
            Self::ByteExact => NameLookup::ByteExact,
            Self::NormalizationInsensitive => NameLookup::VolumeCaseSensitive,
            Self::CaseAndNormalizationInsensitive => {
                NameLookup::VolumeCaseInsensitivePreservingSpelling
            }
        }
    }

    pub(crate) fn fold(self, name: &[u8]) -> Vec<u8> {
        match self {
            Self::ByteExact => name.to_vec(),
            Self::NormalizationInsensitive => to_nfd(name),
            Self::CaseAndNormalizationInsensitive => {
                let mut folded = to_nfd(name);
                folded.make_ascii_lowercase();
                folded
            }
        }
    }
}

/// (precomposed uppercase, ASCII base, combining mark). Lowercase forms are
/// +0x20 on both letters; ÿ is handled separately. This Latin-1 subset is
/// what NFC↔NFD respelling needs; it is deliberately not a Unicode normalizer.
const LATIN_COMPOSITIONS: [(u32, u8, u32); 26] = [
    (0xC0, b'A', 0x300),
    (0xC1, b'A', 0x301),
    (0xC2, b'A', 0x302),
    (0xC3, b'A', 0x303),
    (0xC4, b'A', 0x308),
    (0xC5, b'A', 0x30A),
    (0xC7, b'C', 0x327),
    (0xC8, b'E', 0x300),
    (0xC9, b'E', 0x301),
    (0xCA, b'E', 0x302),
    (0xCB, b'E', 0x308),
    (0xCC, b'I', 0x300),
    (0xCD, b'I', 0x301),
    (0xCE, b'I', 0x302),
    (0xCF, b'I', 0x308),
    (0xD1, b'N', 0x303),
    (0xD2, b'O', 0x300),
    (0xD3, b'O', 0x301),
    (0xD4, b'O', 0x302),
    (0xD5, b'O', 0x303),
    (0xD6, b'O', 0x308),
    (0xD9, b'U', 0x300),
    (0xDA, b'U', 0x301),
    (0xDB, b'U', 0x302),
    (0xDC, b'U', 0x308),
    (0xDD, b'Y', 0x301),
];

fn decompose(c: char) -> Option<(char, char)> {
    let code = c as u32;
    if code == 0xFF {
        return Some(('y', '\u{308}'));
    }
    LATIN_COMPOSITIONS.iter().find_map(|&(upper, base, mark)| {
        let mark = char::from_u32(mark)?;
        if code == upper {
            Some((char::from(base), mark))
        } else if code == upper + 0x20 {
            Some((char::from(base.to_ascii_lowercase()), mark))
        } else {
            None
        }
    })
}

fn compose(base: char, mark: char) -> Option<char> {
    if base == 'y' && mark == '\u{308}' {
        return Some('\u{FF}');
    }
    LATIN_COMPOSITIONS
        .iter()
        .find_map(|&(upper, letter, combining)| {
            if mark as u32 != combining {
                None
            } else if base == char::from(letter) {
                char::from_u32(upper)
            } else if base == char::from(letter.to_ascii_lowercase()) {
                char::from_u32(upper + 0x20)
            } else {
                None
            }
        })
}

/// NFD spelling within the table's subset; invalid UTF-8 is returned as is.
pub(crate) fn to_nfd(name: &[u8]) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(name) else {
        return name.to_vec();
    };
    let mut decomposed = String::with_capacity(text.len() + 4);
    for c in text.chars() {
        match decompose(c) {
            Some((base, mark)) => {
                decomposed.push(base);
                decomposed.push(mark);
            }
            None => decomposed.push(c),
        }
    }
    decomposed.into_bytes()
}

/// NFC spelling within the table's subset; invalid UTF-8 is returned as is.
pub(crate) fn to_nfc(name: &[u8]) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(name) else {
        return name.to_vec();
    };
    let mut composed = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(joined) = chars.peek().and_then(|mark| compose(c, *mark)) {
            composed.push(joined);
            chars.next();
        } else {
            composed.push(c);
        }
    }
    composed.into_bytes()
}

/// Swaps ASCII letter case, leaving every other byte unchanged.
pub(crate) fn swap_ascii_case(name: &[u8]) -> Vec<u8> {
    name.iter()
        .map(|byte| match byte {
            b'a'..=b'z' => byte.to_ascii_uppercase(),
            b'A'..=b'Z' => byte.to_ascii_lowercase(),
            _ => *byte,
        })
        .collect()
}

/// A name drawn from the mixes the properties need: ASCII, CJK (lead bytes
/// ≥ 0x80), precomposed or decomposed Latin, digits, rare invalid UTF-8, and
/// short prefixes of one another.
pub(crate) fn random_name(rng: &mut SimRng) -> Vec<u8> {
    const UNITS: [&str; 16] = [
        "a", "b", "z", "A", "Z", "0", "9", "_", ".", "中", "文", "名", "é", "e\u{301}", "ü", "-",
    ];
    let units = rng.between(1, 6);
    let mut name = Vec::new();
    for _ in 0..units {
        if rng.chance(1, 40) {
            name.push(0xFF); // invalid UTF-8 stays a distinct raw name
        } else {
            let unit = rng.pick(&UNITS).copied().unwrap_or("a");
            name.extend_from_slice(unit.as_bytes());
        }
    }
    if name == b"." || name == b".." {
        name.push(b'x');
    }
    name
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum SimNode {
    File {
        size: u64,
    },
    /// The entry's `object` is this directory's identity.
    Directory,
    Symlink {
        target: Vec<u8>,
    },
    /// Listed, but per-entry attributes fail (OpenSSH lstat, ProFTPD facts).
    Unstatable,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SimEntry {
    pub name: Vec<u8>,
    pub facet: BrowserFacet,
    pub node: SimNode,
    pub object: ObjectId,
    pub version: u64,
    pub born: Tick,
    pub modified: Tick,
}

impl SimEntry {
    pub(crate) fn kind(&self) -> BrowserEntryKind {
        match (&self.node, self.facet) {
            (SimNode::Directory, BrowserFacet::Prefix) => BrowserEntryKind::Prefix,
            (SimNode::Directory, _) => BrowserEntryKind::Directory,
            (SimNode::File { .. }, _) => BrowserEntryKind::File,
            (SimNode::Symlink { .. }, _) => BrowserEntryKind::Symlink,
            (SimNode::Unstatable, _) => BrowserEntryKind::Unknown,
        }
    }

    pub(crate) fn size(&self) -> Option<u64> {
        match self.node {
            SimNode::File { size } => Some(size),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) struct VolumeId(pub u32);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SimVolume {
    pub device: u64,
    pub lookup: LookupBehavior,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ChangeKind {
    Bound,
    Unbound,
    Modified,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct JournalRecord {
    pub seq: u64,
    /// One applied `Mutation`: its records are a single atomic change, so no
    /// observer can see a state between them (an atomic replace never shows
    /// the name absent).
    pub group: u64,
    pub at: Tick,
    pub directory: ObjectId,
    /// Containing directory's path from the namespace root at that moment.
    pub directory_path: SimPath,
    pub name: Vec<u8>,
    pub object: ObjectId,
    pub change: ChangeKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Resolution {
    Directory(ObjectId),
    /// Component `depth` does not exist (ENOENT, HDFS null listing).
    Missing {
        depth: usize,
    },
    /// Component `depth` is not a directory (ENOTDIR, HDFS path now a file).
    NotDirectory {
        depth: usize,
    },
    /// Component `depth` is a symlink, which is never followed.
    Symlink {
        depth: usize,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MutationError {
    ParentUnavailable,
    NotFound,
    Exists,
    /// The name folds onto a different entry under the volume's lookup.
    Collision,
    InvalidName,
    /// A directory cannot move into its own subtree.
    Cycle,
}

/// One change to the real namespace, applied at the clock's current Tick.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Mutation {
    CreateFile {
        parent: SimPath,
        name: Vec<u8>,
        size: u64,
    },
    CreateDirectory {
        parent: SimPath,
        name: Vec<u8>,
    },
    CreateSymlink {
        parent: SimPath,
        name: Vec<u8>,
        target: Vec<u8>,
    },
    Delete {
        parent: SimPath,
        name: Vec<u8>,
    },
    /// POSIX-style: an existing destination binding is replaced.
    Rename {
        parent: SimPath,
        name: Vec<u8>,
        to_parent: SimPath,
        to: Vec<u8>,
    },
    /// Same-name replacement by a new object of the same kind (ABA).
    Replace {
        parent: SimPath,
        name: Vec<u8>,
    },
    /// A new spelling of the same object: case change or NFC↔NFD.
    Respell {
        parent: SimPath,
        name: Vec<u8>,
        to: Vec<u8>,
    },
    Modify {
        parent: SimPath,
        name: Vec<u8>,
        size: u64,
    },
    MakeUnstatable {
        parent: SimPath,
        name: Vec<u8>,
    },
    /// The entry (typically a listed directory) becomes a new file object.
    ReplaceWithFile {
        parent: SimPath,
        name: Vec<u8>,
    },
}

impl Mutation {
    /// Case-change rename of the same object (`readme` → `README`).
    pub(crate) fn case_rename(parent: &[Vec<u8>], name: &[u8]) -> Self {
        Self::Respell {
            parent: parent.to_vec(),
            name: name.to_vec(),
            to: swap_ascii_case(name),
        }
    }

    /// NFC → NFD respelling of the same object (`café` → `cafe\u{301}`).
    pub(crate) fn decompose_rename(parent: &[Vec<u8>], name: &[u8]) -> Self {
        Self::Respell {
            parent: parent.to_vec(),
            name: name.to_vec(),
            to: to_nfd(name),
        }
    }

    /// NFD → NFC respelling of the same object.
    pub(crate) fn compose_rename(parent: &[Vec<u8>], name: &[u8]) -> Self {
        Self::Respell {
            parent: parent.to_vec(),
            name: name.to_vec(),
            to: to_nfc(name),
        }
    }
}

#[derive(Debug)]
struct SimDirectory {
    volume: VolumeId,
    entries: BTreeMap<OrderKey, SimEntry>,
    folded: HashMap<Vec<u8>, OrderKey>,
    /// Current binding of this directory object; None for the root.
    parent: Option<(ObjectId, Vec<u8>)>,
}

#[derive(Debug)]
struct NamespaceState {
    order: NativeOrder,
    file_facet: BrowserFacet,
    directory_facet: BrowserFacet,
    root: ObjectId,
    next_object: u64,
    directories: HashMap<ObjectId, SimDirectory>,
    volumes: Vec<SimVolume>,
    journal: Vec<JournalRecord>,
    history: HashMap<(ObjectId, Vec<u8>), Vec<usize>>,
    group: u64,
}

/// Shared handle to one real namespace. Clones share the same model.
#[derive(Clone, Debug)]
pub(crate) struct SimNamespace {
    state: Arc<Mutex<NamespaceState>>,
    clock: SimClock,
}

impl SimNamespace {
    /// A filesystem-like namespace: entries use the `Name` facet.
    pub(crate) fn filesystem(clock: &SimClock, order: NativeOrder, lookup: LookupBehavior) -> Self {
        Self::new(clock, order, lookup, BrowserFacet::Name, BrowserFacet::Name)
    }

    /// An object store: files are `Object` entries, directories `Prefix`
    /// entries whose raw names should carry the delimiter (`dir/`).
    pub(crate) fn object_store(clock: &SimClock, order: NativeOrder) -> Self {
        Self::new(
            clock,
            order,
            LookupBehavior::ByteExact,
            BrowserFacet::Object,
            BrowserFacet::Prefix,
        )
    }

    fn new(
        clock: &SimClock,
        order: NativeOrder,
        lookup: LookupBehavior,
        file_facet: BrowserFacet,
        directory_facet: BrowserFacet,
    ) -> Self {
        let root = ObjectId(NonZeroU64::MIN);
        let mut directories = HashMap::new();
        directories.insert(
            root,
            SimDirectory {
                volume: VolumeId(0),
                entries: BTreeMap::new(),
                folded: HashMap::new(),
                parent: None,
            },
        );
        Self {
            state: Arc::new(Mutex::new(NamespaceState {
                order,
                file_facet,
                directory_facet,
                root,
                next_object: 1,
                directories,
                volumes: vec![SimVolume {
                    device: 0x1000,
                    lookup,
                }],
                journal: Vec::new(),
                group: 0,
                history: HashMap::new(),
            })),
            clock: clock.clone(),
        }
    }

    pub(crate) fn order(&self) -> NativeOrder {
        lock(&self.state).order
    }

    pub(crate) fn root(&self) -> ObjectId {
        lock(&self.state).root
    }

    #[allow(dead_code, reason = "Reusable namespace harness API")]
    pub(crate) fn clock(&self) -> &SimClock {
        &self.clock
    }

    /// The facet files carry here (`Name`, or `Object` in an object store).
    pub(crate) fn file_facet(&self) -> BrowserFacet {
        lock(&self.state).file_facet
    }

    /// Adds a volume whose directories use `lookup`, mounted as a new
    /// directory `name` in `parent` (journaled like any creation).
    #[allow(
        dead_code,
        reason = "Volume-boundary scripting for platform Driver harnesses"
    )]
    pub(crate) fn mount_volume(
        &self,
        parent: &[Vec<u8>],
        name: &[u8],
        lookup: LookupBehavior,
    ) -> Result<ObjectId, MutationError> {
        let at = self.clock.now();
        let mut state = lock(&self.state);
        let device = 0x1000 + state.volumes.len() as u64;
        state.volumes.push(SimVolume { device, lookup });
        let volume = VolumeId((state.volumes.len() - 1) as u32);
        state.group += 1;
        state.create(parent, name, NodeSpec::Directory(Some(volume)), at, true)
    }

    /// Bulk genesis population, before any journaled change: the entries
    /// exist "since the beginning" for the presence oracle.
    pub(crate) fn populate_files(
        &self,
        parent: &[Vec<u8>],
        names: impl IntoIterator<Item = Vec<u8>>,
        size: u64,
    ) -> Result<usize, MutationError> {
        let at = self.clock.now();
        let mut state = lock(&self.state);
        assert!(
            state.journal.is_empty(),
            "populate_files is genesis only; use apply for later changes"
        );
        let mut created = 0;
        for name in names {
            match state.create(parent, &name, NodeSpec::File(size), at, false) {
                Ok(_) => created += 1,
                Err(MutationError::Exists | MutationError::Collision) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(created)
    }

    pub(crate) fn create_file(
        &self,
        parent: &[Vec<u8>],
        name: &[u8],
        size: u64,
    ) -> Result<ObjectId, MutationError> {
        self.apply(&Mutation::CreateFile {
            parent: parent.to_vec(),
            name: name.to_vec(),
            size,
        })
    }

    pub(crate) fn create_directory(
        &self,
        parent: &[Vec<u8>],
        name: &[u8],
    ) -> Result<ObjectId, MutationError> {
        self.apply(&Mutation::CreateDirectory {
            parent: parent.to_vec(),
            name: name.to_vec(),
        })
    }

    /// Applies and journals one change at the clock's current Tick. Returns
    /// the object now bound at the mutated name (or the removed object).
    pub(crate) fn apply(&self, mutation: &Mutation) -> Result<ObjectId, MutationError> {
        let at = self.clock.now();
        let applied = lock(&self.state).apply(mutation, at);
        // Change-hint streams wait on the shared pulse.
        self.clock.pulse();
        applied
    }

    /// Draws one applicable random change of `parent` (or None if the draw
    /// found nothing to change).
    pub(crate) fn random_mutation(&self, rng: &mut SimRng, parent: &[Vec<u8>]) -> Option<Mutation> {
        let state = lock(&self.state);
        let directory = match state.resolve(parent) {
            Resolution::Directory(directory) => directory,
            _ => return None,
        };
        let existing = state.random_entry(directory, rng).map(|entry| entry.name);
        let parent = parent.to_vec();
        let action = rng.below(100);
        let Some(name) = existing.filter(|_| action >= 30) else {
            return Some(Mutation::CreateFile {
                parent,
                name: random_name(rng),
                size: rng.below(1 << 20),
            });
        };
        Some(match action {
            30..=49 => Mutation::Delete { parent, name },
            50..=64 => Mutation::Rename {
                to_parent: parent.clone(),
                to: random_name(rng),
                parent,
                name,
            },
            65..=74 => Mutation::Replace { parent, name },
            75..=89 => {
                let to = match rng.below(3) {
                    0 => swap_ascii_case(&name),
                    1 => to_nfd(&name),
                    _ => to_nfc(&name),
                };
                Mutation::Respell { parent, name, to }
            }
            _ => Mutation::Modify {
                parent,
                name,
                size: rng.below(1 << 20),
            },
        })
    }

    pub(crate) fn resolve(&self, path: &[Vec<u8>]) -> Resolution {
        lock(&self.state).resolve(path)
    }

    /// Entries strictly after `after` in native order, at most `limit`, and
    /// whether more remain; None when the directory object no longer exists.
    pub(crate) fn list_after(
        &self,
        directory: ObjectId,
        after: Option<&OrderKey>,
        limit: usize,
    ) -> Option<(Vec<(OrderKey, SimEntry)>, bool)> {
        let state = lock(&self.state);
        let entries = &state.directories.get(&directory)?.entries;
        let start = after.map_or(Bound::Unbounded, |after| Bound::Excluded(after.clone()));
        let mut range = entries.range((start, Bound::Unbounded));
        let page = range
            .by_ref()
            .take(limit)
            .map(|(key, entry)| (key.clone(), entry.clone()))
            .collect();
        let more = range.next().is_some();
        Some((page, more))
    }

    /// Lookup under the directory's volume folding (what a stat/HEAD sees).
    pub(crate) fn lookup(&self, directory: ObjectId, name: &[u8]) -> Option<SimEntry> {
        lock(&self.state).lookup(directory, name).cloned()
    }

    pub(crate) fn volume_of(&self, directory: ObjectId) -> Option<SimVolume> {
        let state = lock(&self.state);
        let volume = state.directories.get(&directory)?.volume;
        state.volumes.get(volume.0 as usize).copied()
    }

    pub(crate) fn key_of(&self, name: &[u8]) -> OrderKey {
        self.order().key(name)
    }

    #[allow(dead_code, reason = "Reusable namespace diagnostic API")]
    pub(crate) fn len(&self, directory: ObjectId) -> usize {
        lock(&self.state)
            .directories
            .get(&directory)
            .map_or(0, |directory| directory.entries.len())
    }

    /// Every current entry of `directory` in native order (test oracle).
    pub(crate) fn entries(&self, directory: ObjectId) -> Vec<SimEntry> {
        lock(&self.state)
            .directories
            .get(&directory)
            .map(|directory| directory.entries.values().cloned().collect())
            .unwrap_or_default()
    }

    #[allow(dead_code, reason = "Reusable namespace diagnostic API")]
    pub(crate) fn path_of(&self, directory: ObjectId) -> Option<SimPath> {
        lock(&self.state).path_of(directory)
    }

    /// Device and birth Tick of a directory object (root: born at Tick 0),
    /// the facts a Local identity (dev+ino+birthtime) is built from.
    pub(crate) fn directory_facts(&self, directory: ObjectId) -> Option<(u64, Tick)> {
        let state = lock(&self.state);
        let record = state.directories.get(&directory)?;
        let device = state.volumes.get(record.volume.0 as usize)?.device;
        let born = record
            .parent
            .as_ref()
            .and_then(|(parent, name)| {
                state
                    .directories
                    .get(parent)?
                    .entries
                    .get(&state.order.key(name))
            })
            .map_or(Tick(0), |entry| entry.born);
        Some((device, born))
    }

    /// Whether some binding of `name` existed at an instant of `interval`.
    pub(crate) fn was_present_during(
        &self,
        directory: ObjectId,
        name: &[u8],
        interval: ObservationInterval,
    ) -> bool {
        lock(&self.state)
            .states_during(directory, name, interval)
            .iter()
            .any(Option::is_some)
    }

    pub(crate) fn journal(&self) -> Vec<JournalRecord> {
        lock(&self.state).journal.clone()
    }

    pub(crate) fn journal_since(&self, seq: u64) -> Vec<JournalRecord> {
        let state = lock(&self.state);
        let start = state.journal.partition_point(|record| record.seq <= seq);
        state.journal[start..].to_vec()
    }

    /// Whether `object` was bound at exactly `name` in `directory` at some
    /// instant of `interval` (inclusive, both orders of same-Tick changes).
    pub(crate) fn was_bound_during(
        &self,
        directory: ObjectId,
        name: &[u8],
        object: ObjectId,
        interval: ObservationInterval,
    ) -> bool {
        lock(&self.state)
            .states_during(directory, name, interval)
            .contains(&Some(object))
    }

    /// Names bound in `directory` throughout `interval` (sorted).
    pub(crate) fn names_bound_throughout(
        &self,
        directory: ObjectId,
        interval: ObservationInterval,
    ) -> Vec<Vec<u8>> {
        lock(&self.state).names_bound_throughout(directory, interval)
    }

    /// Whether `name` had no binding in `directory` at some instant of `interval`.
    pub(crate) fn was_absent_during(
        &self,
        directory: ObjectId,
        name: &[u8],
        interval: ObservationInterval,
    ) -> bool {
        lock(&self.state)
            .states_during(directory, name, interval)
            .contains(&None)
    }
}

enum NodeSpec {
    File(u64),
    /// Optional explicit volume; None inherits the parent's.
    Directory(Option<VolumeId>),
    Symlink(Vec<u8>),
}

impl NamespaceState {
    fn allocate(&mut self) -> ObjectId {
        self.next_object += 1;
        ObjectId(NonZeroU64::new(self.next_object).expect("object ids start above zero"))
    }

    fn fold(&self, directory: ObjectId, name: &[u8]) -> Vec<u8> {
        let lookup = self
            .directories
            .get(&directory)
            .and_then(|directory| self.volumes.get(directory.volume.0 as usize))
            .map_or(LookupBehavior::ByteExact, |volume| volume.lookup);
        lookup.fold(name)
    }

    fn lookup(&self, directory: ObjectId, name: &[u8]) -> Option<&SimEntry> {
        let folded = self.fold(directory, name);
        let entries = self.directories.get(&directory)?;
        let key = entries.folded.get(&folded)?;
        entries.entries.get(key)
    }

    fn resolve(&self, path: &[Vec<u8>]) -> Resolution {
        let mut current = self.root;
        for (depth, component) in path.iter().enumerate() {
            match self.lookup(current, component) {
                None => return Resolution::Missing { depth },
                Some(entry) => match entry.node {
                    SimNode::Directory => current = entry.object,
                    SimNode::Symlink { .. } => return Resolution::Symlink { depth },
                    _ => return Resolution::NotDirectory { depth },
                },
            }
        }
        Resolution::Directory(current)
    }

    fn path_of(&self, mut directory: ObjectId) -> Option<SimPath> {
        let mut reversed = Vec::new();
        while directory != self.root {
            let (parent, name) = self.directories.get(&directory)?.parent.clone()?;
            reversed.push(name);
            directory = parent;
        }
        reversed.reverse();
        Some(reversed)
    }

    fn random_entry(&self, directory: ObjectId, rng: &mut SimRng) -> Option<SimEntry> {
        let entries = &self.directories.get(&directory)?.entries;
        let probe = OrderKey(rng.next_u64().to_be_bytes().to_vec());
        entries
            .range(probe..)
            .next()
            .or_else(|| entries.iter().next())
            .map(|(_, entry)| entry.clone())
    }

    fn record(
        &mut self,
        at: Tick,
        directory: ObjectId,
        name: &[u8],
        object: ObjectId,
        change: ChangeKind,
    ) {
        let seq = self.journal.len() as u64 + 1;
        let directory_path = self.path_of(directory).unwrap_or_default();
        self.history
            .entry((directory, name.to_vec()))
            .or_default()
            .push(self.journal.len());
        self.journal.push(JournalRecord {
            seq,
            group: self.group,
            at,
            directory,
            directory_path,
            name: name.to_vec(),
            object,
            change,
        });
    }

    fn insert(&mut self, directory: ObjectId, entry: SimEntry) -> Result<(), MutationError> {
        let key = self.order.key(&entry.name);
        let folded = self.fold(directory, &entry.name);
        let target = self
            .directories
            .get_mut(&directory)
            .ok_or(MutationError::ParentUnavailable)?;
        if target.folded.contains_key(&folded) {
            return Err(MutationError::Collision);
        }
        target.folded.insert(folded, key.clone());
        target.entries.insert(key, entry);
        Ok(())
    }

    fn remove(&mut self, directory: ObjectId, name: &[u8]) -> Option<SimEntry> {
        let folded = self.fold(directory, name);
        let target = self.directories.get_mut(&directory)?;
        let key = target.folded.get(&folded)?.clone();
        if target.entries.get(&key)?.name != name {
            return None; // only the exact spelling is removed by name
        }
        target.folded.remove(&folded);
        target.entries.remove(&key)
    }

    fn create(
        &mut self,
        parent: &[Vec<u8>],
        name: &[u8],
        node: NodeSpec,
        at: Tick,
        journaled: bool,
    ) -> Result<ObjectId, MutationError> {
        if name.is_empty() || name == b"." || name == b".." {
            return Err(MutationError::InvalidName);
        }
        let Resolution::Directory(directory) = self.resolve(parent) else {
            return Err(MutationError::ParentUnavailable);
        };
        if self.lookup(directory, name).is_some() {
            return Err(MutationError::Exists);
        }
        let object = self.allocate();
        let (facet, node) = match node {
            NodeSpec::File(size) => (self.file_facet, SimNode::File { size }),
            NodeSpec::Symlink(target) => (self.file_facet, SimNode::Symlink { target }),
            NodeSpec::Directory(volume) => {
                let volume = volume.unwrap_or_else(|| self.directories[&directory].volume);
                self.directories.insert(
                    object,
                    SimDirectory {
                        volume,
                        entries: BTreeMap::new(),
                        folded: HashMap::new(),
                        parent: Some((directory, name.to_vec())),
                    },
                );
                (self.directory_facet, SimNode::Directory)
            }
        };
        let inserted = self.insert(
            directory,
            SimEntry {
                name: name.to_vec(),
                facet,
                node,
                object,
                version: 1,
                born: at,
                modified: at,
            },
        );
        if let Err(error) = inserted {
            self.directories.remove(&object);
            return Err(error);
        }
        if journaled {
            self.record(at, directory, name, object, ChangeKind::Bound);
        }
        Ok(object)
    }

    /// Unbinds `name` and, for a directory, journals and drops its subtree.
    fn unbind(&mut self, directory: ObjectId, name: &[u8], at: Tick) -> Option<SimEntry> {
        let entry = self.remove(directory, name)?;
        self.record(at, directory, name, entry.object, ChangeKind::Unbound);
        if entry.node == SimNode::Directory {
            self.drop_subtree(entry.object, at);
        }
        Some(entry)
    }

    fn drop_subtree(&mut self, directory: ObjectId, at: Tick) {
        let Some(removed) = self.directories.get(&directory) else {
            return;
        };
        let children: Vec<SimEntry> = removed.entries.values().cloned().collect();
        for child in children {
            self.record(
                at,
                directory,
                &child.name,
                child.object,
                ChangeKind::Unbound,
            );
            if child.node == SimNode::Directory {
                self.drop_subtree(child.object, at);
            }
        }
        self.directories.remove(&directory);
    }

    fn located(
        &self,
        parent: &[Vec<u8>],
        name: &[u8],
    ) -> Result<(ObjectId, SimEntry), MutationError> {
        let Resolution::Directory(directory) = self.resolve(parent) else {
            return Err(MutationError::ParentUnavailable);
        };
        let entry = self
            .lookup(directory, name)
            .filter(|entry| entry.name == name)
            .cloned()
            .ok_or(MutationError::NotFound)?;
        Ok((directory, entry))
    }

    fn apply(&mut self, mutation: &Mutation, at: Tick) -> Result<ObjectId, MutationError> {
        self.group += 1;
        match mutation {
            Mutation::CreateFile { parent, name, size } => {
                self.create(parent, name, NodeSpec::File(*size), at, true)
            }
            Mutation::CreateDirectory { parent, name } => {
                self.create(parent, name, NodeSpec::Directory(None), at, true)
            }
            Mutation::CreateSymlink {
                parent,
                name,
                target,
            } => self.create(parent, name, NodeSpec::Symlink(target.clone()), at, true),
            Mutation::Delete { parent, name } => {
                let (directory, _) = self.located(parent, name)?;
                self.unbind(directory, name, at)
                    .map(|entry| entry.object)
                    .ok_or(MutationError::NotFound)
            }
            Mutation::Rename {
                parent,
                name,
                to_parent,
                to,
            } => self.rename(parent, name, to_parent, to, at),
            Mutation::Replace { parent, name } => {
                let (directory, old) = self.located(parent, name)?;
                self.unbind(directory, name, at);
                let node = match old.node {
                    SimNode::Directory => NodeSpec::Directory(None),
                    SimNode::Symlink { target } => NodeSpec::Symlink(target),
                    SimNode::File { size } => NodeSpec::File(size),
                    SimNode::Unstatable => NodeSpec::File(0),
                };
                self.create(parent, name, node, at, true)
            }
            Mutation::Respell { parent, name, to } => {
                let (directory, mut entry) = self.located(parent, name)?;
                if to.is_empty() || to == name {
                    return Err(MutationError::InvalidName);
                }
                let folded = self.fold(directory, to);
                let own = self.fold(directory, name);
                if folded != own && self.lookup(directory, to).is_some() {
                    return Err(MutationError::Collision);
                }
                self.remove(directory, name);
                self.record(at, directory, name, entry.object, ChangeKind::Unbound);
                entry.name = to.clone();
                let object = entry.object;
                if entry.node == SimNode::Directory
                    && let Some(moved) = self.directories.get_mut(&object)
                {
                    moved.parent = Some((directory, to.clone()));
                }
                self.insert(directory, entry)?;
                self.record(at, directory, to, object, ChangeKind::Bound);
                Ok(object)
            }
            Mutation::Modify { parent, name, size } => {
                let (directory, entry) = self.located(parent, name)?;
                let key = self.order.key(&entry.name);
                let target = self
                    .directories
                    .get_mut(&directory)
                    .and_then(|directory| directory.entries.get_mut(&key))
                    .ok_or(MutationError::NotFound)?;
                if let SimNode::File { size: current } = &mut target.node {
                    *current = *size;
                }
                target.version += 1;
                target.modified = at;
                let object = target.object;
                self.record(at, directory, name, object, ChangeKind::Modified);
                Ok(object)
            }
            Mutation::MakeUnstatable { parent, name } => {
                let (directory, entry) = self.located(parent, name)?;
                if entry.node == SimNode::Directory {
                    return Err(MutationError::InvalidName);
                }
                let key = self.order.key(&entry.name);
                if let Some(target) = self
                    .directories
                    .get_mut(&directory)
                    .and_then(|directory| directory.entries.get_mut(&key))
                {
                    target.node = SimNode::Unstatable;
                }
                self.record(at, directory, name, entry.object, ChangeKind::Modified);
                Ok(entry.object)
            }
            Mutation::ReplaceWithFile { parent, name } => {
                let (directory, _) = self.located(parent, name)?;
                self.unbind(directory, name, at);
                self.create(parent, name, NodeSpec::File(0), at, true)
            }
        }
    }

    fn rename(
        &mut self,
        parent: &[Vec<u8>],
        name: &[u8],
        to_parent: &[Vec<u8>],
        to: &[u8],
        at: Tick,
    ) -> Result<ObjectId, MutationError> {
        if to.is_empty() || to == b"." || to == b".." {
            return Err(MutationError::InvalidName);
        }
        let (directory, mut entry) = self.located(parent, name)?;
        let Resolution::Directory(destination) = self.resolve(to_parent) else {
            return Err(MutationError::ParentUnavailable);
        };
        if entry.node == SimNode::Directory {
            let mut cursor = Some(destination);
            while let Some(ancestor) = cursor {
                if ancestor == entry.object {
                    return Err(MutationError::Cycle);
                }
                cursor = self
                    .directories
                    .get(&ancestor)
                    .and_then(|directory| directory.parent.as_ref().map(|(parent, _)| *parent));
            }
        }
        if destination == directory && self.fold(directory, to) == self.fold(directory, name) {
            return Err(MutationError::Collision); // a respelling, not a rename
        }
        if let Some(existing) = self.lookup(destination, to).cloned() {
            self.unbind(destination, &existing.name, at);
        }
        self.remove(directory, name);
        self.record(at, directory, name, entry.object, ChangeKind::Unbound);
        entry.name = to.to_vec();
        let object = entry.object;
        if entry.node == SimNode::Directory
            && let Some(moved) = self.directories.get_mut(&object)
        {
            moved.parent = Some((destination, to.to_vec()));
        }
        self.insert(destination, entry)?;
        self.record(at, destination, to, object, ChangeKind::Bound);
        Ok(object)
    }

    fn current(&self, directory: ObjectId, name: &[u8]) -> Option<ObjectId> {
        self.lookup(directory, name)
            .filter(|entry| entry.name == name)
            .map(|entry| entry.object)
    }

    /// Every binding state `name` could have shown at some instant of
    /// `interval`: the state at its start, then after each change inside it.
    fn states_during(
        &self,
        directory: ObjectId,
        name: &[u8],
        interval: ObservationInterval,
    ) -> Vec<Option<ObjectId>> {
        let Some(indices) = self.history.get(&(directory, name.to_vec())) else {
            return vec![self.current(directory, name)];
        };
        let first = &self.journal[indices[0]];
        let mut state = match first.change {
            ChangeKind::Bound => None,
            ChangeKind::Unbound | ChangeKind::Modified => Some(first.object),
        };
        let records: Vec<&JournalRecord> =
            indices.iter().map(|index| &self.journal[*index]).collect();
        let mut states = Vec::new();
        let mut opened = false;
        let mut start = 0;
        while start < records.len() {
            // One mutation's records apply together at one Tick.
            let group = records[start].group;
            let end = records[start..]
                .iter()
                .position(|record| record.group != group)
                .map_or(records.len(), |offset| start + offset);
            let at = records[start].at;
            if at > interval.end {
                break;
            }
            if at >= interval.start && !opened {
                states.push(state);
                opened = true;
            }
            for record in &records[start..end] {
                state = after_change(record, state);
            }
            if at >= interval.start {
                states.push(state);
            }
            start = end;
        }
        if !opened {
            states.push(state);
        }
        states
    }

    /// Names bound in `directory` at every instant of `interval` (to any
    /// object). A complete traversal over that interval must deliver them.
    fn names_bound_throughout(
        &self,
        directory: ObjectId,
        interval: ObservationInterval,
    ) -> Vec<Vec<u8>> {
        let mut candidates: std::collections::BTreeSet<Vec<u8>> = self
            .directories
            .get(&directory)
            .map(|entries| {
                entries
                    .entries
                    .values()
                    .map(|entry| entry.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        candidates.extend(
            self.history
                .keys()
                .filter(|(owner, _)| *owner == directory)
                .map(|(_, name)| name.clone()),
        );
        candidates
            .into_iter()
            .filter(|name| {
                self.states_during(directory, name, interval)
                    .iter()
                    .all(Option::is_some)
            })
            .collect()
    }
}

fn after_change(record: &JournalRecord, state: Option<ObjectId>) -> Option<ObjectId> {
    match record.change {
        ChangeKind::Bound | ChangeKind::Modified => Some(record.object),
        ChangeKind::Unbound => state.filter(|object| *object != record.object),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_browser::contract::Tick;
    use std::time::Duration;

    fn interval(start: u64, end: u64) -> ObservationInterval {
        ObservationInterval {
            start: Tick(start),
            end: Tick(end),
        }
    }

    #[test]
    fn signed_order_keys_match_the_contract_comparator() {
        let names: [&[u8]; 6] = [
            b"a",
            "中".as_bytes(),
            b"ab",
            "a中".as_bytes(),
            b"b",
            b"\x00",
        ];
        for order in [NativeOrder::JavaSigned, NativeOrder::Utf8Unsigned] {
            let comparator = order.comparator();
            for left in names {
                for right in names {
                    assert_eq!(
                        order.key(left).cmp(&order.key(right)),
                        comparator.compare(left, right).unwrap(),
                        "{order:?} {left:?} {right:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn lookup_folds_case_and_normalization_but_keeps_spelling() {
        let clock = SimClock::starting_at(Tick(1));
        let space = SimNamespace::filesystem(
            &clock,
            NativeOrder::Hashed { seed: 1 },
            LookupBehavior::CaseAndNormalizationInsensitive,
        );
        let root = space.root();
        let nfc = "Café".as_bytes();
        space.create_file(&[], nfc, 1).unwrap();
        assert_eq!(
            space.lookup(root, &to_nfd(b"caf\xc3\xa9")).unwrap().name,
            nfc
        );
        assert_eq!(
            space.create_file(&[], b"CAFE\xcc\x81", 1),
            Err(MutationError::Exists)
        );
        let nfd = to_nfd(nfc);
        assert_ne!(nfd, nfc);
        assert_eq!(to_nfc(&nfd), nfc);
        space
            .apply(&Mutation::Respell {
                parent: vec![],
                name: nfc.to_vec(),
                to: nfd.clone(),
            })
            .unwrap();
        assert_eq!(space.lookup(root, nfc).unwrap().name, nfd);
        let exact =
            SimNamespace::filesystem(&clock, NativeOrder::Utf8Unsigned, LookupBehavior::ByteExact);
        exact.create_file(&[], nfc, 1).unwrap();
        assert!(exact.lookup(exact.root(), &nfd).is_none());
    }

    #[test]
    fn journal_answers_presence_within_evidence_intervals() {
        let clock = SimClock::starting_at(Tick(10));
        let space =
            SimNamespace::filesystem(&clock, NativeOrder::Utf8Unsigned, LookupBehavior::ByteExact);
        let root = space.root();
        space.populate_files(&[], [b"old".to_vec()], 1).unwrap();
        let old = space.lookup(root, b"old").unwrap().object;
        clock.advance(Duration::from_millis(10)); // 20
        space
            .apply(&Mutation::Replace {
                parent: vec![],
                name: b"old".to_vec(),
            })
            .unwrap();
        let new = space.lookup(root, b"old").unwrap().object;
        assert_ne!(old, new);
        assert!(space.was_bound_during(root, b"old", old, interval(0, 19)));
        assert!(!space.was_bound_during(root, b"old", new, interval(0, 19)));
        // An atomic replacement shows both objects but never an absent name.
        assert!(space.was_bound_during(root, b"old", old, interval(20, 20)));
        assert!(space.was_bound_during(root, b"old", new, interval(20, 20)));
        assert!(!space.was_absent_during(root, b"old", interval(20, 20)));
        assert!(!space.was_absent_during(root, b"old", interval(21, 29)));
        assert!(space.was_absent_during(root, b"never", interval(0, 30)));
        assert_eq!(
            space.names_bound_throughout(root, interval(15, 25)),
            vec![b"old".to_vec()]
        );
        // Delete then create at the same Tick are two changes: a real gap.
        space
            .apply(&Mutation::Delete {
                parent: vec![],
                name: b"old".to_vec(),
            })
            .unwrap();
        let newest = space.create_file(&[], b"old", 1).unwrap();
        assert!(space.was_absent_during(root, b"old", interval(20, 20)));
        assert!(
            space
                .names_bound_throughout(root, interval(15, 25))
                .is_empty()
        );
        clock.advance(Duration::from_millis(10)); // 30
        space
            .apply(&Mutation::Rename {
                parent: vec![],
                name: b"old".to_vec(),
                to_parent: vec![],
                to: b"moved".to_vec(),
            })
            .unwrap();
        assert!(space.was_bound_during(root, b"moved", newest, interval(30, 40)));
        assert!(!space.was_bound_during(root, b"moved", newest, interval(0, 29)));
        assert!(!space.was_bound_during(root, b"moved", new, interval(0, 40)));
        assert_eq!(space.journal().len(), 6);
    }

    #[test]
    fn listing_resumes_strictly_after_a_key_and_reports_more() {
        let clock = SimClock::starting_at(Tick(1));
        let space =
            SimNamespace::filesystem(&clock, NativeOrder::JavaSigned, LookupBehavior::ByteExact);
        let names: Vec<Vec<u8>> = ["b", "a", "中", "a中", "ab"]
            .iter()
            .map(|name| name.as_bytes().to_vec())
            .collect();
        space.populate_files(&[], names, 0).unwrap();
        let root = space.root();
        let (first, more) = space.list_after(root, None, 2).unwrap();
        assert!(more);
        let first: Vec<&[u8]> = first
            .iter()
            .map(|(_, entry)| entry.name.as_slice())
            .collect();
        assert_eq!(first, ["中".as_bytes(), b"a"]);
        let after = space.key_of(b"a");
        let (rest, more) = space.list_after(root, Some(&after), 10).unwrap();
        assert!(!more);
        let rest: Vec<&[u8]> = rest
            .iter()
            .map(|(_, entry)| entry.name.as_slice())
            .collect();
        assert_eq!(rest, ["a中".as_bytes(), b"ab", b"b"]);
    }

    #[test]
    fn deleting_a_directory_journals_its_subtree_and_resolution_reports_the_gap() {
        let clock = SimClock::starting_at(Tick(1));
        let space =
            SimNamespace::filesystem(&clock, NativeOrder::Utf8Unsigned, LookupBehavior::ByteExact);
        let directory = space.create_directory(&[], b"d").unwrap();
        space.create_file(&sim_path(&[b"d"]), b"f", 1).unwrap();
        assert_eq!(
            space.resolve(&sim_path(&[b"d"])),
            Resolution::Directory(directory)
        );
        space
            .apply(&Mutation::ReplaceWithFile {
                parent: vec![],
                name: b"d".to_vec(),
            })
            .unwrap();
        assert_eq!(
            space.resolve(&sim_path(&[b"d"])),
            Resolution::NotDirectory { depth: 0 }
        );
        assert_eq!(
            space.resolve(&sim_path(&[b"x", b"y"])),
            Resolution::Missing { depth: 0 }
        );
        let unbound = space
            .journal()
            .iter()
            .filter(|record| record.change == ChangeKind::Unbound)
            .count();
        assert_eq!(unbound, 2);
    }
}
