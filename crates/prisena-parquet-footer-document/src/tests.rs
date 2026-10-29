//! Real footers written by the Parquet writer, prepared by the neutral helper
//! from memory, and every page built against a counted budget. A
//! thread-local allocator proves each allocation was paid before it was made.

use super::*;
use bytes::Bytes;
use parquet::data_type::{ByteArray, ByteArrayType, Int64Type};
use parquet::file::properties::WriterProperties;
use parquet::file::writer::SerializedFileWriter;
use parquet::schema::parser::parse_message_type;
use prisena_model::document::{
    Block, DocumentPageResultV1, KeyValuesLayout, LinkTarget, OperationRef, Page, PageDescriptor,
    Value,
};
use prisena_parquet_admission::physical::{
    self, ExactRangeSource, FooterEvidence, PhysicalControl, RangeLimits, RangePurpose,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ops::Range;
use std::sync::Arc;

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    static REALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn observe(bytes: usize, reallocation: bool) {
    let _ = ACTIVE.try_with(|active| {
        if active.get() {
            BYTES.with(|total| total.set(total.get() + bytes));
            ALLOCATIONS.with(|count| count.set(count.get() + 1));
            if reallocation {
                REALLOCATIONS.with(|count| count.set(count.get() + 1));
            }
        }
    });
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        observe(layout.size(), false);
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        observe(layout.size(), false);
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, bytes: usize) -> *mut u8 {
        observe(bytes, true);
        unsafe { System.realloc(pointer, layout, bytes) }
    }
}

/// What `run` allocated on this thread: requested bytes, allocations and
/// reallocations.
fn measure<T>(run: impl FnOnce() -> T) -> (T, usize, usize, usize) {
    BYTES.with(|total| total.set(0));
    ALLOCATIONS.with(|count| count.set(0));
    REALLOCATIONS.with(|count| count.set(0));
    ACTIVE.with(|active| active.set(true));
    let value = run();
    ACTIVE.with(|active| active.set(false));
    (
        value,
        BYTES.with(Cell::get),
        ALLOCATIONS.with(Cell::get),
        REALLOCATIONS.with(Cell::get),
    )
}

#[derive(Debug, PartialEq, Eq)]
enum Failure {
    Capacity,
    Cancelled,
    Refused(&'static str),
}

/// A budget of original P, counted request by request.
struct Budget {
    left: Cell<usize>,
    paid: Cell<usize>,
    /// The part of `paid` bought as validation scratch.
    scratch: Cell<usize>,
}

impl Budget {
    fn new(bytes: usize) -> Self {
        Self {
            left: Cell::new(bytes),
            paid: Cell::new(0),
            scratch: Cell::new(0),
        }
    }
}

impl Payer for Budget {
    type Lease = usize;
    type Error = Failure;

    fn reserve(&self, kind: RequestKind, bytes: usize) -> Result<usize, Failure> {
        let left = self.left.get();
        if bytes > left {
            return Err(Failure::Capacity);
        }
        self.left.set(left - bytes);
        self.paid.set(self.paid.get() + bytes);
        if kind == RequestKind::Validation {
            self.scratch.set(self.scratch.get() + bytes);
        }
        Ok(bytes)
    }

    fn refused(&self, subject: &'static str) -> Failure {
        Failure::Refused(subject)
    }
}

/// Page ids and links naming the section, Row Group, column and window.
struct Links {
    links: Cell<usize>,
}

/// The requests one link of [`Links`] makes: its request's validation
/// scratch, id, title, kind, icon, function and the descriptor's Box.
const LINK_REQUESTS: usize = 7;
/// The validator encodes each link's request once, into a Vec of 128 bytes.
const REQUEST_SCRATCH: usize = 128;

impl<P: Payer> Navigator<P> for Links {
    fn page_id(&self, model: &mut Model<'_, P>, page: FooterPage) -> Result<String, P::Error> {
        model.format(format_args!(
            "held-{}-rg-{}-col-{}-window-{}",
            page.section().name(),
            page.row_group().unwrap_or(u32::MAX),
            page.column().unwrap_or(u32::MAX),
            page.offset()
        ))
    }

    fn target(
        &self,
        model: &mut Model<'_, P>,
        page: FooterPage,
        title: &str,
        kind: &str,
        icon: &str,
    ) -> Result<LinkTarget, P::Error> {
        self.links.set(self.links.get() + 1);
        model.validation(REQUEST_SCRATCH)?;
        let descriptor = PageDescriptor {
            id: self.page_id(model, page)?,
            title: model.text(title)?,
            kind: Some(model.text(kind)?),
            icon: Some(model.text(icon)?),
            breadcrumbs: Vec::new(),
            load: OperationRef::new(model.text("test.physical")?),
        };
        Ok(LinkTarget::DeferredPage {
            page: model.boxed(descriptor)?,
        })
    }
}

#[derive(Clone)]
struct Source(Bytes);

impl ExactRangeSource for Source {
    type Error = &'static str;

    fn length(&self) -> u64 {
        self.0.len() as u64
    }

    fn read_exact<C: PhysicalControl<Error = Self::Error>>(
        &self,
        purpose: RangePurpose,
        range: Range<u64>,
        _: u64,
        control: &mut C,
    ) -> Result<Bytes, Self::Error>
    where
        C::Permit: Send + 'static,
    {
        if purpose != RangePurpose::FramingAndFooter {
            return Err("footer-only fixture");
        }
        control.checkpoint()?;
        let start = usize::try_from(range.start).map_err(|_| "extent")?;
        let end = usize::try_from(range.end).map_err(|_| "extent")?;
        if start > end || end > self.0.len() {
            return Err("extent");
        }
        Ok(self.0.slice(start..end))
    }
}

struct Control;

impl PhysicalControl for Control {
    type Error = &'static str;
    type Permit = ();

    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }

    fn reserve(&mut self, _: u64) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// Two Row Groups of two INT64 columns with field ids, as Delta's held
/// footer fixture writes them.
fn small() -> Bytes {
    let schema = Arc::new(
        parse_message_type(
            "message source_physical { REQUIRED INT64 original_id = 91; OPTIONAL INT64 source_optional = 92; }",
        )
        .unwrap(),
    );
    let mut out = Vec::new();
    let mut writer =
        SerializedFileWriter::new(&mut out, schema, Arc::new(WriterProperties::default())).unwrap();
    for values in [&[1i64, 2, 3][..], &[4, 5][..]] {
        let mut group = writer.next_row_group().unwrap();
        let mut first = group.next_column().unwrap().unwrap();
        first
            .typed::<Int64Type>()
            .write_batch(values, None, None)
            .unwrap();
        first.close().unwrap();
        let definitions = vec![1; values.len()];
        let mut second = group.next_column().unwrap().unwrap();
        second
            .typed::<Int64Type>()
            .write_batch(values, Some(&definitions), None)
            .unwrap();
        second.close().unwrap();
        group.close().unwrap();
    }
    writer.close().unwrap();
    Bytes::from(out)
}

/// The helper's widest footer: 32 Row Groups of 40 columns, one name past a
/// label, one past a cell, a nested group and a writer name past a cell.
fn wide() -> Bytes {
    let long = "l".repeat(300);
    let longer = "x".repeat(600);
    let mut fields = String::new();
    for column in 0..37 {
        fields.push_str(&format!("REQUIRED INT64 c{column};"));
    }
    let message = format!(
        "message wide {{ {fields} REQUIRED INT64 {long}; REQUIRED INT64 {longer}; \
         OPTIONAL group nested {{ REQUIRED BYTE_ARRAY text (UTF8); }} }}"
    );
    let schema = Arc::new(parse_message_type(&message).unwrap());
    let properties = WriterProperties::builder()
        .set_created_by("w".repeat(600))
        .build();
    let mut out = Vec::new();
    let mut writer = SerializedFileWriter::new(&mut out, schema, Arc::new(properties)).unwrap();
    for group in 0..32i64 {
        let mut row_group = writer.next_row_group().unwrap();
        for _ in 0..39 {
            let mut column = row_group.next_column().unwrap().unwrap();
            column
                .typed::<Int64Type>()
                .write_batch(&[group, group + 1], None, None)
                .unwrap();
            column.close().unwrap();
        }
        let mut text = row_group.next_column().unwrap().unwrap();
        text.typed::<ByteArrayType>()
            .write_batch(&[ByteArray::from("a")], Some(&[1, 0]), None)
            .unwrap();
        text.close().unwrap();
        row_group.close().unwrap();
    }
    writer.close().unwrap();
    Bytes::from(out)
}

/// A footer with a schema and no Row Group.
fn empty() -> Bytes {
    let schema = Arc::new(parse_message_type("message empty { REQUIRED INT64 a; }").unwrap());
    let mut out = Vec::new();
    let writer =
        SerializedFileWriter::new(&mut out, schema, Arc::new(WriterProperties::default())).unwrap();
    writer.close().unwrap();
    Bytes::from(out)
}

fn with_footer<T>(bytes: Bytes, run: impl FnOnce(FooterEvidence<'_>) -> T) -> T {
    let prepared = physical::prepare_ranges(
        Source(bytes),
        (),
        RangeLimits::bounded_columns(),
        &mut Control,
    )
    .unwrap();
    run(prepared.footer_evidence())
}

const SUBJECT: Subject<'static> = Subject {
    name: "date=2024-01-01/part-00000.parquet",
    kind: "Data file",
    read: [4096, 0],
};

/// Every page a footer has: the data file, each schema and Row Group
/// window, each Row Group's windows and each Column Chunk.
fn pages_of(footer: FooterEvidence<'_>) -> Vec<FooterPage> {
    let mut pages = vec![FooterPage::File];
    let mut nodes = 0;
    count_nodes(footer.schema(), &mut nodes);
    for offset in (0..nodes.max(1)).step_by(WINDOW) {
        pages.push(FooterPage::Schema {
            offset: offset as u32,
        });
    }
    let groups = footer.row_group_count();
    for offset in (0..groups.max(1)).step_by(WINDOW) {
        pages.push(FooterPage::RowGroups {
            offset: offset as u32,
        });
    }
    for row_group in 0..groups {
        let columns = footer.row_group(row_group).unwrap().column_count();
        for offset in (0..columns.max(1)).step_by(WINDOW) {
            pages.push(FooterPage::RowGroup {
                row_group: row_group as u32,
                offset: offset as u32,
            });
        }
        for column in 0..columns {
            pages.push(FooterPage::ColumnChunk {
                row_group: row_group as u32,
                column: column as u32,
            });
        }
    }
    pages
}

fn count_nodes(node: physical::FooterSchemaNode<'_>, nodes: &mut usize) {
    for index in 0..node.child_count() {
        *nodes += 1;
        count_nodes(node.child(index).unwrap(), nodes);
    }
}

const REQUESTS: usize = MAX_REQUESTS + MAX_LINKS * LINK_REQUESTS + 1;

struct Built {
    page: Page,
    /// Bytes validating the page result allocated, and the scratch paid.
    validated: usize,
    scratch: usize,
    /// Bytes the page's own requests paid, the model's controls excluded,
    /// then with the result's envelope.
    paid: usize,
    total: usize,
    requests: usize,
    links: usize,
    allocated: usize,
    allocations: usize,
    reallocations: usize,
}

fn build_page(
    footer: FooterEvidence<'_>,
    page: FooterPage,
    budget: usize,
) -> Result<Built, Failure> {
    let payer = Budget::new(budget);
    let links = Links {
        links: Cell::new(0),
    };
    let mut model = Model::new(&payer, REQUESTS, MAX_REQUEST_BYTES, 0)?;
    let controls = payer.paid.get();
    let (built, allocated, allocations, reallocations) =
        measure(|| build(&mut model, &links, footer, &SUBJECT, page));
    let page = built?;
    let paid = payer.paid.get() - controls;
    let result = model.envelope(page)?;
    let total = payer.paid.get() - controls;
    let ((), validated, _, _) = measure(|| model.validate(&result).unwrap());
    let page = result.page;
    Ok(Built {
        page,
        validated,
        scratch: payer.scratch.get(),
        paid,
        total,
        requests: model.requests() - 1,
        links: links.links.get(),
        allocated,
        allocations,
        reallocations,
    })
}

fn rows<'p>(page: &'p Page, title: &str) -> &'p [prisena_model::document::KeyValueRow] {
    page.blocks
        .iter()
        .find_map(|block| match block {
            Block::KeyValues {
                title: Some(found),
                rows,
                ..
            } if found == title => Some(rows.as_slice()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {title} card on {}", page.title))
}

fn value<'p>(page: &'p Page, card: &str, label: &str) -> &'p Value {
    &rows(page, card)
        .iter()
        .find(|row| row.label == label)
        .unwrap_or_else(|| panic!("no {label} in {card}"))
        .value
}

#[test]
fn every_page_of_every_footer_is_paid_bounded_and_valid() {
    for bytes in [small(), wide(), empty()] {
        with_footer(bytes, |footer| {
            for page in pages_of(footer) {
                let built = build_page(footer, page, usize::MAX).unwrap();
                assert!(
                    built.allocated <= built.paid - built.scratch,
                    "{page:?}: allocated {} of {} paid",
                    built.allocated,
                    built.paid - built.scratch
                );
                assert!(built.allocations <= built.requests, "{page:?}");
                assert_eq!(built.reallocations, 0, "{page:?} grew a Vec");
                assert!(
                    built.validated <= built.scratch,
                    "{page:?}: validation allocated {} of {} scratch",
                    built.validated,
                    built.scratch
                );
                assert!(built.links <= MAX_LINKS, "{page:?}: {} links", built.links);
                let own = built.requests - built.links * LINK_REQUESTS - 1;
                assert!(own <= MAX_REQUESTS, "{page:?}: {own} requests");
                let result = DocumentPageResultV1::new(built.page);
                result
                    .validate()
                    .unwrap_or_else(|error| panic!("{page:?}: {error:?}"));
                serde_json::to_vec(&result).unwrap();
            }
        });
    }
}

#[test]
fn one_byte_less_than_a_page_paid_is_refused_without_a_panic() {
    with_footer(small(), |footer| {
        for page in pages_of(footer) {
            let built = build_page(footer, page, usize::MAX).unwrap();
            let controls = Layout::array::<usize>(REQUESTS).unwrap().size();
            assert!(build_page(footer, page, controls + built.total).is_ok());
            assert_eq!(
                build_page(footer, page, controls + built.total - 1).err(),
                Some(Failure::Capacity),
                "{page:?}"
            );
        }
    });
}

#[test]
fn a_page_the_footer_does_not_have_is_refused_before_any_request() {
    with_footer(small(), |footer| {
        for (page, subject) in [
            (FooterPage::RowGroups { offset: 32 }, "footer-window"),
            (FooterPage::Schema { offset: 32 }, "footer-window"),
            (
                FooterPage::RowGroup {
                    row_group: 2,
                    offset: 0,
                },
                "footer-row-group",
            ),
            (
                FooterPage::RowGroup {
                    row_group: 0,
                    offset: 32,
                },
                "footer-window",
            ),
            (
                FooterPage::ColumnChunk {
                    row_group: 1,
                    column: 2,
                },
                "footer-column",
            ),
        ] {
            let payer = Budget::new(usize::MAX);
            let links = Links {
                links: Cell::new(0),
            };
            let mut model = Model::new(&payer, REQUESTS, MAX_REQUEST_BYTES, 0).unwrap();
            let error = build(&mut model, &links, footer, &SUBJECT, page).unwrap_err();
            assert_eq!(error, Failure::Refused(subject), "{page:?}");
            assert_eq!(model.requests(), 0, "{page:?}");
        }
    });
    // A window off the grid, or a selector a page does not take, names no page.
    assert_eq!(FooterPage::from_parts(Section::Schema, 8, None, None), None);
    assert_eq!(FooterPage::from_parts(Section::File, 32, None, None), None);
    assert_eq!(
        FooterPage::from_parts(Section::RowGroups, 0, Some(0), None),
        None
    );
    assert_eq!(
        FooterPage::from_parts(Section::RowGroup, 0, None, None),
        None
    );
    assert_eq!(
        FooterPage::from_parts(Section::ColumnChunk, 0, Some(1), None),
        None
    );
    for page in [
        FooterPage::File,
        FooterPage::Schema { offset: 32 },
        FooterPage::RowGroups { offset: 0 },
        FooterPage::RowGroup {
            row_group: 3,
            offset: 64,
        },
        FooterPage::ColumnChunk {
            row_group: 3,
            column: 7,
        },
    ] {
        assert_eq!(
            FooterPage::from_parts(
                page.section(),
                page.offset(),
                page.row_group(),
                page.column()
            ),
            Some(page)
        );
    }
}

#[test]
fn the_data_file_page_draws_figures_its_columns_and_its_declarations() {
    with_footer(small(), |footer| {
        let page = build_page(footer, FooterPage::File, usize::MAX)
            .unwrap()
            .page;
        assert_eq!(page.title, "part-00000.parquet");
        assert_eq!(page.kind.as_deref(), Some("Data file"));
        assert_eq!(page.icon.as_deref(), Some("tableDataFile"));
        assert_eq!(page.breadcrumbs.len(), 1);
        assert_eq!(value(&page, "Data file", "Rows"), &Value::count(5));
        assert!(matches!(
            value(&page, "Data file", "Row Groups"),
            Value::Link { label, .. } if label == "2"
        ));
        assert!(matches!(
            value(&page, "Data file", "Leaf columns"),
            Value::Link { label, .. } if label == "2"
        ));
        let picture = page
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::KeyValues {
                    title: Some(title),
                    rows,
                    layout: Some(KeyValuesLayout::Bars),
                    ..
                } if title == "Compressed per column" => Some(rows),
                _ => None,
            })
            .unwrap();
        let mut columns = picture
            .iter()
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>();
        columns.sort_unstable();
        assert_eq!(columns, ["original_id", "source_optional"]);
        assert!(matches!(
            value(&page, "Footer", "Statistics"),
            Value::Absent { .. }
        ));
        assert_eq!(
            value(&page, "Source reads", "Metadata bytes read"),
            &Value::bytes(4096)
        );
        assert_eq!(
            value(&page, "Source reads", "Data bytes read"),
            &Value::bytes(0)
        );
    });
}

#[test]
fn pages_take_parquets_kinds_and_codecs_and_encodings_draw_its_storage_marks() {
    with_footer(small(), |footer| {
        let page = |selected| build_page(footer, selected, usize::MAX).unwrap().page;
        // Kinds in Parquet's sentence case; titles keep the capitals.
        let groups = page(FooterPage::RowGroups { offset: 0 });
        assert_eq!(
            (groups.kind.as_deref(), groups.title.as_str()),
            (Some("Row groups"), "Row Groups")
        );
        let group = page(FooterPage::RowGroup {
            row_group: 0,
            offset: 0,
        });
        assert_eq!(group.kind.as_deref(), Some("Row group"));
        let chunk = page(FooterPage::ColumnChunk {
            row_group: 0,
            column: 0,
        });
        assert_eq!(chunk.kind.as_deref(), Some("Column chunk"));
        // The codec and each encoding draw the mark Parquet's pages draw.
        let Value::Text {
            value: codec,
            mark: Some(mark),
        } = value(&chunk, "Identity and encoding", "Codec")
        else {
            panic!("a marked codec")
        };
        assert_eq!(
            mark,
            prisena_model::storage_mark::compression_codec_mark(
                prisena_model::storage_mark::codec_token(codec)
            )
        );
        let Value::List { items, .. } = value(&chunk, "Identity and encoding", "Encodings") else {
            panic!("the encodings")
        };
        assert!(!items.is_empty());
        for item in items {
            let Value::Text {
                value: encoding,
                mark: Some(mark),
            } = item
            else {
                panic!("a marked encoding: {item:?}")
            };
            assert_eq!(
                mark,
                prisena_model::storage_mark::value_encoding_mark(encoding)
            );
        }
        // The Column Chunks table marks each row's codec too.
        let Some(Block::Table { rows, columns, .. }) = group
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Table { .. }))
        else {
            panic!("the Column Chunks table")
        };
        let at = columns
            .iter()
            .position(|column| column.id == "codec")
            .unwrap();
        assert!(
            rows.iter()
                .all(|row| matches!(&row[at], Value::Text { mark: Some(_), .. }))
        );
    });
}

#[test]
fn listings_page_through_windows_and_link_every_record() {
    with_footer(wide(), |footer| {
        let groups = build_page(footer, FooterPage::RowGroups { offset: 0 }, usize::MAX)
            .unwrap()
            .page;
        let table = groups
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Table { rows, total, .. } => Some((rows, *total)),
                _ => None,
            })
            .unwrap();
        assert_eq!(table.0.len(), 32);
        assert_eq!(table.1, Some(32));
        // More than sixteen Row Groups are drawn as a series.
        assert!(groups.blocks.iter().any(|block| matches!(
            block,
            Block::KeyValues {
                layout: Some(KeyValuesLayout::Series),
                ..
            }
        )));

        let first = build_page(
            footer,
            FooterPage::RowGroup {
                row_group: 31,
                offset: 0,
            },
            usize::MAX,
        )
        .unwrap()
        .page;
        let second = build_page(
            footer,
            FooterPage::RowGroup {
                row_group: 31,
                offset: 32,
            },
            usize::MAX,
        )
        .unwrap()
        .page;
        assert_ne!(first.id, second.id);
        let labels = |page: &Page| -> Vec<String> {
            page.actions
                .iter()
                .map(|action| match action {
                    Value::Link { label, .. } => label.clone(),
                    other => panic!("{other:?}"),
                })
                .collect()
        };
        assert_eq!(
            labels(&first),
            ["part-00000.parquet", "Row Groups", "Next window"]
        );
        assert_eq!(
            labels(&second),
            ["part-00000.parquet", "Row Groups", "Previous window"]
        );
        // Fifteen columns by stored bytes and one bar for the rest.
        let picture = rows(&first, "Compressed per Column Chunk");
        assert_eq!(picture.len(), 16);
        assert_eq!(picture[15].label, "25 other Column Chunks");
        assert!(picture[..15].iter().all(|row| row.link.is_some()));
        assert_eq!(
            first
                .breadcrumbs
                .iter()
                .map(|crumb| crumb.label.as_str())
                .collect::<Vec<_>>(),
            ["part-00000.parquet", "Row Groups", "Row Group #31"]
        );
    });
}

#[test]
fn oversized_source_text_is_absent_and_long_paths_fall_back_to_positions() {
    with_footer(wide(), |footer| {
        let file = build_page(footer, FooterPage::File, usize::MAX)
            .unwrap()
            .page;
        assert!(matches!(
            value(&file, "Footer", "Created by"),
            Value::Absent { .. }
        ));
        // A 300-byte name is a valid cell but not a label: its page is
        // titled by its position, its path cell still states it.
        let named = build_page(
            footer,
            FooterPage::ColumnChunk {
                row_group: 0,
                column: 37,
            },
            usize::MAX,
        )
        .unwrap()
        .page;
        assert_eq!(named.title, "Column Chunk #37");
        assert_eq!(
            value(&named, "Identity and encoding", "Path"),
            &Value::text("l".repeat(300))
        );
        let omitted = build_page(
            footer,
            FooterPage::ColumnChunk {
                row_group: 0,
                column: 38,
            },
            usize::MAX,
        )
        .unwrap()
        .page;
        assert!(matches!(
            value(&omitted, "Identity and encoding", "Path"),
            Value::Absent { .. }
        ));
        let nested = build_page(
            footer,
            FooterPage::ColumnChunk {
                row_group: 0,
                column: 39,
            },
            usize::MAX,
        )
        .unwrap()
        .page;
        assert_eq!(nested.title, "nested.text");
        assert_eq!(nested.actions.len(), 3);
    });
}

#[test]
fn the_schema_page_lists_nodes_depth_first_with_their_annotations() {
    with_footer(wide(), |footer| {
        let second = build_page(footer, FooterPage::Schema { offset: 32 }, usize::MAX)
            .unwrap()
            .page;
        let rows = second
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Table { rows, total, .. } => {
                    assert_eq!(*total, Some(41));
                    Some(rows)
                }
                _ => None,
            })
            .unwrap();
        // Nodes 32–40: c32–c36, the two long names, the group, its leaf.
        assert_eq!(rows.len(), 9);
        assert!(matches!(&rows[7][2], Value::Absent { .. }));
        assert!(matches!(
            &rows[8][5],
            Value::Type { value, .. } if value == "String" || value == "UTF8"
        ));
        assert_eq!(rows[8][1], Value::count(2));
    });
}

/// A budget whose read is cancelled at its `at`th checkpoint.
struct Cancelling {
    budget: Budget,
    calls: Cell<usize>,
    at: usize,
}

impl Payer for Cancelling {
    type Lease = usize;
    type Error = Failure;

    fn reserve(&self, kind: RequestKind, bytes: usize) -> Result<usize, Failure> {
        self.budget.reserve(kind, bytes)
    }

    fn checkpoint(&self) -> Result<(), Failure> {
        let calls = self.calls.get() + 1;
        self.calls.set(calls);
        if calls == self.at {
            Err(Failure::Cancelled)
        } else {
            Ok(())
        }
    }

    fn refused(&self, subject: &'static str) -> Failure {
        Failure::Refused(subject)
    }
}

#[test]
fn a_cancelled_read_stops_every_page_with_its_own_failure() {
    let run = |footer: FooterEvidence<'_>, page: FooterPage, at: usize| {
        let payer = Cancelling {
            budget: Budget::new(usize::MAX),
            calls: Cell::new(0),
            at,
        };
        let links = Links {
            links: Cell::new(0),
        };
        let mut model = Model::new(&payer, REQUESTS, MAX_REQUEST_BYTES, 0).unwrap();
        let built = build(&mut model, &links, footer, &SUBJECT, page).map(drop);
        (built, payer.calls.get())
    };
    with_footer(wide(), |footer| {
        for page in [
            FooterPage::File,
            FooterPage::Schema { offset: 32 },
            FooterPage::RowGroups { offset: 0 },
            FooterPage::RowGroup {
                row_group: 31,
                offset: 32,
            },
        ] {
            let (built, calls) = run(footer, page, usize::MAX);
            assert!(built.is_ok() && calls > 0, "{page:?} walks the footer");
            for at in [1, calls / 2 + 1, calls] {
                assert_eq!(
                    run(footer, page, at).0,
                    Err(Failure::Cancelled),
                    "{page:?} at {at}"
                );
            }
        }
    });
}
