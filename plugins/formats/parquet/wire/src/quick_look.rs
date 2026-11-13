//! The Quick Look Account contract and its assembly (ADR-0087).
//!
//! A picture is a *projection*, never a read: the Parquet projection
//! (`prisena_parquet::quick_look`) derives one from the arena its Session
//! already retained at Open, so nothing here — and nothing that calls it —
//! performs a stat, an open or a read.
//!
//! The TypeScript types and validators are generated from these types
//! (`bun run wire:write`); the plugin frontend's strict decoder
//! (`plugins/formats/parquet/frontend/quicklook/quickLookDecode.ts`) adds what
//! a schema cannot state: a cell that names an axis position the account does
//! not carry, an axis longer than the projection may publish, or a file layout
//! on a subject beneath the target.
//!
//! There are exactly two states of detail, and never a third that is both
//! elided and not fully loaded: **folded**, where a long axis is counted into
//! ranges so the whole layer is drawn in an elided form, and **all**, where
//! every member is a head and nothing is elided — or, past the bounds one
//! zero-I/O projection may publish, nothing is drawn at all.
//!
//! Beneath the contract sits the *assembly*: counting an axis into ranges,
//! bounding verbatim evidence to its byte budget, summing loads without
//! inventing a total for a reading one member does not declare, and weighing
//! every head by the cells it stands for. Those rules are the account rather
//! than one reading of the file, so the projection states its axes, its cells
//! and its words and hands them to [`Projection::finish`].

use std::collections::BTreeSet;

use prisena_model::CommandResult;
use prisena_model::wire::NON_EMPTY_PATTERN;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Limits
// ---------------------------------------------------------------------------

/// The bounds one zero-I/O projection may publish, mirrored in
/// `docs/ARCHITECTURE.md` "Capacity and performance limits" and in
/// `plugins/formats/parquet/frontend/quicklook/quickLookDecode.ts`.
///
/// The folded bounds are the shape of the drawn picture: consecutive heads
/// beyond them are counted into ranges, and a range may stand for any number of
/// members because nothing opens one. The `all` bounds are the shape of one
/// IPC payload: past any of them the account answers `notRetained` with its own
/// numbers rather than publishing a prefix of an axis, and the folded picture
/// stands. All six are owner-adjustable.
pub const QUICK_LOOK_FOLDED_MAX_ROWS: usize = 24;
pub const QUICK_LOOK_FOLDED_MAX_COLUMNS: usize = 48;
pub const QUICK_LOOK_FOLDED_MAX_CELLS: usize = 1_152;
pub const QUICK_LOOK_ALL_MAX_ROWS: usize = 2_048;
pub const QUICK_LOOK_ALL_MAX_COLUMNS: usize = 256;
pub const QUICK_LOOK_ALL_MAX_CELLS: usize = 32_768;
/// Regions one file layout may publish (ADR-0156): a file with more folds
/// consecutive Row Groups into ranges, and one that still has more publishes
/// no layout rather than a prefix of one.
pub const QUICK_LOOK_MAX_LAYOUT_REGIONS: usize = 512;
/// UTF-8 bytes, because these fields carry verbatim evidence.
pub const QUICK_LOOK_MAX_LABEL_BYTES: usize = 128;
pub const QUICK_LOOK_MAX_LEAD_BYTES: usize = 64;
/// UTF-8 bytes of one row filter, which is verbatim evidence travelling the
/// other way: the reader's own text, matched against labels bounded by
/// [`QUICK_LOOK_MAX_LABEL_BYTES`]. The same bound, because a needle longer than
/// any haystack could only ever match nothing.
pub const QUICK_LOOK_MAX_ROW_FILTER_BYTES: usize = 128;

// ---------------------------------------------------------------------------
// Request
// ---------------------------------------------------------------------------

/// Which node of the Session's retained structure the picture is drawn for.
///
/// A Parquet Page is deliberately absent: a leaf has no members to cross, so it
/// is not a subject at all.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum QuickLookSubject {
    #[serde(rename_all = "camelCase")]
    Target {
        /// The rows this subject is about, as the reader's own text.
        ///
        /// Part of the *subject* and never a state of one (the owner's decision
        /// of 2026-09-12): a filtered target has its own folded/all pair, its
        /// own remembered ask and its own bounds, so a picture is never both
        /// elided and partially filtered — and a table whose whole `all` is
        /// refused has an exit, because the bounds are computed on the rows
        /// that matched.
        ///
        /// Absent — not empty — when the whole target is the subject, so
        /// `{ "kind": "target" }` is byte-identical on the wire in both
        /// directions for every reader that never filtered anything.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(length(min = 1, max = "QUICK_LOOK_MAX_ROW_FILTER_BYTES"))]
        row_filter: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    ParquetRowGroup { row_group: usize },
    #[serde(rename_all = "camelCase")]
    ParquetColumnChunk { row_group: usize, column: usize },
}

impl QuickLookSubject {
    /// The whole target, unfiltered: what every Route asks for.
    pub const fn target() -> Self {
        Self::Target { row_filter: None }
    }

    /// The trimmed row filter this subject carries, or a contextual error when
    /// it carries one this contract may not publish.
    ///
    /// Trimmed here rather than at the boundary because the trim decides
    /// identity: `"east"` and `"east "` are one subject, and two keys for one
    /// picture would project it twice and remember the reader's ask under
    /// whichever of them they last typed. A filter that is empty after the trim
    /// is refused rather than ignored — a caller asking for "the rows matching
    /// nothing in particular" has lost track of which subject it wanted, and
    /// answering the whole target would silently draw a different one.
    pub fn row_filter(&self) -> CommandResult<Option<&str>> {
        let Self::Target {
            row_filter: Some(text),
        } = self
        else {
            return Ok(None);
        };
        if text.len() > QUICK_LOOK_MAX_ROW_FILTER_BYTES {
            return Err(format!(
                "A Quick Look row filter may be at most {QUICK_LOOK_MAX_ROW_FILTER_BYTES} UTF-8 bytes, and this one is {}",
                text.len()
            ));
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(
                "A Quick Look row filter that is empty is not a subject; ask for the whole target instead"
                    .to_string(),
            );
        }
        Ok(Some(trimmed))
    }
}

/// How much of one subject's layer the picture draws.
///
/// Two states and no third: the whole layer elided into ranges, or the whole
/// layer member by member. Once a reader has asked for `All` nothing may be
/// elided any more, on either axis, which is why there is no cap, no window and
/// no opened range beside these.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum QuickLookDetail {
    /// The Route's ask, and the default a request without the field parses as.
    #[default]
    Folded,
    /// The strip's ask.
    All,
}

impl QuickLookDetail {
    pub const fn max_rows(self) -> usize {
        match self {
            Self::Folded => QUICK_LOOK_FOLDED_MAX_ROWS,
            Self::All => QUICK_LOOK_ALL_MAX_ROWS,
        }
    }

    pub const fn max_columns(self) -> usize {
        match self {
            Self::Folded => QUICK_LOOK_FOLDED_MAX_COLUMNS,
            Self::All => QUICK_LOOK_ALL_MAX_COLUMNS,
        }
    }

    pub const fn max_cells(self) -> usize {
        match self {
            Self::Folded => QUICK_LOOK_FOLDED_MAX_CELLS,
            Self::All => QUICK_LOOK_ALL_MAX_CELLS,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuickLookRequest {
    pub subject: QuickLookSubject,
    /// Absent means [`QuickLookDetail::Folded`], because the Route never asks
    /// for anything else.
    #[serde(default)]
    pub detail: QuickLookDetail,
}

impl QuickLookRequest {
    /// One whole subject in one state, which is what every caller but a filter
    /// asks for.
    pub const fn new(subject: QuickLookSubject, detail: QuickLookDetail) -> Self {
        Self { subject, detail }
    }

    /// The trimmed row filter this request's subject carries (see
    /// [`QuickLookSubject::row_filter`]).
    pub fn row_filter(&self) -> CommandResult<Option<&str>> {
        self.subject.row_filter()
    }
}

/// `schemaVersion` of a [`QuickLookSeedV1`].
pub const QUICK_LOOK_SEED_SCHEMA_V1: &str = "prisena-parquet-quick-look-seed-v1";

prisena_model::constant_schemas! {
    /// The constant `schemaVersion` of a [`QuickLookSeedV1`].
    quick_look_seed_schema = QUICK_LOOK_SEED_SCHEMA_V1;
}

/// The payload of a Quick Look `custom` block: the subject its renderer asks
/// the plugin's Quick Look projection for.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuickLookSeedV1 {
    /// [`QUICK_LOOK_SEED_SCHEMA_V1`].
    #[schemars(schema_with = "quick_look_seed_schema")]
    pub schema_version: String,
    pub subject: QuickLookSubject,
}

impl QuickLookSeedV1 {
    pub fn new(subject: QuickLookSubject) -> Self {
        Self {
            schema_version: QUICK_LOOK_SEED_SCHEMA_V1.into(),
            subject,
        }
    }
}

// ---------------------------------------------------------------------------
// Account
// ---------------------------------------------------------------------------

/// The format's own words, as keys the frontend catalog renders.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum QuickLookAxisKind {
    RowGroup,
    Column,
    Page,
    PagePosition,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum QuickLookLeafKind {
    Page,
    File,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum QuickLookRecordWord {
    Rows,
    Values,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum QuickLookFlag {
    Dictionary,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuickLookLoad {
    pub bytes: u64,
    /// Null when this layer declares no such reading.
    #[schemars(default)]
    pub records: Option<u64>,
    #[schemars(default)]
    pub delete_records: Option<u64>,
    pub leaves: u64,
}

/// Typed identity of a node the picture can open. Never a route.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum QuickLookIdentity {
    #[serde(rename_all = "camelCase")]
    ParquetRowGroup { row_group: usize },
    #[serde(rename_all = "camelCase")]
    ParquetColumnChunk { row_group: usize, column: usize },
    #[serde(rename_all = "camelCase")]
    ParquetPage {
        row_group: usize,
        column: usize,
        page: usize,
    },
    /// One leaf Column of the file, which is a node of the schema rather than
    /// of any one Row Group: its page is the Schema field page, addressed by
    /// the field id the Overview minted from the leaf's dotted path. The
    /// ordinal travels beside it because the picture's own axis is ordinal, and
    /// the two together are what a head opens.
    #[serde(rename_all = "camelCase")]
    ParquetColumn {
        column: usize,
        #[schemars(length(min = 1, max = "QUICK_LOOK_MAX_LABEL_BYTES"))]
        field_id: String,
    },
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuickLookHead {
    #[schemars(regex = "NON_EMPTY_PATTERN")]
    pub key: String,
    /// Verbatim evidence (a column path, `p3`); never translated.
    #[schemars(length(min = 1, max = "QUICK_LOOK_MAX_LABEL_BYTES"))]
    pub label: String,
    #[schemars(length(min = 1, max = "QUICK_LOOK_MAX_LABEL_BYTES"))]
    pub short: String,
    pub load: QuickLookLoad,
    #[schemars(default)]
    pub identity: Option<QuickLookIdentity>,
    /// Present on a folded range: how many heads it stands for.
    #[schemars(default, range(min = 1))]
    pub folded: Option<u32>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuickLookCell {
    pub row: usize,
    pub column: usize,
    pub load: QuickLookLoad,
    #[schemars(default)]
    pub identity: Option<QuickLookIdentity>,
    pub flags: Vec<QuickLookFlag>,
}

/// What one byte region of the target file holds, as its footer declares it
/// (ADR-0156). A Row Group's pages and bloom filters come first and repeat per
/// Row Group; the indexes, the footer and its 8-byte tail follow; bytes no
/// declaration covers are said as such rather than folded into a neighbour.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum QuickLookRegionKind {
    /// The leading `PAR1`.
    Magic,
    Pages,
    BloomFilters,
    /// Several Row Groups' pages and bloom filters as one range, because the
    /// file declares more regions than one layout may publish.
    RowGroups,
    ColumnIndex,
    OffsetIndex,
    Footer,
    /// The footer's length and the trailing `PAR1`.
    Tail,
    Undeclared,
}

/// The first and last Row Group whose structures one region holds.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuickLookRowGroupRange {
    pub first: usize,
    pub last: usize,
}

/// One contiguous run of one kind, in byte order: bytes `start..end`, or —
/// for a structure the footer places without a length — the point `start`
/// with no `end`, whose bytes are then no declaration's and are said as such.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuickLookRegion {
    pub kind: QuickLookRegionKind,
    pub start: u64,
    /// Exclusive; absent when the length is not declared.
    #[schemars(default)]
    pub end: Option<u64>,
    /// Whose structures it holds; absent for the file's own regions.
    #[schemars(default)]
    pub row_groups: Option<QuickLookRowGroupRange>,
    /// The structures it holds: Column Chunks' page runs, bloom filters or
    /// index entries.
    pub count: u64,
}

/// One kind's bytes and structures over the whole file, counted before any
/// fold, and how many of its structures declare no length.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuickLookRegionTotal {
    pub kind: QuickLookRegionKind,
    pub bytes: u64,
    pub count: u64,
    pub unknown_lengths: u64,
}

/// The target file's layout as its retained footer declares it (ADR-0156),
/// derived with no source I/O: every byte from the first to the last, in
/// order, in the region that declares it or in an `undeclared` one.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuickLookFileLayout {
    pub file_bytes: u64,
    /// The footer's own bytes, without the tail that locates it.
    pub footer_bytes: u64,
    /// The footer's format version, where it states a positive one.
    #[schemars(default)]
    pub version: Option<u32>,
    pub row_groups: u64,
    pub column_chunks: u64,
    #[schemars(length(max = "QUICK_LOOK_MAX_LAYOUT_REGIONS"))]
    pub regions: Vec<QuickLookRegion>,
    /// One per kind the file holds, in the kinds' order.
    pub totals: Vec<QuickLookRegionTotal>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum QuickLookCoverage {
    Complete {
        leaves: u64,
    },
    NotApplicable {
        #[schemars(regex = "NON_EMPTY_PATTERN")]
        reason: String,
    },
    NotRetained {
        #[schemars(regex = "NON_EMPTY_PATTERN")]
        axis: String,
        attempted: u64,
        limit: u64,
    },
}

/// What a filter kept, counted in members and before anything folded.
///
/// `matched` and `of` are member counts rather than drawn heads because the
/// drawn heads are the fold's reading: a filtered account that folded 300
/// matching Row Groups into 24 ranges still matched 300 of them, and "24 of
/// 5,000" would state the bound where the reader asked about the file.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuickLookRowFilter {
    /// The text the rows were matched against, trimmed as the subject carries it.
    #[schemars(length(min = 1, max = "QUICK_LOOK_MAX_ROW_FILTER_BYTES"))]
    pub text: String,
    pub matched: u64,
    pub of: u64,
}

/// The scale a filtered picture is coloured on: the WHOLE subject's load and
/// the crossings it is spread over (the owner's decision of 2026-09-12).
///
/// A filtered picture that recomputed its even share over the rows that
/// survived would recolour every cell as the list shortened, and a coordinate
/// that reads red beside three peers and yellow beside five hundred is a
/// reading of the filter rather than of the table. So the share is the
/// unfiltered subject's, published here because only the projection can still
/// see the rows the filter dropped.
///
/// `crossings` counts the crossings the whole subject's cells actually occupy,
/// which is the denominator the frontend's own even share divides by — not the
/// full rectangle of the two axes, because a sparse layout would then spread
/// its load over crossings nothing was ever written at.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuickLookScale {
    pub load: QuickLookLoad,
    pub crossings: u64,
}

/// A picture is always a projection of retained evidence, so this is the only
/// provenance the account can carry.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum QuickLookProvenance {
    AccountDerived,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuickLookAccount {
    pub subject: QuickLookSubject,
    pub detail: QuickLookDetail,
    pub row_kind: QuickLookAxisKind,
    pub column_kind: QuickLookAxisKind,
    pub rows_native: bool,
    pub columns_native: bool,
    pub leaf_kind: QuickLookLeafKind,
    pub record_word: QuickLookRecordWord,
    /// Bounded by the `detail`'s own maxima; the schema states the `all` ones.
    #[schemars(length(max = "QUICK_LOOK_ALL_MAX_ROWS"))]
    pub rows: Vec<QuickLookHead>,
    #[schemars(length(max = "QUICK_LOOK_ALL_MAX_COLUMNS"))]
    pub columns: Vec<QuickLookHead>,
    #[schemars(length(max = "QUICK_LOOK_ALL_MAX_CELLS"))]
    pub cells: Vec<QuickLookCell>,
    /// The file's layout, only on a `target` subject; a layer beneath it
    /// inherits nothing.
    #[schemars(default)]
    pub layout: Option<QuickLookFileLayout>,
    /// What the subject's row filter kept, and only when it carries one, so an
    /// unfiltered account is byte-identical to the one this contract shipped
    /// before filters existed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_filter: Option<QuickLookRowFilter>,
    /// The whole subject's scale, published under the same condition and for
    /// the same reason: a picture the reader narrowed is still coloured on the
    /// table.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<QuickLookScale>,
    pub coverage: QuickLookCoverage,
    pub provenance: QuickLookProvenance,
    /// Labels the account had to fold or shorten, as terms the caption states.
    #[schemars(inner(regex = "NON_EMPTY_PATTERN"))]
    pub notes: Vec<String>,
}

impl QuickLookAccount {
    /// One account with no picture and the reason there is none.
    ///
    /// The axis words still have to be something, so they name the shape the
    /// format would have had; the coverage is what the card reads. Both details
    /// answer the same account, because there is nothing to fold and nothing
    /// more to load.
    pub fn not_applicable(
        subject: QuickLookSubject,
        detail: QuickLookDetail,
        reason: String,
    ) -> Self {
        Self {
            subject,
            detail,
            row_kind: QuickLookAxisKind::RowGroup,
            column_kind: QuickLookAxisKind::Column,
            rows_native: true,
            columns_native: true,
            leaf_kind: QuickLookLeafKind::File,
            record_word: QuickLookRecordWord::Rows,
            rows: Vec::new(),
            columns: Vec::new(),
            cells: Vec::new(),
            layout: None,
            row_filter: None,
            scale: None,
            coverage: QuickLookCoverage::NotApplicable { reason },
            provenance: QuickLookProvenance::AccountDerived,
            notes: Vec::new(),
        }
    }

    /// The leaf count this account's coverage states, or none when the coverage
    /// is not a complete reading.
    pub fn coverage_leaves(&self) -> Option<u64> {
        match self.coverage {
            QuickLookCoverage::Complete { leaves } => Some(leaves),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Axes, folding and assembly
// ---------------------------------------------------------------------------

/// One head before folding decides whether it survives as itself.
///
/// A head carries no reading of its own. Every margin is the sum of the cells
/// the account draws for it, so the two margins and the grid always reconcile:
/// a Row Group's declared row count and a Column Chunk's declared compressed
/// size are facts of their own pages, not totals this picture could put beside
/// a column total that counts something else.
pub struct AxisHead {
    pub key: String,
    pub label: String,
    pub short: String,
    pub identity: Option<QuickLookIdentity>,
}

/// One cell as the format read it, before folding decides which slot draws it.
pub struct SourceCell {
    pub row: usize,
    pub column: usize,
    pub load: QuickLookLoad,
    pub identity: Option<QuickLookIdentity>,
    pub flags: Vec<QuickLookFlag>,
}

/// Everything one account needs before the filter, the fold and the bounds are
/// applied.
///
/// It states no subject: the account's subject is the request's, so that a
/// format cannot publish a picture for a subject other than the one it was
/// asked for — which is exactly what a projection that rebuilt the subject
/// without the row filter would do.
pub struct Projection {
    pub row_kind: QuickLookAxisKind,
    pub column_kind: QuickLookAxisKind,
    pub rows_native: bool,
    pub columns_native: bool,
    pub leaf_kind: QuickLookLeafKind,
    pub record_word: QuickLookRecordWord,
    /// How the fold note names this axis' members, in the format's own plural.
    pub row_noun: &'static str,
    pub column_noun: &'static str,
    pub rows: Vec<AxisHead>,
    pub columns: Vec<AxisHead>,
    pub cells: Vec<SourceCell>,
    pub layout: Option<QuickLookFileLayout>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Group {
    start: usize,
    /// Exclusive.
    end: usize,
}

impl Group {
    const fn len(self) -> usize {
        self.end - self.start
    }

    const fn is_folded(self) -> bool {
        self.len() > 1
    }
}

#[derive(Debug)]
enum AxisLayout {
    Groups(Vec<Group>),
    /// Longer than the `all` state may publish, so the account publishes none
    /// of it rather than a prefix.
    Overflow {
        attempted: usize,
        limit: usize,
    },
}

impl Projection {
    /// Filter, fold or lay out, bound and weigh one projection into the account
    /// the card reads.
    ///
    /// The whole request rather than its state of detail, because the request
    /// carries two things the account must obey and one of them is easy to
    /// forget: a subject's row filter is applied here, once, so that no format
    /// can publish an unfiltered picture for a filtered subject (Phase 13, V2).
    pub fn finish(
        mut self,
        request: &QuickLookRequest,
        notes: NoteBook,
    ) -> CommandResult<QuickLookAccount> {
        // Before the fold and before the bounds: the reader asked about the
        // rows that match, so those are the rows the two states of detail and
        // the three capacities are about. It is also the one exit a table whose
        // whole `all` is refused has (Phase 13).
        let (row_filter, scale) = self.apply_row_filter(request.row_filter()?);
        self.finish_filtered(request, notes, row_filter, scale)
    }

    fn finish_filtered(
        self,
        request: &QuickLookRequest,
        mut notes: NoteBook,
        row_filter: Option<QuickLookRowFilter>,
        scale: Option<QuickLookScale>,
    ) -> CommandResult<QuickLookAccount> {
        let detail = request.detail;
        let row_layout = axis_layout(self.rows.len(), detail.max_rows(), detail);
        let column_layout = axis_layout(self.columns.len(), detail.max_columns(), detail);

        let row_groups = match row_layout {
            AxisLayout::Groups(groups) => groups,
            AxisLayout::Overflow { attempted, limit } => {
                return Ok(self.bounded_out(
                    request,
                    &row_filter,
                    scale,
                    Axis::Rows.word(),
                    attempted,
                    limit,
                ));
            }
        };
        let column_groups = match column_layout {
            AxisLayout::Groups(groups) => groups,
            AxisLayout::Overflow { attempted, limit } => {
                return Ok(self.bounded_out(
                    request,
                    &row_filter,
                    scale,
                    Axis::Columns.word(),
                    attempted,
                    limit,
                ));
            }
        };
        let crossed = crossed_cells(row_groups.len(), column_groups.len())?;
        if crossed > detail.max_cells() {
            return Ok(self.bounded_out(
                request,
                &row_filter,
                scale,
                CELLS_AXIS,
                crossed,
                detail.max_cells(),
            ));
        }
        let rows_folded = row_groups.iter().any(|group| group.is_folded());
        let columns_folded = column_groups.iter().any(|group| group.is_folded());

        if rows_folded {
            notes.state(format!(
                "{} {} folded into {} ranges",
                self.rows.len(),
                self.row_noun,
                row_groups.len()
            ));
        }
        if columns_folded {
            notes.state(format!(
                "{} {} folded into {} ranges",
                self.columns.len(),
                self.column_noun,
                column_groups.len()
            ));
        }

        let row_of = group_index(&row_groups, self.rows.len());
        let column_of = group_index(&column_groups, self.columns.len());

        let width = column_groups.len();
        let mut accumulators: Vec<CellSum> = vec![CellSum::default(); row_groups.len() * width];
        for cell in &self.cells {
            let (Some(row), Some(column)) = (
                row_of.get(cell.row).copied(),
                column_of.get(cell.column).copied(),
            ) else {
                continue;
            };
            let folded = row_groups[row].is_folded() || column_groups[column].is_folded();
            let slot = &mut accumulators[row * width + column];
            let first = !slot.present;
            slot.present = true;
            slot.load.add(cell.load);
            slot.flags.extend(cell.flags.iter().copied());
            // A slot standing for more than one source cell — because an axis
            // folded, or because two nodes of the format crossed at the same
            // position — is a reading of several, and the contract has no
            // identity for "these nodes".
            let exact = first && !folded;
            slot.identity = if exact { cell.identity.clone() } else { None };
        }

        let mut leaves = 0_u64;
        let mut cells = Vec::new();
        for (index, slot) in accumulators.iter().enumerate() {
            if !slot.present {
                continue;
            }
            let load = slot.load.finish();
            leaves = leaves.saturating_add(load.leaves);
            cells.push(QuickLookCell {
                row: index / width,
                column: index % width,
                load,
                identity: slot.identity.clone(),
                flags: slot.flags.iter().copied().collect(),
            });
        }

        // Every head is measured by the cells it stands for, which the loop
        // above already aggregated per group. Folding therefore changes how the
        // picture is drawn and never what it weighs.
        let rows = fold_heads(&self.rows, &row_groups, Axis::Rows, &mut notes, |ordinal| {
            let mut sum = LoadSum::default();
            for column in 0..width {
                let slot = &accumulators[ordinal * width + column];
                if slot.present {
                    sum.add(slot.load.finish());
                }
            }
            sum
        });
        let columns = fold_heads(
            &self.columns,
            &column_groups,
            Axis::Columns,
            &mut notes,
            |ordinal| {
                let mut sum = LoadSum::default();
                for row in 0..row_groups.len() {
                    let slot = &accumulators[row * width + ordinal];
                    if slot.present {
                        sum.add(slot.load.finish());
                    }
                }
                sum
            },
        );

        // Every published load is a JSON number on the wire. A reading above
        // what a JSON reader keeps exact would reach the strict decoder rounded
        // and be refused, taking the whole picture with it; so a count that
        // large is published as undeclared, a size at the bound, and the
        // account says how many readings it withheld.
        let mut withheld = 0_usize;
        let rows: Vec<QuickLookHead> = rows
            .into_iter()
            .map(|head| QuickLookHead {
                load: publishable(head.load, &mut withheld),
                ..head
            })
            .collect();
        let columns: Vec<QuickLookHead> = columns
            .into_iter()
            .map(|head| QuickLookHead {
                load: publishable(head.load, &mut withheld),
                ..head
            })
            .collect();
        let cells: Vec<QuickLookCell> = cells
            .into_iter()
            .map(|cell| QuickLookCell {
                load: publishable(cell.load, &mut withheld),
                ..cell
            })
            .collect();
        let scale = scale.map(|scale| QuickLookScale {
            load: publishable(scale.load, &mut withheld),
            ..scale
        });
        if withheld > 0 {
            notes.state(format!(
                "{withheld} readings exceed {QUICK_LOOK_MAX_SAFE_READING}, the largest count a JSON reader keeps exact, and are published as undeclared counts or bounded sizes"
            ));
        }

        Ok(QuickLookAccount {
            subject: request.subject.clone(),
            detail,
            row_kind: self.row_kind,
            column_kind: self.column_kind,
            rows_native: self.rows_native,
            columns_native: self.columns_native,
            leaf_kind: self.leaf_kind,
            record_word: self.record_word,
            rows,
            columns,
            cells,
            layout: self.layout,
            row_filter,
            scale,
            coverage: QuickLookCoverage::Complete { leaves },
            provenance: QuickLookProvenance::AccountDerived,
            notes: notes.finish(),
        })
    }

    /// Narrow the rows to the ones whose label holds `filter`, and read the
    /// whole subject's scale before they are gone.
    ///
    /// Case-insensitively on both sides, which is the rule the frontend applied
    /// while the filter was a client-side reading: a reader typing `east` is
    /// asking about `region=EAST`, and a filter that answered nothing because
    /// the evidence is upper case would read as a subject with no east rows.
    ///
    /// Every column head survives, with or without a surviving cell, so the
    /// column set is stable across filters: a matrix whose columns appeared and
    /// disappeared as the reader typed would move every cell it kept.
    fn apply_row_filter(
        &mut self,
        filter: Option<&str>,
    ) -> (Option<QuickLookRowFilter>, Option<QuickLookScale>) {
        let Some(filter) = filter else {
            return (None, None);
        };
        let scale = self.subject_scale();
        let of = self.rows.len() as u64;
        let needle = filter.to_lowercase();
        // Where each source row moved to, `None` for one the filter dropped,
        // built before the rows move so the cells can follow them.
        let mut moved: Vec<Option<usize>> = Vec::with_capacity(self.rows.len());
        let mut matched = 0_usize;
        for head in &self.rows {
            if head.label.to_lowercase().contains(&needle) {
                moved.push(Some(matched));
                matched += 1;
            } else {
                moved.push(None);
            }
        }
        self.rows = std::mem::take(&mut self.rows)
            .into_iter()
            .zip(&moved)
            .filter_map(|(head, at)| at.is_some().then_some(head))
            .collect();
        self.cells = std::mem::take(&mut self.cells)
            .into_iter()
            .filter_map(|cell| {
                let row = (*moved.get(cell.row)?)?;
                Some(SourceCell { row, ..cell })
            })
            .collect();
        (
            Some(QuickLookRowFilter {
                text: filter.to_string(),
                matched: matched as u64,
                of,
            }),
            Some(scale),
        )
    }

    /// The whole subject's load and the crossings its cells occupy, which is
    /// the denominator a filtered picture's colours are read against.
    ///
    /// A cell addressing a position neither axis carries is left out, exactly
    /// as the assembly leaves it out of the grid: the scale has to be the same
    /// reading as the unfiltered account's own totals, or a filtered picture
    /// would be coloured against a table nobody could see.
    fn subject_scale(&self) -> QuickLookScale {
        let mut load = LoadSum::default();
        let mut occupied: BTreeSet<(usize, usize)> = BTreeSet::new();
        for cell in &self.cells {
            if cell.row >= self.rows.len() || cell.column >= self.columns.len() {
                continue;
            }
            load.add(cell.load);
            occupied.insert((cell.row, cell.column));
        }
        QuickLookScale {
            load: load.finish(),
            crossings: occupied.len() as u64,
        }
    }

    /// A bound this projection may not publish, stated as the filtered
    /// subject's own refusal: what the filter kept and the scale the picture
    /// would have been coloured on are readings of the subject, and a refusal
    /// that dropped them would leave the card unable to say which subject it
    /// could not draw.
    fn bounded_out(
        self,
        request: &QuickLookRequest,
        row_filter: &Option<QuickLookRowFilter>,
        scale: Option<QuickLookScale>,
        axis: &str,
        attempted: usize,
        limit: usize,
    ) -> QuickLookAccount {
        QuickLookAccount {
            row_filter: row_filter.clone(),
            scale,
            ..self.not_retained(request, axis, attempted as u64, limit as u64)
        }
    }

    /// An axis this account may not publish. The picture states the axis, what
    /// it tried to draw and what it may draw, and draws nothing.
    ///
    /// The axis is named rather than typed because three different bounds reach
    /// here: the `all` state's own row, column and cell capacities, whose words
    /// are `rows`, `columns` and `cells`, and a retention budget the arena hit
    /// at Open, whose word is the population the Session could not keep.
    pub fn not_retained(
        self,
        request: &QuickLookRequest,
        axis: &str,
        attempted: u64,
        limit: u64,
    ) -> QuickLookAccount {
        QuickLookAccount {
            subject: request.subject.clone(),
            detail: request.detail,
            row_kind: self.row_kind,
            column_kind: self.column_kind,
            rows_native: self.rows_native,
            columns_native: self.columns_native,
            leaf_kind: self.leaf_kind,
            record_word: self.record_word,
            rows: Vec::new(),
            columns: Vec::new(),
            cells: Vec::new(),
            layout: self.layout,
            // A picture with no axes filtered nothing and was coloured by
            // nothing, so it states neither reading.
            row_filter: None,
            scale: None,
            coverage: QuickLookCoverage::NotRetained {
                axis: axis.to_string(),
                attempted,
                limit,
            },
            provenance: QuickLookProvenance::AccountDerived,
            notes: Vec::new(),
        }
    }
}

/// The two axes, named for the keys and the words a fold and a refusal print.
///
/// This is deliberately not part of the contract: no request names an axis any
/// more, so the enum exists only so the wording is written once.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Axis {
    Rows,
    Columns,
}

impl Axis {
    const fn word(self) -> &'static str {
        match self {
            Self::Rows => "rows",
            Self::Columns => "columns",
        }
    }
}

/// The word a refusal uses when neither axis alone was too long but their
/// crossing was.
const CELLS_AXIS: &str = "cells";

/// Fold `total` heads into at most `limit` consecutive ranges.
///
/// The split is even rather than "keep the first twenty-four and bundle the
/// rest": a picture whose last row stands for two hundred Row Groups and whose
/// first twenty-three stand for one each is a reading of the cap, not of the
/// file. A range may stand for any number of members, because nothing opens
/// one — the reader who wants members asks for `all` instead.
fn fold_axis(total: usize, limit: usize) -> Vec<Group> {
    if total <= limit {
        return (0..total)
            .map(|index| Group {
                start: index,
                end: index + 1,
            })
            .collect();
    }
    (0..limit)
        .map(|index| Group {
            start: index * total / limit,
            end: (index + 1) * total / limit,
        })
        .collect()
}

/// The key a folded head publishes, which is how the card tells two ranges of
/// one axis apart.
fn group_key(axis: Axis, group: Group) -> String {
    format!("{}:{}-{}", axis.word(), group.start, group.end - 1)
}

/// How one axis is drawn in one state of detail.
///
/// `Folded` never refuses: whatever the axis' length, it is counted into at
/// most `limit` ranges. `All` folds nothing, so an axis past `limit` is one the
/// account may not publish at all.
fn axis_layout(total: usize, limit: usize, detail: QuickLookDetail) -> AxisLayout {
    if matches!(detail, QuickLookDetail::All) && total > limit {
        return AxisLayout::Overflow {
            attempted: total,
            limit,
        };
    }
    AxisLayout::Groups(fold_axis(total, limit))
}

/// Map each source position to the group that draws it.
///
/// The groups always tile the whole axis — both states draw every member, one
/// as itself and one inside a range — so every position has a group.
fn group_index(groups: &[Group], total: usize) -> Vec<usize> {
    let mut index = vec![0; total];
    for (ordinal, group) in groups.iter().enumerate() {
        let end = group.end.min(total);
        if group.start >= end {
            continue;
        }
        for position in &mut index[group.start..end] {
            *position = ordinal;
        }
    }
    index
}

fn fold_heads(
    heads: &[AxisHead],
    groups: &[Group],
    axis: Axis,
    notes: &mut NoteBook,
    mut measured: impl FnMut(usize) -> LoadSum,
) -> Vec<QuickLookHead> {
    groups
        .iter()
        .copied()
        .enumerate()
        .map(|(ordinal, group)| {
            let first = &heads[group.start];
            let last = &heads[group.end - 1];
            let load = measured(ordinal).finish();
            if group.is_folded() {
                QuickLookHead {
                    key: group_key(axis, group),
                    label: notes.bounded(
                        format!("{} → {}", first.label, last.label),
                        QUICK_LOOK_MAX_LABEL_BYTES,
                    ),
                    short: notes.bounded(
                        format!("{}–{}", first.short, last.short),
                        QUICK_LOOK_MAX_LABEL_BYTES,
                    ),
                    load,
                    // A range stands for several heads, so it cannot carry one
                    // head's identity: publishing the first member's would make
                    // a fold silently drillable as the thing it summarises.
                    identity: None,
                    folded: Some(group.len() as u32),
                }
            } else {
                QuickLookHead {
                    key: first.key.clone(),
                    label: first.label.clone(),
                    short: first.short.clone(),
                    load,
                    identity: first.identity.clone(),
                    folded: None,
                }
            }
        })
        .collect()
}

/// The cells one layout would draw, or an error when the crossing is one no
/// projection could even count.
///
/// Whether that many cells may be *published* is the detail's own question, and
/// the answer to it is a refusal the card reads rather than a failed command.
fn crossed_cells(rows: usize, columns: usize) -> CommandResult<usize> {
    rows.checked_mul(columns).ok_or_else(|| {
        "A Quick Look Account crossed more cells than this projection can count".to_string()
    })
}

/// One running total of loads that never invents a reading a member withheld.
#[derive(Clone, Copy, Debug)]
pub struct LoadSum {
    bytes: u64,
    records: Option<u64>,
    delete_records: Option<u64>,
    leaves: u64,
}

impl Default for LoadSum {
    fn default() -> Self {
        Self {
            bytes: 0,
            records: Some(0),
            delete_records: Some(0),
            leaves: 0,
        }
    }
}

impl LoadSum {
    pub fn add(&mut self, load: QuickLookLoad) {
        self.bytes = self.bytes.saturating_add(load.bytes);
        self.leaves = self.leaves.saturating_add(load.leaves);
        // One member that declares no count makes the total unknowable rather
        // than smaller, so the sum becomes none instead of skipping it. Both
        // record readings obey the same rule.
        self.records = sum(self.records, load.records);
        self.delete_records = sum(self.delete_records, load.delete_records);
    }

    pub fn finish(self) -> QuickLookLoad {
        QuickLookLoad {
            bytes: self.bytes,
            records: self.records,
            delete_records: self.delete_records,
            leaves: self.leaves,
        }
    }
}

fn sum(total: Option<u64>, value: Option<u64>) -> Option<u64> {
    match (total, value) {
        (Some(total), Some(value)) => Some(total.saturating_add(value)),
        _ => None,
    }
}

/// The largest count a JSON reader keeps exact (2^53 − 1). The contract
/// publishes every load as a JSON number, so a reading above this would be
/// rounded by the reader and refused by the strict decoder.
pub const QUICK_LOOK_MAX_SAFE_READING: u64 = 9_007_199_254_740_991;

fn publishable_count(value: Option<u64>, withheld: &mut usize) -> Option<u64> {
    match value {
        Some(count) if count > QUICK_LOOK_MAX_SAFE_READING => {
            *withheld += 1;
            None
        }
        other => other,
    }
}

fn publishable_size(value: u64, withheld: &mut usize) -> u64 {
    if value > QUICK_LOOK_MAX_SAFE_READING {
        *withheld += 1;
        QUICK_LOOK_MAX_SAFE_READING
    } else {
        value
    }
}

/// A load every JSON reader receives exact: counts above the safe range are
/// withheld as undeclared, sizes are bounded, and the caller counts both.
fn publishable(load: QuickLookLoad, withheld: &mut usize) -> QuickLookLoad {
    QuickLookLoad {
        bytes: publishable_size(load.bytes, withheld),
        records: publishable_count(load.records, withheld),
        delete_records: publishable_count(load.delete_records, withheld),
        leaves: publishable_size(load.leaves, withheld),
    }
}

/// The null-preserving margin of a set of loads, which is what every head and
/// every reconciliation test measures.
pub fn margin(loads: impl Iterator<Item = QuickLookLoad>) -> QuickLookLoad {
    let mut sum = LoadSum::default();
    for load in loads {
        sum.add(load);
    }
    sum.finish()
}

#[derive(Clone, Default)]
struct CellSum {
    present: bool,
    load: LoadSum,
    identity: Option<QuickLookIdentity>,
    flags: BTreeSet<QuickLookFlag>,
}

// ---------------------------------------------------------------------------
// Verbatim evidence, bounded
// ---------------------------------------------------------------------------

/// The notes an account owes its caption, plus the count of labels it had to
/// shorten to stay inside the contract's byte bounds.
#[derive(Default)]
pub struct NoteBook {
    shortened: usize,
    entries: Vec<String>,
}

impl NoteBook {
    pub fn bounded(&mut self, value: String, limit: usize) -> String {
        if value.len() <= limit {
            return value;
        }
        self.shortened += 1;
        bounded_utf8(value, limit)
    }

    pub fn state(&mut self, note: String) {
        if !self.entries.contains(&note) {
            self.entries.push(note);
        }
    }

    pub fn finish(mut self) -> Vec<String> {
        if self.shortened > 0 {
            let count = self.shortened;
            self.entries.push(format!(
                "{count} head labels were shortened to {QUICK_LOOK_MAX_LABEL_BYTES} UTF-8 bytes"
            ));
        }
        self.entries
    }
}

/// Truncate on a character boundary so the field stays valid UTF-8 inside its
/// byte bound, and say so with an ellipsis rather than silently.
pub fn bounded_utf8(value: String, limit: usize) -> String {
    if value.len() <= limit {
        return value;
    }
    let ellipsis = '…';
    let budget = limit.saturating_sub(ellipsis.len_utf8());
    let mut end = budget.min(value.len());
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    let mut truncated = value[..end].to_string();
    truncated.push(ellipsis);
    truncated
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The folded picture is exactly its two bounds crossed, and a crossing no
    /// projection could count is an error rather than a wrong number.
    #[test]
    fn the_folded_state_crosses_exactly_the_cells_the_contract_bounds() {
        assert_eq!(
            QUICK_LOOK_FOLDED_MAX_ROWS * QUICK_LOOK_FOLDED_MAX_COLUMNS,
            QUICK_LOOK_FOLDED_MAX_CELLS
        );
        assert_eq!(
            crossed_cells(QUICK_LOOK_FOLDED_MAX_ROWS, QUICK_LOOK_FOLDED_MAX_COLUMNS),
            Ok(QUICK_LOOK_FOLDED_MAX_CELLS)
        );
        assert!(crossed_cells(usize::MAX, 2).is_err());
    }

    #[test]
    fn verbatim_evidence_is_shortened_on_a_character_boundary_and_stated() {
        let mut notes = NoteBook::default();
        let long = "水".repeat(100);
        let bounded = notes.bounded(long, QUICK_LOOK_MAX_LABEL_BYTES);
        assert!(bounded.len() <= QUICK_LOOK_MAX_LABEL_BYTES);
        assert!(bounded.ends_with('…'));
        assert_eq!(
            notes.finish(),
            vec!["1 head labels were shortened to 128 UTF-8 bytes".to_string()]
        );
    }

    /// Every identity the frontend contract names serializes under its own
    /// camelCase tag, because the strict decoder rejects a kind it cannot name.
    #[test]
    fn every_identity_kind_serializes_under_the_word_the_decoder_knows() {
        let tagged = |identity: QuickLookIdentity| {
            serde_json::to_value(&identity).expect("an identity serializes")
        };
        let group = tagged(QuickLookIdentity::ParquetRowGroup { row_group: 3 });
        assert_eq!(group["kind"], "parquetRowGroup");
        assert_eq!(group["rowGroup"], 3);

        let chunk = tagged(QuickLookIdentity::ParquetColumnChunk {
            row_group: 3,
            column: 7,
        });
        assert_eq!(chunk["kind"], "parquetColumnChunk");
        assert_eq!(chunk["rowGroup"], 3);
        assert_eq!(chunk["column"], 7);

        let page = tagged(QuickLookIdentity::ParquetPage {
            row_group: 3,
            column: 7,
            page: 11,
        });
        assert_eq!(page["kind"], "parquetPage");
        assert_eq!(page["page"], 11);
        assert!(page.get("row_group").is_none());

        // A leaf Column's page is the Schema field page, so its identity
        // carries the field id beside the ordinal the picture's axis is drawn
        // on — and carries it under the word the decoder reads, not the field
        // name Rust spells it with.
        let leaf = tagged(QuickLookIdentity::ParquetColumn {
            column: 7,
            field_id: "payment.type".to_string(),
        });
        assert_eq!(leaf["kind"], "parquetColumn");
        assert_eq!(leaf["column"], 7);
        assert_eq!(leaf["fieldId"], "payment.type");
        assert!(leaf.get("field_id").is_none());
    }

    /// One synthetic projection of `rows × columns`, one cell per crossing,
    /// weighing one byte and one leaf more at each step.
    ///
    /// Every format's axes are longer than any tracked fixture writes, so the
    /// fold is exercised here against the same `finish` a format module calls
    /// rather than against a file large enough to trip it.
    fn crossed(rows: usize, columns: usize) -> Projection {
        let head = |prefix: &str, index: usize| AxisHead {
            key: format!("{prefix}:{index}"),
            label: format!("{prefix} {index}"),
            short: format!("{prefix}{index}"),
            identity: Some(QuickLookIdentity::ParquetRowGroup { row_group: index }),
        };
        Projection {
            row_kind: QuickLookAxisKind::RowGroup,
            column_kind: QuickLookAxisKind::Column,
            rows_native: true,
            columns_native: true,
            leaf_kind: QuickLookLeafKind::Page,
            record_word: QuickLookRecordWord::Values,
            row_noun: "Row Groups",
            column_noun: "Columns",
            rows: (0..rows).map(|index| head("row", index)).collect(),
            columns: (0..columns).map(|index| head("column", index)).collect(),
            cells: (0..rows)
                .flat_map(|row| {
                    (0..columns).map(move |column| SourceCell {
                        row,
                        column,
                        load: QuickLookLoad {
                            bytes: (row * columns + column) as u64,
                            records: Some(1),
                            delete_records: Some(2),
                            leaves: 1,
                        },
                        identity: None,
                        flags: Vec::new(),
                    })
                })
                .collect(),
            layout: None,
        }
    }

    /// The same crossing with an address on every source cell, which is what a
    /// format states when one cell is one node.
    fn addressed(rows: usize, columns: usize) -> Projection {
        let mut projection = crossed(rows, columns);
        for (ordinal, cell) in projection.cells.iter_mut().enumerate() {
            cell.identity = Some(QuickLookIdentity::ParquetPage {
                row_group: cell.row,
                column: cell.column,
                page: ordinal,
            });
        }
        projection
    }

    /// An identity names one node, so the assembly keeps it only where a slot
    /// draws exactly one source cell: a range, or two nodes crossing at one
    /// position, would otherwise be silently drillable as one of its members.
    #[test]
    fn a_cell_identity_survives_only_where_one_source_cell_is_drawn() {
        let exact = folded(addressed(3, 4));
        assert!(exact.rows.iter().all(|head| head.folded.is_none()));
        assert!(exact.columns.iter().all(|head| head.folded.is_none()));
        assert!(exact.cells.iter().all(|cell| cell.identity.is_some()));
        assert_eq!(
            exact.cells[5].identity,
            Some(QuickLookIdentity::ParquetPage {
                row_group: 1,
                column: 1,
                page: 5,
            }),
            "an exact cell publishes the identity the format read, unchanged"
        );

        // The `all` state elides nothing on either axis, so every cell is exact
        // and every identity survives.
        let whole = all(addressed(3, 4));
        assert!(whole.cells.iter().all(|cell| cell.identity.is_some()));

        // One folded row: the ranges are drawn beside heads standing for one
        // member each, and only the cells beneath the range lose their identity.
        let tall = folded(addressed(QUICK_LOOK_FOLDED_MAX_ROWS + 1, 2));
        let last = tall.rows.len() - 1;
        assert_eq!(tall.rows[last].folded, Some(2));
        for cell in &tall.cells {
            assert_eq!(
                cell.identity.is_none(),
                cell.row == last,
                "row {} carries the wrong identity",
                cell.row
            );
        }

        // A folded column reads the same way on the other axis.
        let wide = folded(addressed(2, QUICK_LOOK_FOLDED_MAX_COLUMNS + 1));
        let last = wide.columns.len() - 1;
        assert_eq!(wide.columns[last].folded, Some(2));
        for cell in &wide.cells {
            assert_eq!(cell.identity.is_none(), cell.column == last);
        }

        // Two source cells at one crossing: nothing folded, and still no
        // identity survives, because the slot stands for two nodes.
        let mut crowded = addressed(1, 1);
        crowded.cells.push(SourceCell {
            row: 0,
            column: 0,
            load: QuickLookLoad {
                bytes: 4,
                records: Some(1),
                delete_records: Some(0),
                leaves: 1,
            },
            identity: Some(QuickLookIdentity::ParquetPage {
                row_group: 0,
                column: 0,
                page: 9,
            }),
            flags: Vec::new(),
        });
        let crowded = all(crowded);
        assert_eq!(crowded.cells.len(), 1);
        assert!(crowded.cells[0].identity.is_none());
        assert_eq!(crowded.cells[0].load.leaves, 2);
    }

    /// A published cell carries exactly the contract's fields, addressed or not.
    #[test]
    fn a_cell_publishes_exactly_the_contract_fields() {
        for account in [folded(crossed(1, 1)), folded(addressed(1, 1))] {
            let wire = serde_json::to_value(account).expect("an account serializes");
            let keys: BTreeSet<&str> = wire["cells"][0]
                .as_object()
                .expect("a cell is a JSON object")
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(
                keys,
                BTreeSet::from(["column", "flags", "identity", "load", "row"])
            );
        }
    }

    #[test]
    fn a_reading_no_json_reader_keeps_exact_is_withheld_rather_than_rounded() {
        let mut projection = crossed(1, 1);
        projection.cells[0].load = QuickLookLoad {
            bytes: u64::MAX,
            records: Some(QUICK_LOOK_MAX_SAFE_READING + 1),
            delete_records: Some(QUICK_LOOK_MAX_SAFE_READING),
            leaves: 1,
        };
        let account = projection
            .finish(&whole(QuickLookDetail::Folded), NoteBook::default())
            .expect("a one-cell projection publishes");
        let cell = &account.cells[0];
        assert_eq!(cell.load.bytes, QUICK_LOOK_MAX_SAFE_READING);
        assert_eq!(cell.load.records, None);
        assert_eq!(cell.load.delete_records, Some(QUICK_LOOK_MAX_SAFE_READING));
        assert_eq!(account.rows[0].load.records, None);
        assert_eq!(account.columns[0].load.bytes, QUICK_LOOK_MAX_SAFE_READING);
        assert!(
            account
                .notes
                .iter()
                .any(|note| note.contains("keeps exact")),
            "{:?}",
            account.notes
        );
        reconciles(&account);
    }

    fn reconciles(account: &QuickLookAccount) {
        let grid = margin(account.cells.iter().map(|cell| cell.load));
        assert_eq!(margin(account.rows.iter().map(|head| head.load)), grid);
        assert_eq!(margin(account.columns.iter().map(|head| head.load)), grid);
    }

    fn folded(projection: Projection) -> QuickLookAccount {
        projection
            .finish(&whole(QuickLookDetail::Folded), NoteBook::default())
            .expect("the folded state never refuses a projection")
    }

    fn all(projection: Projection) -> QuickLookAccount {
        projection
            .finish(&whole(QuickLookDetail::All), NoteBook::default())
            .expect("the all state answers rather than failing")
    }

    /// The whole target in one state, which is what every request but a filter
    /// names.
    fn whole(detail: QuickLookDetail) -> QuickLookRequest {
        QuickLookRequest::new(QuickLookSubject::target(), detail)
    }

    /// The same target narrowed to the rows whose label holds `filter`.
    fn matching(filter: &str, detail: QuickLookDetail) -> QuickLookRequest {
        QuickLookRequest::new(
            QuickLookSubject::Target {
                row_filter: Some(filter.to_string()),
            },
            detail,
        )
    }

    /// Folding changes how the picture is drawn and never what it weighs, on
    /// either axis.
    #[test]
    fn a_long_axis_folds_evenly_into_at_most_its_bound() {
        let tall = folded(crossed(320, 12));
        assert_eq!(tall.detail, QuickLookDetail::Folded);
        assert_eq!(tall.rows.len(), QUICK_LOOK_FOLDED_MAX_ROWS);
        assert_eq!(tall.columns.len(), 12, "a short axis folds nothing");
        assert!(tall.columns.iter().all(|head| head.folded.is_none()));
        assert_eq!(tall.rows[0].folded, Some(13));
        assert_eq!(tall.rows[0].key, "rows:0-12");
        assert_eq!(tall.rows[0].label, "row 0 → row 12");
        assert_eq!(tall.rows[0].short, "row0–row12");
        assert!(
            tall.rows[0].identity.is_none(),
            "a range may not carry one head's identity"
        );
        assert!(
            tall.cells.iter().all(|cell| cell.identity.is_none()),
            "a cell inside a folded range stands for several nodes"
        );
        assert!(
            tall.notes
                .contains(&"320 Row Groups folded into 24 ranges".to_string()),
            "{:?}",
            tall.notes
        );
        assert_eq!(tall.coverage_leaves(), Some(320 * 12));
        reconciles(&tall);

        let wide = folded(crossed(12, 100));
        assert_eq!(wide.rows.len(), 12);
        assert!(wide.rows.iter().all(|head| head.folded.is_none()));
        assert_eq!(wide.columns.len(), QUICK_LOOK_FOLDED_MAX_COLUMNS);
        assert_eq!(wide.columns[0].folded, Some(2));
        assert_eq!(wide.columns[0].key, "columns:0-1");
        assert!(
            wide.notes
                .contains(&"100 Columns folded into 48 ranges".to_string()),
            "{:?}",
            wide.notes
        );
        assert_eq!(wide.coverage_leaves(), Some(12 * 100));
        reconciles(&wide);
    }

    /// The `all` state elides nothing: every source head is a head, every
    /// source cell is a cell, and every identity arrives as the source gave it.
    #[test]
    fn the_all_state_draws_every_member_of_both_axes() {
        let account = all(crossed(320, 12));
        assert_eq!(account.detail, QuickLookDetail::All);
        assert_eq!(account.rows.len(), 320);
        assert_eq!(account.columns.len(), 12);
        assert_eq!(account.cells.len(), 320 * 12);
        assert!(account.rows.iter().all(|head| head.folded.is_none()));
        assert!(account.columns.iter().all(|head| head.folded.is_none()));
        assert_eq!(account.rows[7].key, "row:7");
        assert_eq!(account.rows[7].label, "row 7");
        assert_eq!(
            account.rows[7].identity,
            Some(QuickLookIdentity::ParquetRowGroup { row_group: 7 })
        );
        assert!(
            account
                .notes
                .iter()
                .all(|note| !note.contains("folded into")),
            "{:?}",
            account.notes
        );
        assert_eq!(account.coverage_leaves(), Some(320 * 12));

        // The cells are the source's own, cell for cell.
        let source = crossed(320, 12);
        let expected: Vec<(usize, usize, u64)> = source
            .cells
            .iter()
            .map(|cell| (cell.row, cell.column, cell.load.bytes))
            .collect();
        let drawn: Vec<(usize, usize, u64)> = account
            .cells
            .iter()
            .map(|cell| (cell.row, cell.column, cell.load.bytes))
            .collect();
        assert_eq!(drawn, expected);
        reconciles(&account);
    }

    /// Past any of the three `all` bounds the account draws nothing and names
    /// the axis that overflowed, rather than publishing a prefix of it.
    #[test]
    fn the_all_state_refuses_an_axis_it_may_not_publish_and_names_it() {
        let refusal = |projection: Projection| match all(projection).coverage {
            QuickLookCoverage::NotRetained {
                axis,
                attempted,
                limit,
            } => (axis, attempted, limit),
            other => panic!("an over-long axis is refused, not drawn: {other:?}"),
        };

        assert_eq!(
            refusal(crossed(QUICK_LOOK_ALL_MAX_ROWS + 1, 1)),
            ("rows".to_string(), 2_049, 2_048)
        );
        assert_eq!(
            refusal(crossed(1, QUICK_LOOK_ALL_MAX_COLUMNS + 1)),
            ("columns".to_string(), 257, 256)
        );
        // Neither axis alone is too long; their crossing is.
        assert_eq!(
            refusal(crossed(QUICK_LOOK_ALL_MAX_ROWS, 17)),
            ("cells".to_string(), 34_816, 32_768)
        );

        let account = all(crossed(QUICK_LOOK_ALL_MAX_ROWS + 1, 1));
        assert_eq!(account.detail, QuickLookDetail::All);
        assert!(account.rows.is_empty() && account.columns.is_empty());
        assert!(account.cells.is_empty());

        // Exactly at each bound the account still draws.
        assert!(all(crossed(QUICK_LOOK_ALL_MAX_ROWS, 1)).coverage_leaves() == Some(2_048));
        assert!(all(crossed(1, QUICK_LOOK_ALL_MAX_COLUMNS)).coverage_leaves() == Some(256));
    }

    /// The folded state has no refusal at all: an axis of any length is counted
    /// into its bound, because a range may stand for any number of members.
    #[test]
    fn the_folded_state_never_refuses_an_axis_however_long_it_is() {
        let account = folded(crossed(5_000, 3));
        assert_eq!(account.rows.len(), QUICK_LOOK_FOLDED_MAX_ROWS);
        assert_eq!(
            account
                .rows
                .iter()
                .filter_map(|head| head.folded)
                .sum::<u32>(),
            5_000,
            "every member stands inside exactly one range"
        );
        assert_eq!(account.coverage_leaves(), Some(15_000));
        reconciles(&account);
    }

    /// The wire carries the state of detail and nothing of the range the two
    /// states replaced.
    #[test]
    fn the_state_of_detail_serializes_as_the_frontend_contract() {
        let elided =
            serde_json::to_value(folded(crossed(320, 12))).expect("a folded account serializes");
        assert_eq!(elided["detail"], "folded");
        assert!(elided.get("range").is_none());
        assert_eq!(elided["rows"][0]["folded"], 13);

        let whole = serde_json::to_value(all(crossed(320, 12))).expect("an all account serializes");
        assert_eq!(whole["detail"], "all");
        assert!(whole.get("range").is_none());
        assert!(whole["rows"][0]["folded"].is_null());

        // A request without the field is the Route's own ask.
        let request: QuickLookRequest =
            serde_json::from_value(serde_json::json!({ "subject": { "kind": "target" } }))
                .expect("a request without a detail parses");
        assert_eq!(request.detail, QuickLookDetail::Folded);
        let request: QuickLookRequest = serde_json::from_value(
            serde_json::json!({ "subject": { "kind": "target" }, "detail": "all" }),
        )
        .expect("a request naming the all state parses");
        assert_eq!(request.detail, QuickLookDetail::All);
    }

    /// A filtered subject is a subset of rows, every column, and the WHOLE
    /// subject's scale (the owner's decision of 2026-09-12).
    #[test]
    fn a_row_filter_narrows_the_rows_and_keeps_the_whole_subjects_scale() {
        let unfiltered = all(crossed(12, 3));
        // Case-insensitively on both sides: `ROW 1` is the same ask as `row 1`,
        // and it stands for rows 1, 10 and 11 of a twelve-row account.
        let account = crossed(12, 3)
            .finish(
                &matching("ROW 1", QuickLookDetail::All),
                NoteBook::default(),
            )
            .expect("a filtered projection publishes");

        assert_eq!(
            account
                .rows
                .iter()
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            vec!["row 1", "row 10", "row 11"],
        );
        assert_eq!(
            account.columns.len(),
            3,
            "every column head survives a filter, so the column set is stable"
        );
        assert_eq!(account.cells.len(), 3 * 3);
        // The cells followed their rows: row 1's first cell weighed 3 bytes in
        // the unfiltered account and is now the first row of the filtered one.
        assert_eq!(account.cells[0].row, 0);
        assert_eq!(account.cells[0].load.bytes, 3);
        assert_eq!(
            account.row_filter,
            Some(QuickLookRowFilter {
                text: "ROW 1".to_string(),
                matched: 3,
                of: 12,
            })
        );
        // The scale is the unfiltered account's own reading, which is what
        // keeps a narrowed picture's colours the table's.
        let scale = account.scale.expect("a filtered account states its scale");
        assert_eq!(
            scale.load,
            margin(unfiltered.cells.iter().map(|cell| cell.load))
        );
        assert_eq!(scale.crossings, unfiltered.cells.len() as u64);
        assert_eq!(
            account.subject,
            matching("ROW 1", QuickLookDetail::All).subject
        );
        reconciles(&account);

        // The filter is applied before the fold, so the ranges count the rows
        // that matched and the account still states the whole subject's scale.
        let folded_filter = crossed(120, 2)
            .finish(
                &matching("row 1", QuickLookDetail::Folded),
                NoteBook::default(),
            )
            .expect("a filtered projection folds");
        let matched = folded_filter
            .row_filter
            .as_ref()
            .expect("a filtered account states what it kept")
            .matched;
        assert_eq!(
            matched, 31,
            "row 1, ten row 1x and twenty row 1xx of a 120-row account"
        );
        assert_eq!(folded_filter.rows.len(), QUICK_LOOK_FOLDED_MAX_ROWS);
        assert_eq!(
            folded_filter
                .rows
                .iter()
                .map(|head| head.folded.unwrap_or(1))
                .sum::<u32>(),
            matched as u32,
            "every matched member stands inside exactly one range"
        );
        assert_eq!(
            folded_filter.scale.map(|scale| scale.crossings),
            Some(240),
            "the scale counts the whole subject's crossings, not the filtered ones"
        );

        // A filter nothing matches is a reading and not a failure: no rows, the
        // columns still there, and the count that says so.
        let nothing = crossed(4, 2)
            .finish(
                &matching("westward", QuickLookDetail::All),
                NoteBook::default(),
            )
            .expect("a filter that matches nothing still publishes");
        assert!(nothing.rows.is_empty() && nothing.cells.is_empty());
        assert_eq!(nothing.columns.len(), 2);
        assert_eq!(
            nothing
                .row_filter
                .as_ref()
                .map(|filter| (filter.matched, filter.of)),
            Some((0, 4))
        );
        assert_eq!(nothing.coverage_leaves(), Some(0));

        // The bounds are computed on the rows that matched, which is the exit a
        // table whose whole `all` is refused has.
        let refused = all(crossed(QUICK_LOOK_ALL_MAX_ROWS + 1, 1));
        assert!(matches!(
            refused.coverage,
            QuickLookCoverage::NotRetained { .. }
        ));
        let narrowed = crossed(QUICK_LOOK_ALL_MAX_ROWS + 1, 1)
            .finish(
                &matching("row 204", QuickLookDetail::All),
                NoteBook::default(),
            )
            .expect("a filtered projection publishes inside the bounds");
        assert_eq!(narrowed.rows.len(), 10, "row 204 and row 2040 … row 2048");
        assert!(matches!(
            narrowed.coverage,
            QuickLookCoverage::Complete { .. }
        ));
    }

    /// The filter is a subject and a bound: an unfiltered request and account
    /// are byte-identical to the ones this contract shipped without filters,
    /// and a filter no subject could carry is refused with a reason.
    #[test]
    fn the_row_filter_travels_on_the_subject_and_is_bounded_in_both_directions() {
        // Out: no field at all, in either state.
        let account = serde_json::to_value(folded(crossed(3, 2))).expect("an account serializes");
        assert_eq!(account["subject"], serde_json::json!({ "kind": "target" }));
        assert!(account.get("rowFilter").is_none());
        assert!(account.get("scale").is_none());

        // In: the request the Route has always sent still parses, and a filtered
        // one parses under the camelCase word the decoder mints.
        let request: QuickLookRequest =
            serde_json::from_value(serde_json::json!({ "subject": { "kind": "target" } }))
                .expect("an unfiltered request parses");
        assert_eq!(request.subject, QuickLookSubject::target());
        assert_eq!(request.row_filter(), Ok(None));
        assert_eq!(
            serde_json::to_value(&request.subject).expect("a subject serializes"),
            serde_json::json!({ "kind": "target" }),
            "a subject with no filter is byte-identical on the wire in both directions"
        );

        let filtered: QuickLookSubject = serde_json::from_value(
            serde_json::json!({ "kind": "target", "rowFilter": "  region=EAST  " }),
        )
        .expect("a filtered subject parses");
        assert_eq!(filtered.row_filter(), Ok(Some("region=EAST")));
        assert_eq!(
            serde_json::to_value(&filtered).expect("a filtered subject serializes"),
            serde_json::json!({ "kind": "target", "rowFilter": "  region=EAST  " })
        );

        // And the two refusals, which are errors rather than an unfiltered
        // picture drawn under a filtered subject's key.
        let empty = QuickLookSubject::Target {
            row_filter: Some("   ".to_string()),
        };
        assert!(
            empty
                .row_filter()
                .expect_err("an empty filter is refused")
                .contains("not a subject"),
        );
        let long = QuickLookSubject::Target {
            row_filter: Some("水".repeat(50)),
        };
        assert!(
            long.row_filter()
                .expect_err("an over-long filter is refused")
                .contains(&QUICK_LOOK_MAX_ROW_FILTER_BYTES.to_string()),
        );
        assert_eq!(
            crossed(2, 2)
                .finish(
                    &matching("   ", QuickLookDetail::Folded),
                    NoteBook::default()
                )
                .expect_err("the projection refuses it too"),
            empty.row_filter().expect_err("the same reason, once"),
        );
        // Exactly at the bound it is a subject like any other.
        let at_bound = QuickLookSubject::Target {
            row_filter: Some("a".repeat(QUICK_LOOK_MAX_ROW_FILTER_BYTES)),
        };
        assert!(at_bound.row_filter().is_ok());

        // A subject beneath the target carries no filter at all, so the field
        // cannot reach a picture that has no rows of its own to narrow.
        assert_eq!(
            QuickLookSubject::ParquetRowGroup { row_group: 3 }.row_filter(),
            Ok(None)
        );
    }

    /// Every head of a narrowed account weighs its SURVIVING cells, on both
    /// axes (the margins rule, F1).
    ///
    /// The rule is the contract's oldest — a head carries no reading of its own
    /// and every margin is the sum of the cells the account draws for it — and
    /// a filter is where it is easiest to lose: the column heads are all kept
    /// (V2), so a projection that kept their loads too would print a column
    /// total of the whole file beside a grid showing one Row Group of it, and
    /// the footer and the margin would disagree on the same page.
    #[test]
    fn every_head_of_a_narrowed_account_weighs_the_cells_that_survived() {
        let whole = all(crossed(12, 3));
        let account = crossed(12, 3)
            .finish(
                &matching("row 1", QuickLookDetail::All),
                NoteBook::default(),
            )
            .expect("a filtered projection publishes");

        // Both margins reconcile with the grid the reader is looking at, head
        // by head and not merely in total.
        for (column, head) in account.columns.iter().enumerate() {
            assert_eq!(
                head.load,
                margin(
                    account
                        .cells
                        .iter()
                        .filter(|cell| cell.column == column)
                        .map(|cell| cell.load)
                ),
                "column head {column} must weigh its own surviving cells"
            );
            assert!(
                head.load.bytes < whole.columns[column].load.bytes,
                "a narrowed column weighs less than the whole target's"
            );
        }
        for (row, head) in account.rows.iter().enumerate() {
            assert_eq!(
                head.load,
                margin(
                    account
                        .cells
                        .iter()
                        .filter(|cell| cell.row == row)
                        .map(|cell| cell.load)
                ),
                "row head {row} must weigh its own cells"
            );
        }
        reconciles(&account);

        // A column no surviving row crossed reads the empty sum — zero, not the
        // whole target's total and not an absence: the crossing is drawn as
        // absent and the column's own reading is that it holds nothing here.
        let mut sparse = crossed(2, 2);
        sparse
            .cells
            .retain(|cell| cell.row == 0 || cell.column == 0);
        sparse
            .cells
            .retain(|cell| !(cell.row == 1 && cell.column == 1));
        let narrowed = sparse
            .finish(
                &matching("row 1", QuickLookDetail::All),
                NoteBook::default(),
            )
            .expect("a filtered projection publishes");
        assert_eq!(narrowed.rows.len(), 1);
        assert_eq!(narrowed.columns.len(), 2);
        assert_eq!(
            narrowed.columns[1].load,
            QuickLookLoad {
                bytes: 0,
                records: Some(0),
                delete_records: Some(0),
                leaves: 0,
            },
            "a column with no surviving cell weighs the empty sum"
        );

        // And the unfiltered account is untouched: its heads weigh every cell.
        for (column, head) in whole.columns.iter().enumerate() {
            assert_eq!(
                head.load,
                margin(
                    whole
                        .cells
                        .iter()
                        .filter(|cell| cell.column == column)
                        .map(|cell| cell.load)
                )
            );
        }
        // The scale is the whole target's by decision, so it is NOT re-summed.
        assert_eq!(
            account.scale.map(|scale| scale.load),
            Some(margin(whole.cells.iter().map(|cell| cell.load)))
        );
    }

    /// A margin states nothing where one member declared nothing.
    #[test]
    fn a_load_sum_keeps_an_undeclared_reading_undeclared() {
        let known = QuickLookLoad {
            bytes: 10,
            records: Some(4),
            delete_records: Some(1),
            leaves: 1,
        };
        let unknown = QuickLookLoad {
            bytes: 5,
            records: None,
            delete_records: None,
            leaves: 1,
        };
        assert_eq!(
            margin([known, known].into_iter()),
            QuickLookLoad {
                bytes: 20,
                records: Some(8),
                delete_records: Some(2),
                leaves: 2,
            }
        );
        assert_eq!(
            margin([known, unknown].into_iter()),
            QuickLookLoad {
                bytes: 15,
                records: None,
                delete_records: None,
                leaves: 2,
            }
        );
        assert_eq!(margin(std::iter::empty()).records, Some(0));
        assert_eq!(margin(std::iter::empty()).delete_records, Some(0));
    }
}

/// Source-free named funded assembly; it creates no account or source grant.
#[path = "quick_look/funded.rs"]
pub mod funded;
