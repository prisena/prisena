//! Inspection Document pages for one held Parquet data file's checked footer
//! (ADR-0233).
//!
//! A table plugin lends the neutral helper's borrowed [`FooterEvidence`] and
//! gets back one page in the Parquet plugin's page grammar: the data file,
//! its physical schema, its Row Groups, one Row Group and its Column Chunks,
//! or one Column Chunk. Every value is a footer declaration. Statistics stay
//! `NotCaptured`, and no Page level, stored Bytes, physical Preview, applied
//! delete or logical row is drawn or inferred.
//!
//! The builder holds no source, Session, Task or funding authority and reads
//! nothing. Each allocation it makes goes through the consumer's [`Model`],
//! which pays for it from the consumer's own original P first; each link goes
//! through the consumer's [`Navigator`], which owns the operation and its
//! private request.
//!
//! [`FooterEvidence`]: prisena_parquet_admission::physical::FooterEvidence

mod model;
mod pages;
#[cfg(test)]
mod tests;

pub use model::{Model, Payer, RequestKind, upper_bytes};
pub use pages::{Subject, build};

use prisena_model::document::{KeyValueRow, LinkTarget, Value};
use serde::{Deserialize, Serialize};

/// Footer records one listing page shows: schema nodes, Row Groups or Column
/// Chunks.
pub const WINDOW: usize = 32;
/// The longest source text one cell holds. Longer text is Absent.
pub const CELL: usize = 512;
/// The physical schema nodes the builder accepts: the helper's default bound.
pub const MAX_SCHEMA_NODES: usize = 2048;
/// The schema depth the builder walks, root included.
pub const MAX_SCHEMA_DEPTH: usize = 64;
/// The Row Groups the builder accepts: the helper's default bound.
pub const MAX_ROW_GROUPS: usize = 32;
/// The Column Chunks of one Row Group the builder accepts: the helper's
/// default bound.
pub const MAX_COLUMNS: usize = 512;
/// The builder's own requests for one page, links' own requests excluded.
/// The widest footer the helper admits needs 346; the tests hold every page
/// of it within this bound.
pub const MAX_REQUESTS: usize = 512;
/// The links one page draws: a picture of every Row Group, a window of
/// links and the page's actions.
pub const MAX_LINKS: usize = MAX_ROW_GROUPS + WINDOW + prisena_model::document::MAX_PAGE_TAGS;

/// The largest one request the builder makes: a Vec of its widest element at
/// its longest capacity, or one cell of text.
pub const MAX_REQUEST_BYTES: usize = {
    // A picture draws every Row Group, or the ranked parts and the rest.
    let bars = if MAX_ROW_GROUPS > pages::BARS + 1 {
        MAX_ROW_GROUPS
    } else {
        pages::BARS + 1
    };
    let rows = bars * size_of::<KeyValueRow>();
    let cells = WINDOW * size_of::<Vec<Value>>();
    // A table row, an encodings list or a page's actions.
    let items = if prisena_model::document::MAX_LIST_ITEMS > pages::TABLE_COLUMNS {
        prisena_model::document::MAX_LIST_ITEMS
    } else {
        pages::TABLE_COLUMNS
    };
    let values = items * size_of::<Value>();
    let blocks = pages::BLOCKS * size_of::<prisena_model::document::Block>();
    let columns = pages::TABLE_COLUMNS * size_of::<prisena_model::document::TableColumn>();
    let parts = prisena_model::document::MAX_DETAIL_PARTS
        * size_of::<prisena_model::document::DetailPart>();
    let crumbs =
        prisena_model::document::MAX_BREADCRUMBS * size_of::<prisena_model::document::Breadcrumb>();
    let mut largest = CELL;
    let all = [rows, cells, values, blocks, columns, parts, crumbs];
    let mut i = 0;
    while i < all.len() {
        if all[i] > largest {
            largest = all[i];
        }
        i += 1;
    }
    largest
};

/// A page's kind in a private request. Each consumer's request carries it
/// beside its own member selector.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Section {
    #[default]
    File,
    Schema,
    RowGroups,
    RowGroup,
    ColumnChunk,
}

impl Section {
    /// The section's name in page ids.
    pub fn name(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Schema => "schema",
            Self::RowGroups => "row-groups",
            Self::RowGroup => "row-group",
            Self::ColumnChunk => "column-chunk",
        }
    }
}

/// One page of a held data file's footer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FooterPage {
    /// The data file: its figures, its columns' picture, its declarations.
    File,
    /// A window of the physical schema's nodes, depth first.
    Schema { offset: u32 },
    /// The Row Groups' picture and a window of their listing.
    RowGroups { offset: u32 },
    /// One Row Group and a window of its Column Chunks.
    RowGroup { row_group: u32, offset: u32 },
    /// One Column Chunk.
    ColumnChunk { row_group: u32, column: u32 },
}

impl FooterPage {
    /// The page a private request's fields name, or `None` when they do not
    /// form one: a selector a page does not take, or a window off its grid.
    pub fn from_parts(
        section: Section,
        offset: u32,
        row_group: Option<u32>,
        column: Option<u32>,
    ) -> Option<Self> {
        let windowed = (offset as usize).is_multiple_of(WINDOW);
        match (section, row_group, column) {
            (Section::File, None, None) if offset == 0 => Some(Self::File),
            (Section::Schema, None, None) if windowed => Some(Self::Schema { offset }),
            (Section::RowGroups, None, None) if windowed => Some(Self::RowGroups { offset }),
            (Section::RowGroup, Some(row_group), None) if windowed => {
                Some(Self::RowGroup { row_group, offset })
            }
            (Section::ColumnChunk, Some(row_group), Some(column)) if offset == 0 => {
                Some(Self::ColumnChunk { row_group, column })
            }
            _ => None,
        }
    }

    pub fn section(self) -> Section {
        match self {
            Self::File => Section::File,
            Self::Schema { .. } => Section::Schema,
            Self::RowGroups { .. } => Section::RowGroups,
            Self::RowGroup { .. } => Section::RowGroup,
            Self::ColumnChunk { .. } => Section::ColumnChunk,
        }
    }

    /// The window's first record; zero for a page without a window.
    pub fn offset(self) -> u32 {
        match self {
            Self::Schema { offset }
            | Self::RowGroups { offset }
            | Self::RowGroup { offset, .. } => offset,
            Self::File | Self::ColumnChunk { .. } => 0,
        }
    }

    pub fn row_group(self) -> Option<u32> {
        match self {
            Self::RowGroup { row_group, .. } | Self::ColumnChunk { row_group, .. } => {
                Some(row_group)
            }
            _ => None,
        }
    }

    pub fn column(self) -> Option<u32> {
        match self {
            Self::ColumnChunk { column, .. } => Some(column),
            _ => None,
        }
    }
}

/// How a consumer names and links its footer pages. Every request a
/// navigator makes goes through the same model, so the consumer pays it.
pub trait Navigator<P: Payer> {
    /// `page`'s id. It names the member, the page's section, its Row Group,
    /// its Column Chunk and its window, so one window never replaces another.
    fn page_id(&self, model: &mut Model<'_, P>, page: FooterPage) -> Result<String, P::Error>;

    /// A deferred link that opens `page`, under `title`, `kind` and `icon`.
    fn target(
        &self,
        model: &mut Model<'_, P>,
        page: FooterPage,
        title: &str,
        kind: &str,
        icon: &str,
    ) -> Result<LinkTarget, P::Error>;

    /// Links to other members' footers, drawn as the data file page's
    /// actions: at most `room`, pushed onto `actions`.
    fn member_links(
        &self,
        model: &mut Model<'_, P>,
        room: usize,
        actions: &mut Vec<Value>,
    ) -> Result<(), P::Error> {
        let _ = (model, room, actions);
        Ok(())
    }
}
