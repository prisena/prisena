//! A real official Paimon append data file, prepared from memory by the
//! neutral helper; this unit fixture grants no Session, source or native
//! authority. The actual LiveRead's funding and source fences are covered by
//! the Worker's Host tests.
use super::*;
use prisena_parquet_admission::physical::{ExactRangeSource, PhysicalControl};

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../test-data/paimon-append-read-v1/append/bucket-0/",
    "data-573da12e-97d4-4aed-9ba9-5c3e3ff7c8e1-0.parquet"
);

struct Memory(Bytes);
impl ExactRangeSource for Memory {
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
struct Open;
impl PhysicalControl for Open {
    type Error = &'static str;
    type Permit = ();
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn reserve(&mut self, _: u64) -> Result<(), Self::Error> {
        Ok(())
    }
}
/// A payer with no budget, for pages whose cost is not under test.
struct Free;
impl Payer for Free {
    type Lease = ();
    type Error = AdapterFailure;
    fn reserve(&self, _: RequestKind, _: usize) -> Result<(), AdapterFailure> {
        Ok(())
    }
    fn refused(&self, subject: &'static str) -> AdapterFailure {
        refused(subject)
    }
}

fn request(page: FooterPage) -> FooterRequest {
    FooterRequest {
        entry: 3,
        section: page.section(),
        offset: page.offset(),
        row_group: page.row_group(),
        column: page.column(),
        revision: "revision-held-append".to_owned(),
    }
}

#[test]
fn request_is_closed_and_refuses_the_earlier_section_names() {
    for raw in [
        r#"{"entry":0,"revision":"r","offset":-1}"#,
        r#"{"entry":0,"revision":"r","offset":null}"#,
        r#"{"entry":0,"revision":"r","path":"bucket-0/data.parquet"}"#,
        r#"{"entry":0,"revision":"r","section":"overview"}"#,
        r#"{"entry":0,"revision":"r","section":"columns","rowGroup":0}"#,
        r#"{"entry":0,"revision":"r","column":-1}"#,
        r#"{"entry":4294967296,"revision":"r"}"#,
        r#"{"activeFile":0,"revision":"r"}"#,
    ] {
        assert!(
            super::super::request::<FooterRequest>(raw.as_bytes(), SUBJECT).is_err(),
            "{raw}"
        );
    }
    let parsed: FooterRequest = super::super::request(
        br#"{"entry":7,"section":"columnChunk","rowGroup":0,"column":2,"revision":"r"}"#,
        SUBJECT,
    )
    .unwrap();
    assert_eq!(
        FooterPage::from_parts(
            parsed.section,
            parsed.offset,
            parsed.row_group,
            parsed.column
        ),
        Some(FooterPage::ColumnChunk {
            row_group: 0,
            column: 2
        })
    );
}

#[test]
fn the_longest_private_request_fits_its_operation_bound() {
    let revision = "r".repeat(128);
    let load = Load {
        entry: u32::MAX,
        section: Section::ColumnChunk,
        offset: u32::MAX,
        row_group: Some(u32::MAX),
        column: Some(u32::MAX),
        revision: &revision,
    };
    assert!(serde_json::to_vec(&load).unwrap().len() <= MAX_OPERATION_BYTES);
}

#[test]
fn page_identity_names_entry_section_group_column_and_window() {
    let mut model = Model::new(&Free, 64, largest(), 0).unwrap();
    let mut ids = Vec::new();
    for (entry, page) in [
        (
            3,
            FooterPage::RowGroup {
                row_group: 1,
                offset: 32,
            },
        ),
        (
            4,
            FooterPage::RowGroup {
                row_group: 1,
                offset: 32,
            },
        ),
        (
            3,
            FooterPage::RowGroup {
                row_group: 1,
                offset: 0,
            },
        ),
        (
            3,
            FooterPage::ColumnChunk {
                row_group: 1,
                column: 32,
            },
        ),
        (3, FooterPage::Schema { offset: 32 }),
    ] {
        ids.push(id(&mut model, entry, page).unwrap());
    }
    assert!(ids[0].starts_with("paimon-held-data-3-row-group-rg-1-col-4294967295-window-32"));
    for (index, first) in ids.iter().enumerate() {
        assert!(ids[index + 1..].iter().all(|other| other != first));
    }
}

#[test]
fn a_real_official_append_data_file_draws_every_footer_page() {
    let bytes = Bytes::from(std::fs::read(FIXTURE).unwrap());
    let prepared =
        physical::prepare_ranges(Memory(bytes), (), RangeLimits::bounded_columns(), &mut Open)
            .unwrap();
    let footer = prepared.footer_evidence();
    let mut pages = vec![
        FooterPage::File,
        FooterPage::Schema { offset: 0 },
        FooterPage::RowGroups { offset: 0 },
    ];
    for row_group in 0..footer.row_group_count() {
        pages.push(FooterPage::RowGroup {
            row_group: row_group as u32,
            offset: 0,
        });
        for column in 0..footer.row_group(row_group).unwrap().column_count() {
            pages.push(FooterPage::ColumnChunk {
                row_group: row_group as u32,
                column: column as u32,
            });
        }
    }
    for page in pages {
        let request = request(page);
        let mut model = Model::new(&Free, REQUESTS, largest(), error_bytes()).unwrap();
        let built = footer::build(
            &mut model,
            &Links {
                request: &request,
                rows: true,
                path: "bucket-0/data-573da12e-97d4-4aed-9ba9-5c3e3ff7c8e1-0.parquet",
            },
            footer,
            &Subject {
                name: "bucket-0/data-573da12e-97d4-4aed-9ba9-5c3e3ff7c8e1-0.parquet",
                kind: KIND,
                read: [512, 0],
            },
            page,
        )
        .unwrap();
        let value = model.envelope(built).unwrap();
        model.validate(&value).unwrap();
        assert!(encoded_len(&value).unwrap() > 0);
        if page == FooterPage::File {
            assert_eq!(
                value.page.title,
                "data-573da12e-97d4-4aed-9ba9-5c3e3ff7c8e1-0.parquet"
            );
            assert_eq!(value.page.kind.as_deref(), Some(KIND));
            // The file's own rows first, then the table's page for its
            // manifest entry, the very page the Data files listing opens.
            let [rows, entry] = value.page.actions.as_slice() else {
                panic!("two ways back: {:?}", value.page.actions)
            };
            let Value::Link {
                label,
                target: LinkTarget::Rows { operation },
                ..
            } = rows
            else {
                panic!("the file's rows")
            };
            assert_eq!(label, ROWS);
            assert_eq!(operation.function_id, PREVIEW_FUNCTION);
            assert_eq!(
                operation.request,
                serde_json::json!({ "entry": request.entry })
            );
            let Value::Link {
                label,
                target: LinkTarget::DeferredPage { page },
                ..
            } = entry
            else {
                panic!("the manifest entry's page")
            };
            assert_eq!(label, ENTRY);
            let listed = super::super::document::file_page(
                "bucket-0/data-573da12e-97d4-4aed-9ba9-5c3e3ff7c8e1-0.parquet",
                request.entry as usize,
            );
            assert_eq!(
                listed.title,
                "data-573da12e-97d4-4aed-9ba9-5c3e3ff7c8e1-0.parquet"
            );
            assert_eq!(
                (&page.id, &page.title, &page.kind, &page.icon, &page.load),
                (
                    &listed.id,
                    &listed.title,
                    &listed.kind,
                    &listed.icon,
                    &listed.load
                )
            );
        }
    }
}
