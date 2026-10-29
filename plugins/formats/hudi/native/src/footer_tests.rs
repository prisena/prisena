//! A real Hudi v6 base file, prepared from memory by the neutral helper under
//! its Hudi footer profile; this unit fixture grants no Session, source or
//! native authority. The actual LiveRead's funding and source fences are
//! covered by the Worker's Host tests.
use super::*;
use prisena_parquet_admission::physical::{ExactRangeSource, PhysicalControl};

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../crates/prisena-parquet-admission/checks/hudi_v6/testdata/",
    "v6_nonpartitioned-1-0.parquet"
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

const REVISION: &str =
    "hudi-cow-recipe-sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn request(page: FooterPage) -> FooterRequest {
    FooterRequest {
        file: 3,
        section: page.section(),
        offset: page.offset(),
        row_group: page.row_group(),
        column: page.column(),
        revision: REVISION.to_owned(),
    }
}

#[test]
fn request_is_closed_and_refuses_the_earlier_section_names() {
    for raw in [
        r#"{"file":0,"revision":"r","offset":-1}"#,
        r#"{"file":0,"revision":"r","offset":null}"#,
        r#"{"file":0,"revision":"r","path":"base.parquet"}"#,
        r#"{"file":0,"revision":"r","section":"overview"}"#,
        r#"{"file":0,"revision":"r","section":"columns","rowGroup":0}"#,
        r#"{"file":0,"revision":"r","column":-1}"#,
        r#"{"file":4294967296,"revision":"r"}"#,
        r#"{"entry":0,"revision":"r"}"#,
        r#"["file",0]"#,
    ] {
        assert!(super::request(raw.as_bytes()).is_err(), "{raw}");
    }
    let parsed = super::request(
        br#"{"file":7,"section":"columnChunk","rowGroup":0,"column":2,"revision":"r"}"#,
    )
    .unwrap();
    assert_eq!(parsed.file, 7);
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
    let revision = "r".repeat(MAX_REVISION_BYTES);
    let load = Load {
        file: u32::MAX,
        section: Section::ColumnChunk,
        offset: u32::MAX,
        row_group: Some(u32::MAX),
        column: Some(u32::MAX),
        revision: &revision,
    };
    assert!(serde_json::to_vec(&load).unwrap().len() <= MAX_OPERATION_BYTES);
}

#[test]
fn page_identity_names_file_section_group_column_and_window() {
    let mut model = Model::new(&Free, 64, largest(), 0).unwrap();
    let mut ids = Vec::new();
    for (file, page) in [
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
        ids.push(id(&mut model, file, page).unwrap());
    }
    assert!(ids[0].starts_with("hudi-held-data-3-row-group-rg-1-col-4294967295-window-32"));
    for (index, first) in ids.iter().enumerate() {
        assert!(ids[index + 1..].iter().all(|other| other != first));
    }
}

#[test]
fn the_open_link_opens_the_data_file_page_within_its_open_price() {
    // The Open draws one link per held base file and prices each with
    // `link_bytes`; measure the real constructor against that price.
    let (value, peak, _) = crate::test_alloc::measure(|| link(u32::MAX as usize, REVISION));
    let value = value.unwrap();
    assert!(peak <= link_bytes(), "{peak} > {}", link_bytes());
    let Value::Link {
        label,
        target: LinkTarget::DeferredPage { page },
        ..
    } = &value
    else {
        panic!("a footer link opens a deferred page");
    };
    assert_eq!(label, NAVIGATION);
    let parsed = super::request(&serde_json::to_vec(&page.load.request).unwrap()).unwrap();
    assert_eq!(
        (parsed.file, parsed.section, parsed.revision.as_str()),
        (u32::MAX, Section::File, REVISION)
    );
    // It names the very page the read returns, so the Workbench keeps one.
    let mut model = Model::new(&Free, 4, largest(), 0).unwrap();
    assert_eq!(page.id, id(&mut model, u32::MAX, FooterPage::File).unwrap());
    assert!(link(u32::MAX as usize + 1, REVISION).is_err());
    assert!(link(0, &"r".repeat(MAX_REVISION_BYTES + 1)).is_err());
}

#[test]
fn a_real_hudi_v6_base_file_draws_every_footer_page_under_its_profile() {
    let bytes = Bytes::from(std::fs::read(FIXTURE).unwrap());
    // Hudi's footers outgrow the default profile; its own admits them.
    let prepared = physical::prepare_ranges_with_options(
        Memory(bytes),
        (),
        RangeLimits::bounded_columns(),
        PhysicalOptions::hudi_v6_cow(),
        &mut Open,
    )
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
                back: Some(Back::Slice {
                    ordinal: 0,
                    page: true,
                }),
            },
            footer,
            &Subject {
                name: "20240418/base.parquet",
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
            assert_eq!(value.page.title, "base.parquet");
            assert_eq!(value.page.kind.as_deref(), Some(KIND));
            // The slice's own rows first, then its page.
            let labels = value
                .page
                .actions
                .iter()
                .map(|action| match action {
                    Value::Link { label, target, .. } => (label.as_str(), target.clone()),
                    _ => panic!("a link"),
                })
                .collect::<Vec<_>>();
            assert_eq!(
                labels,
                [
                    (
                        ROWS,
                        LinkTarget::rows(OperationRef::with_request(
                            PREVIEW_FUNCTION,
                            serde_json::json!({ "slice": 0 })
                        ))
                    ),
                    (SLICE, LinkTarget::page("cow-slice-0")),
                ]
            );
        }
    }
}

#[test]
fn the_data_file_page_leads_back_to_the_page_that_lists_its_slice_or_member() {
    let bytes = Bytes::from(std::fs::read(FIXTURE).unwrap());
    let prepared = physical::prepare_ranges_with_options(
        Memory(bytes),
        (),
        RangeLimits::bounded_columns(),
        PhysicalOptions::hudi_v6_cow(),
        &mut Open,
    )
    .unwrap();
    let request = request(FooterPage::File);
    let actions = |back: Option<Back>| {
        let mut model = Model::new(&Free, REQUESTS, largest(), error_bytes()).unwrap();
        let built = footer::build(
            &mut model,
            &Links {
                request: &request,
                back,
            },
            prepared.footer_evidence(),
            &Subject {
                name: "20240418/base.parquet",
                kind: KIND,
                read: [512, 0],
            },
            FooterPage::File,
        )
        .unwrap();
        let value = model.envelope(built).unwrap();
        model.validate(&value).unwrap();
        value
            .page
            .actions
            .iter()
            .map(|action| match action {
                Value::Link { label, target, .. } => (label.clone(), target.clone()),
                _ => panic!("a link"),
            })
            .collect::<Vec<_>>()
    };
    // A slice the Open gave no page of its own: the Slices window that
    // lists it, after its rows.
    let slice = actions(Some(Back::Slice {
        ordinal: 17,
        page: false,
    }));
    assert_eq!(slice.len(), 2);
    assert_eq!(
        slice[1],
        (SLICE.to_owned(), LinkTarget::page("cow-slices-16"))
    );
    // A MOR base member: the associations window that lists it, and no rows,
    // since MOR slices offer none.
    assert_eq!(
        actions(Some(Back::Associations { ordinal: 20 })),
        [(
            ASSOCIATIONS.to_owned(),
            LinkTarget::page("mor-associated-16")
        )]
    );
    assert!(actions(None).is_empty());
}
