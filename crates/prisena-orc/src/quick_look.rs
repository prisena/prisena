//! The Quick Look Account for one retained ORC subject (ADR-0087).
//!
//! A picture is a *projection*, never a read: everything below comes from the
//! Postscript, Footer, Stripe Footer and Stream inventory this Session already
//! retained at Open, so the module performs no stat, no open and no read and
//! answers just as well after the source has changed underneath it.
//!
//! Three subjects cross something. The file itself crosses **Stripes × the
//! schema's Columns**, and a cell is one column of one stripe. A Stripe crosses
//! **its Columns × the Stream kinds it wrote**, and a Column is the same picture
//! with one row, because a column's children *are* leaves (ADR-0087). Both axes
//! are layers ORC actually wrote, so both are native everywhere.
//!
//! Every load here states bytes and Streams and no record count. A column of a
//! stripe declares no rows of its own — the stripe's row count is a fact of the
//! whole stripe, not of one of its columns — and a head may not carry a reading
//! its cells lack, or the row margin and the column margin would total two
//! different things drawn as one grid. The account says so in its notes rather
//! than borrowing the stripe's number.

use std::collections::BTreeMap;

use prisena_model::CommandResult;
use prisena_model::quick_look::{
    AxisHead, NoteBook, Projection, QUICK_LOOK_MAX_LABEL_BYTES, QUICK_LOOK_MAX_LEAD_BYTES,
    QuickLookAccount, QuickLookAxisKind, QuickLookDetail, QuickLookIdentity, QuickLookLeafKind,
    QuickLookLoad, QuickLookRecordWord, QuickLookRequest, QuickLookRibbonHead,
    QuickLookRibbonHeadKind, QuickLookSubject, SourceCell, SourceRibbonMember, bounded_utf8,
    ribbon_members,
};

use crate::{OrcStreamEvidence, OrcStructure, OrcSubject};

/// The Stripe section a Stream was written into, in the word the retained
/// Stream evidence already publishes.
const INDEX_SECTION: &str = "index";

/// A column of a stripe weighs bytes and Streams and nothing else, so this is
/// every cell's record shape on every ORC subject.
const NO_RECORD_COUNT: &str = "A column of a stripe declares no record count of its own, so this picture weighs bytes and Streams; the stripe's own row count is a fact of the Stripe's page.";

// ---------------------------------------------------------------------------
// Projection
// ---------------------------------------------------------------------------

/// Project one bounded Quick Look Account from a retained ORC subject.
///
/// Pure: the Structure was sealed at Open, so nothing here touches the file.
pub fn quick_look_account(
    subject: &OrcSubject,
    request: &QuickLookRequest,
) -> CommandResult<QuickLookAccount> {
    match &request.subject {
        QuickLookSubject::Target => target_account(subject, request.detail),
        QuickLookSubject::OrcStripe { stripe } => {
            streams_account(subject, *stripe, None, request.detail)
        }
        QuickLookSubject::OrcColumn { stripe, column } => {
            streams_account(subject, *stripe, Some(*column), request.detail)
        }
        QuickLookSubject::ParquetRowGroup { .. } | QuickLookSubject::ParquetColumnChunk { .. } => {
            Err(
                "This subject is an ORC file, so it has no Parquet node to draw a Quick Look Account for"
                    .to_string(),
            )
        }
        QuickLookSubject::PaimonPartition { .. } | QuickLookSubject::PaimonBucket { .. } => Err(
            "This subject is an ORC file, so it has no Paimon node to draw a Quick Look Account for"
                .to_string(),
        ),
    }
}

/// Stripes × the schema's Columns, one cell per column of one stripe.
fn target_account(
    subject: &OrcSubject,
    detail: QuickLookDetail,
) -> CommandResult<QuickLookAccount> {
    let structure = subject.structure();
    let mut notes = NoteBook::default();

    let rows = structure
        .stripes
        .iter()
        .map(|stripe| stripe_head(stripe.ordinal))
        .collect::<Vec<_>>();
    let columns = structure
        .schema
        .iter()
        .map(|node| {
            let label = column_label(structure, node.column_id);
            AxisHead {
                key: format!("column:{}", node.column_id),
                short: notes.bounded(label.clone(), QUICK_LOOK_MAX_LABEL_BYTES),
                label: notes.bounded(label, QUICK_LOOK_MAX_LABEL_BYTES),
                // One column id crossed with every stripe is not one node; the
                // column of one stripe under a cell is the node with an address.
                identity: None,
            }
        })
        .collect::<Vec<_>>();

    // One cell per crossing that wrote at least one Stream. A column with no
    // Stream in a stripe wrote nothing there, and an empty cell says that more
    // honestly than a zero would.
    let mut crossings: BTreeMap<(usize, usize), StreamSum> = BTreeMap::new();
    let mut unaddressed = 0_usize;
    for stream in &structure.streams {
        let (Some(row), Some(column)) = (
            stripe_row(structure, stream.stripe_ordinal),
            schema_column(structure, stream.column_id),
        ) else {
            unaddressed = unaddressed.saturating_add(1);
            continue;
        };
        crossings.entry((row, column)).or_default().add(stream);
    }
    if unaddressed > 0 {
        notes.state(format!(
            "{unaddressed} Streams name a Stripe or a column this Session did not retain and are not drawn"
        ));
    }
    notes.state(NO_RECORD_COUNT.to_string());

    let cells = crossings
        .into_iter()
        .map(|((row, column), sum)| SourceCell {
            row,
            column,
            load: sum.load(),
            identity: Some(QuickLookIdentity::OrcColumn {
                stripe: structure.stripes[row].ordinal,
                column: structure.schema[column].column_id as usize,
            }),
            flags: Vec::new(),
            // A crossing's Streams are this picture's leaves, which the load
            // already counts; ORC declares no second population here.
            nested: None,
        })
        .collect::<Vec<_>>();

    let projection = Projection {
        subject: QuickLookSubject::Target,
        row_kind: QuickLookAxisKind::Stripe,
        column_kind: QuickLookAxisKind::Column,
        rows_native: true,
        columns_native: true,
        leaf_kind: QuickLookLeafKind::Stream,
        record_word: QuickLookRecordWord::Rows,
        row_noun: "Stripes",
        column_noun: "Columns",
        rows,
        columns,
        cells,
        // Both states of detail are the same subject, so both carry the
        // target's own lineage.
        ribbon: Some(orc_ribbon(subject, &mut notes)),
    };
    match schema_refusal(structure) {
        Some(reason) => Ok(projection.unavailable(reason, detail)),
        None => projection.finish(detail, notes),
    }
}

/// Columns × Stream kinds, one cell per Stream.
///
/// `column` narrows the rows to the one column, which is what makes a Column's
/// own picture a single row rather than a diagonal. The kind axis is then read
/// from that column's own Streams, so a picture never draws a kind the subject
/// in front of the reader never wrote.
fn streams_account(
    subject: &OrcSubject,
    stripe: usize,
    column: Option<usize>,
    detail: QuickLookDetail,
) -> CommandResult<QuickLookAccount> {
    let structure = subject.structure();
    if stripe_row(structure, stripe).is_none() {
        return Err(format!(
            "Stripe {stripe} does not exist (file has {} stripes)",
            structure.stripes.len()
        ));
    }
    let declared: Vec<u32> = structure
        .columns
        .iter()
        .filter(|item| item.stripe_ordinal == stripe)
        .map(|item| item.column_id)
        .collect();
    let ordinals: Vec<u32> = match column {
        None => declared.clone(),
        Some(column) => {
            let wanted = u32::try_from(column)
                .ok()
                .filter(|id| declared.contains(id));
            let Some(wanted) = wanted else {
                return Err(format!(
                    "Column {column} does not exist in stripe {stripe} (stripe declares {} columns)",
                    declared.len()
                ));
            };
            vec![wanted]
        }
    };

    let mut notes = NoteBook::default();
    let row_of: BTreeMap<u32, usize> = ordinals
        .iter()
        .enumerate()
        .map(|(row, id)| (*id, row))
        .collect();
    let owned: Vec<&OrcStreamEvidence> = structure
        .streams
        .iter()
        .filter(|stream| stream.stripe_ordinal == stripe && row_of.contains_key(&stream.column_id))
        .collect();
    // A Column subject leaves out every other column's Streams on purpose. A
    // Stripe subject draws them all, so a Stream naming a column the Stripe
    // Footer never declared an encoding for is evidence the picture could not
    // place, and the account says how much of the stripe it left out.
    if column.is_none() {
        let undeclared = structure
            .streams
            .iter()
            .filter(|stream| {
                stream.stripe_ordinal == stripe && !row_of.contains_key(&stream.column_id)
            })
            .count();
        if undeclared > 0 {
            notes.state(format!(
                "{undeclared} Streams name a column this Stripe declared no encoding for and are not drawn"
            ));
        }
    }

    let kinds = stream_kinds(&owned);
    let column_of: BTreeMap<&str, usize> = kinds
        .iter()
        .enumerate()
        .map(|(column, kind)| (*kind, column))
        .collect();

    let mut crowded = 0_usize;
    let mut drawn: BTreeMap<(usize, usize), ()> = BTreeMap::new();
    let mut cells = Vec::with_capacity(owned.len());
    for stream in &owned {
        let (Some(row), Some(column)) = (
            row_of.get(&stream.column_id).copied(),
            column_of.get(stream.kind.as_str()).copied(),
        ) else {
            continue;
        };
        if drawn.insert((row, column), ()).is_some() {
            crowded = crowded.saturating_add(1);
        }
        cells.push(SourceCell {
            row,
            column,
            load: QuickLookLoad {
                bytes: stream.length,
                records: None,
                delete_records: None,
                leaves: 1,
            },
            // The Stream ordinal is the address the Stream route already
            // carries; a column id would name several of them.
            identity: Some(QuickLookIdentity::OrcStream {
                stripe,
                stream: stream.stream_ordinal,
            }),
            flags: Vec::new(),
            nested: None,
        });
    }
    if crowded > 0 {
        notes.state(format!(
            "{crowded} Streams share a column and kind with another Stream of this Stripe; those cells sum their Streams and open none of them"
        ));
    }
    notes.state(NO_RECORD_COUNT.to_string());

    let rows = ordinals
        .iter()
        .map(|id| {
            let label = column_label(structure, *id);
            AxisHead {
                key: format!("column:{id}"),
                short: notes.bounded(label.clone(), QUICK_LOOK_MAX_LABEL_BYTES),
                label: notes.bounded(label, QUICK_LOOK_MAX_LABEL_BYTES),
                identity: Some(QuickLookIdentity::OrcColumn {
                    stripe,
                    column: *id as usize,
                }),
            }
        })
        .collect::<Vec<_>>();
    let columns = kinds
        .iter()
        .map(|kind| AxisHead {
            key: format!("streamKind:{kind}"),
            label: bounded_utf8((*kind).to_string(), QUICK_LOOK_MAX_LABEL_BYTES),
            short: bounded_utf8((*kind).to_string(), QUICK_LOOK_MAX_LABEL_BYTES),
            // One kind crossed with every column is not one node.
            identity: None,
        })
        .collect::<Vec<_>>();

    Projection {
        subject: match column {
            None => QuickLookSubject::OrcStripe { stripe },
            Some(column) => QuickLookSubject::OrcColumn { stripe, column },
        },
        row_kind: QuickLookAxisKind::Column,
        column_kind: QuickLookAxisKind::StreamKind,
        rows_native: true,
        columns_native: true,
        leaf_kind: QuickLookLeafKind::Stream,
        record_word: QuickLookRecordWord::Rows,
        row_noun: "Columns",
        column_noun: "Stream kinds",
        rows,
        columns,
        cells,
        // The lineage belongs to the target. A layer beneath it inherits
        // nothing, and the decoder rejects one that arrives anyway.
        ribbon: None,
    }
    .finish(detail, notes)
}

// ---------------------------------------------------------------------------
// Coverage
// ---------------------------------------------------------------------------

/// Why a picture the Structure cannot answer states no axes at all.
///
/// ORC's Open policy rejects a file whose type, Stripe or Stream population
/// exceeds its budget rather than retaining a prefix of it, so a published ORC
/// Session always holds its whole inventory and `notRetained` can only come from
/// the `all` state's own bounds. What can still be missing is the schema: a
/// footer that declared no type has no column axis, and an account with no
/// column axis is a projection that could not be made rather than an empty file.
fn schema_refusal(structure: &OrcStructure) -> Option<String> {
    structure.schema.is_empty().then(|| {
        "This ORC Session retained no schema type, so there is no column axis to cross".to_string()
    })
}

// ---------------------------------------------------------------------------
// Ribbon
// ---------------------------------------------------------------------------

/// The file's own metadata lineage: Postscript → File footer → Stripe
/// statistics, then one head for the Stripe Footers with the stripes as
/// members.
///
/// Metadata never shares the data scale. A head's bytes are the bytes of the
/// trailer section it stands for, and the bar a member draws is measured inside
/// its own head, so a two-hundred-byte Stripe Footer is never drawn against a
/// gigabyte of Streams.
fn orc_ribbon(subject: &OrcSubject, notes: &mut NoteBook) -> Vec<QuickLookRibbonHead> {
    let structure = subject.structure();
    let overview = subject.overview();
    let extents = subject.metadata_extents();
    let chained = |key: &str, kind: QuickLookRibbonHeadKind, label: &str, lead: String, bytes| {
        QuickLookRibbonHead {
            key: key.to_string(),
            kind,
            label: label.to_string(),
            lead: Some(bounded_utf8(lead, QUICK_LOOK_MAX_LEAD_BYTES)),
            bytes,
            members: Vec::new(),
            chain: true,
        }
    };

    let mut heads = vec![
        chained(
            "postscript",
            QuickLookRibbonHeadKind::Postscript,
            "Postscript",
            postscript_lead(overview),
            extents.postscript_bytes,
        ),
        chained(
            "fileFooter",
            QuickLookRibbonHeadKind::FileFooter,
            "File footer",
            format!("{} stripes", overview.stripe_count),
            extents.footer_bytes,
        ),
    ];
    // The stripe-statistics Metadata section is optional, and a head weighing
    // zero would read as a section that exists and is empty rather than as one
    // the writer never wrote.
    if extents.metadata_bytes > 0 {
        heads.push(chained(
            "stripeStatistics",
            QuickLookRibbonHeadKind::StripeStatistics,
            "Stripe statistics",
            format!("{} records", overview.statistic_records),
            extents.metadata_bytes,
        ));
    }
    if !structure.stripes.is_empty() {
        heads.push(QuickLookRibbonHead {
            key: "stripeFooters".to_string(),
            kind: QuickLookRibbonHeadKind::StripeFooters,
            label: "Stripe footers".to_string(),
            lead: Some(bounded_utf8(
                format!("{} stripes", structure.stripes.len()),
                QUICK_LOOK_MAX_LEAD_BYTES,
            )),
            bytes: structure.stripes.iter().fold(0_u64, |total, stripe| {
                total.saturating_add(stripe.footer_bytes)
            }),
            members: ribbon_members(
                structure.stripes.iter().map(|stripe| SourceRibbonMember {
                    key: stripe.stripe_reference.clone(),
                    label: format!("#{}", stripe.ordinal),
                    lead: format!("{} streams", stripe.stream_count),
                    bytes: stripe.footer_bytes,
                }),
                notes,
            ),
            chain: false,
        });
    }
    heads
}

/// The Postscript's own lead reading: the ORC format version it declares, or
/// the compression kind when it declared no version.
fn postscript_lead(overview: &crate::OrcOverview) -> String {
    if overview.format_version.is_empty() {
        return non_empty(overview.compression.clone(), || "ORC".to_string());
    }
    format!(
        "v{}",
        overview
            .format_version
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(".")
    )
}

// ---------------------------------------------------------------------------
// Retained-Structure readings
// ---------------------------------------------------------------------------

/// One crossing's running weight: the Stream bytes it holds and how many
/// Streams that is.
#[derive(Clone, Copy, Default)]
struct StreamSum {
    bytes: u64,
    leaves: u64,
}

impl StreamSum {
    fn add(&mut self, stream: &OrcStreamEvidence) {
        self.bytes = self.bytes.saturating_add(stream.length);
        self.leaves = self.leaves.saturating_add(1);
    }

    const fn load(self) -> QuickLookLoad {
        QuickLookLoad {
            bytes: self.bytes,
            // A column declares no rows of its own, on either axis of either
            // subject.
            records: None,
            delete_records: None,
            leaves: self.leaves,
        }
    }
}

fn stripe_head(ordinal: usize) -> AxisHead {
    let label = format!("#{ordinal}");
    AxisHead {
        key: format!("stripe:{ordinal}"),
        short: label.clone(),
        label,
        identity: Some(QuickLookIdentity::OrcStripe { stripe: ordinal }),
    }
}

fn stripe_row(structure: &OrcStructure, ordinal: usize) -> Option<usize> {
    structure
        .stripes
        .iter()
        .position(|stripe| stripe.ordinal == ordinal)
}

fn schema_column(structure: &OrcStructure, column_id: u32) -> Option<usize> {
    structure
        .schema
        .iter()
        .position(|node| node.column_id == column_id)
}

/// The Stream kinds one set of Streams wrote: index-section kinds first, then
/// data-section kinds, each group in the order the kind first appears.
///
/// The two sections are separated because they are two different readings of a
/// column — what it costs to skip and what it costs to hold — and a picture that
/// interleaved them would put a Bloom filter between two data Streams.
fn stream_kinds<'a>(streams: &[&'a OrcStreamEvidence]) -> Vec<&'a str> {
    let mut ordered: Vec<&str> = Vec::new();
    for section in [INDEX_SECTION, "data"] {
        for stream in streams {
            if stream.section != section {
                continue;
            }
            let kind = stream.kind.as_str();
            if !ordered.contains(&kind) {
                ordered.push(kind);
            }
        }
    }
    ordered
}

/// The column's own verbatim label: the field name the schema declares for it,
/// or its column id when the schema named none — which is what the root type
/// and an array's element are.
fn column_label(structure: &OrcStructure, column_id: u32) -> String {
    structure
        .schema
        .iter()
        .find(|node| node.column_id == column_id)
        .and_then(|node| node.field_name.clone())
        .map_or_else(
            || column_id.to_string(),
            |name| non_empty(name, || column_id.to_string()),
        )
}

fn non_empty(value: String, fallback: impl FnOnce() -> String) -> String {
    if value.is_empty() { fallback() } else { value }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LocalOrcInput, OrcOpenPolicy, stage_orc_open};
    use prisena_capture::{CaptureLimits, CaptureRuntime};
    use prisena_model::quick_look::{
        QUICK_LOOK_FOLDED_MAX_CELLS, QUICK_LOOK_MAX_RIBBON_HEADS, QUICK_LOOK_MAX_RIBBON_MEMBERS,
        QuickLookCoverage, QuickLookProvenance, margin,
    };

    const FIXTURE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-data/paimon/orc_append/bucket-0/",
        "data-c6910f02-789c-4d3c-98c7-426799cf1fec-0.orc"
    );

    fn runtime() -> CaptureRuntime {
        CaptureRuntime::new(
            "orc-quick-look-test",
            CaptureLimits {
                retained_bytes: 64 * 1024 * 1024,
                accounted_high_water_bytes: 512 * 1024 * 1024,
                metadata_source_read_bytes: 64 * 1024 * 1024,
                witnessed_subjects: 8,
                provider_paths: 8,
                opaque_handles: 8,
                deadline_millis: 60_000,
                max_blocking_tasks: 4,
                max_open_subjects: 4,
            },
        )
        .expect("valid ORC Quick Look test runtime")
    }

    async fn fixture() -> OrcSubject {
        let file = tokio::fs::File::open(FIXTURE)
            .await
            .expect("the tracked ORC fixture should open");
        stage_orc_open(
            LocalOrcInput::new(file),
            "orc-quick-look-arena",
            OrcOpenPolicy::default(),
            &runtime(),
        )
        .await
        .expect("the tracked ORC fixture should stage")
        .subject
    }

    fn ask(subject: &OrcSubject, request: QuickLookSubject) -> QuickLookAccount {
        asked(subject, request, QuickLookDetail::Folded)
    }

    fn asked(
        subject: &OrcSubject,
        request: QuickLookSubject,
        detail: QuickLookDetail,
    ) -> QuickLookAccount {
        quick_look_account(
            subject,
            &QuickLookRequest {
                subject: request,
                detail,
            },
        )
        .expect("the account should project")
    }

    /// Every head weighs exactly the cells it stands for, so the two margins and
    /// the grid state one number for each reading rather than three.
    fn assert_margins_reconcile(account: &QuickLookAccount) {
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
                "column head {column} must weigh its own cells"
            );
        }
        let grid = margin(account.cells.iter().map(|cell| cell.load));
        assert_eq!(
            margin(account.rows.iter().map(|head| head.load)),
            grid,
            "the row margin must total the grid"
        );
        assert_eq!(
            margin(account.columns.iter().map(|head| head.load)),
            grid,
            "the column margin must total the grid"
        );
    }

    #[tokio::test]
    async fn a_target_account_crosses_stripes_with_the_schemas_columns() {
        let subject = fixture().await;
        let structure = subject.structure();
        let account = ask(&subject, QuickLookSubject::Target);

        assert_eq!(account.row_kind, QuickLookAxisKind::Stripe);
        assert_eq!(account.column_kind, QuickLookAxisKind::Column);
        assert!(account.rows_native && account.columns_native);
        assert_eq!(account.leaf_kind, QuickLookLeafKind::Stream);
        assert_eq!(account.record_word, QuickLookRecordWord::Rows);
        assert_eq!(account.provenance, QuickLookProvenance::AccountDerived);
        assert_eq!(account.detail, QuickLookDetail::Folded);

        assert_eq!(account.rows.len(), structure.stripes.len());
        assert_eq!(account.columns.len(), structure.schema.len());
        assert_eq!(account.rows[0].key, "stripe:0");
        assert_eq!(account.rows[0].label, "#0");
        assert_eq!(account.rows[0].short, "#0");
        assert_eq!(
            account.rows[0].identity,
            Some(QuickLookIdentity::OrcStripe { stripe: 0 })
        );
        assert!(
            account.columns.iter().all(|head| head.identity.is_none()),
            "one column id crossed with every stripe is not one node"
        );
        // The root type names no field, so its own id is the label it prints.
        assert_eq!(account.columns[0].label, "0");
        assert_eq!(
            account
                .columns
                .iter()
                .skip(1)
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            structure
                .schema
                .iter()
                .skip(1)
                .map(|node| node.field_name.as_deref().expect("a named leaf"))
                .collect::<Vec<_>>()
        );

        // Every cell is one column of one stripe, weighing exactly that
        // column's retained Streams in that stripe.
        for cell in &account.cells {
            let stripe = structure.stripes[cell.row].ordinal;
            let column_id = structure.schema[cell.column].column_id;
            let streams: Vec<&OrcStreamEvidence> = structure
                .streams
                .iter()
                .filter(|stream| stream.stripe_ordinal == stripe && stream.column_id == column_id)
                .collect();
            assert!(!streams.is_empty(), "no cell without a Stream");
            assert_eq!(
                cell.load.bytes,
                streams.iter().map(|stream| stream.length).sum::<u64>()
            );
            assert_eq!(cell.load.leaves, streams.len() as u64);
            assert_eq!(cell.load.records, None);
            assert_eq!(cell.load.delete_records, None);
            assert_eq!(
                cell.identity,
                Some(QuickLookIdentity::OrcColumn {
                    stripe,
                    column: column_id as usize
                })
            );
            assert!(cell.flags.is_empty());
        }

        // Coverage counts every retained Stream, and the grid weighs every
        // retained Stream byte.
        assert_eq!(
            account.coverage_leaves(),
            Some(structure.streams.len() as u64)
        );
        assert_eq!(
            account
                .cells
                .iter()
                .map(|cell| cell.load.bytes)
                .sum::<u64>(),
            structure
                .streams
                .iter()
                .map(|stream| stream.length)
                .sum::<u64>()
        );
        assert!(account.cells.len() <= QUICK_LOOK_FOLDED_MAX_CELLS);
        assert_margins_reconcile(&account);
        assert!(
            account.notes.iter().any(|note| note == NO_RECORD_COUNT),
            "{:?}",
            account.notes
        );
    }

    #[tokio::test]
    async fn a_stripe_account_crosses_its_columns_with_index_kinds_before_data_kinds() {
        let subject = fixture().await;
        let structure = subject.structure();
        let account = ask(&subject, QuickLookSubject::OrcStripe { stripe: 0 });

        assert_eq!(account.row_kind, QuickLookAxisKind::Column);
        assert_eq!(account.column_kind, QuickLookAxisKind::StreamKind);
        assert!(account.rows_native && account.columns_native);
        assert!(
            account.ribbon.is_none(),
            "a layer beneath the target inherits no lineage"
        );
        assert_eq!(
            account.rows.len(),
            structure
                .columns
                .iter()
                .filter(|column| column.stripe_ordinal == 0)
                .count()
        );
        assert_eq!(
            account.rows[0].identity,
            Some(QuickLookIdentity::OrcColumn {
                stripe: 0,
                column: 0
            })
        );

        // The kind axis is the file's own Stream kinds, verbatim, with every
        // index-section kind before every data-section kind.
        let sections: Vec<&str> = account
            .columns
            .iter()
            .map(|head| {
                structure
                    .streams
                    .iter()
                    .find(|stream| stream.kind == head.label)
                    .expect("every kind head is a retained Stream kind")
                    .section
            })
            .collect();
        let first_data = sections
            .iter()
            .position(|section| *section != INDEX_SECTION)
            .unwrap_or(sections.len());
        assert!(
            sections[..first_data]
                .iter()
                .all(|section| *section == INDEX_SECTION)
                && sections[first_data..]
                    .iter()
                    .all(|section| *section != INDEX_SECTION),
            "index kinds come first: {sections:?}"
        );
        assert_eq!(
            account.columns[0].key,
            format!("streamKind:{}", account.columns[0].label)
        );
        assert!(account.columns.iter().all(|head| head.identity.is_none()));

        // Every cell is one Stream, addressed by the ordinal the Stream route
        // already carries.
        let owned: Vec<&OrcStreamEvidence> = structure
            .streams
            .iter()
            .filter(|stream| stream.stripe_ordinal == 0)
            .collect();
        assert_eq!(account.cells.len(), owned.len());
        assert_eq!(account.coverage_leaves(), Some(owned.len() as u64));
        for cell in &account.cells {
            let Some(QuickLookIdentity::OrcStream { stripe, stream }) = cell.identity else {
                panic!("every Stream cell carries a Stream identity");
            };
            let evidence = owned
                .iter()
                .find(|item| item.stream_ordinal == stream)
                .expect("the identity should address a retained Stream");
            assert_eq!(stripe, 0);
            assert_eq!(cell.load.bytes, evidence.length);
            assert_eq!(cell.load.leaves, 1);
            assert_eq!(cell.load.records, None);
            assert_eq!(account.columns[cell.column].label, evidence.kind);
            assert_eq!(
                account.rows[cell.row].label,
                column_label(structure, evidence.column_id)
            );
        }

        // A crossing a column never wrote draws no cell at all: the root type
        // holds only its index Stream, so its data-kind crossings are absent
        // rather than zero.
        assert!(
            account.rows.len() * account.columns.len() > account.cells.len(),
            "this fixture has a column that wrote no Stream of some kind"
        );
        let root = account
            .rows
            .iter()
            .position(|head| {
                head.identity
                    == Some(QuickLookIdentity::OrcColumn {
                        stripe: 0,
                        column: 0,
                    })
            })
            .expect("the root type is a row of its stripe");
        assert_eq!(
            account.cells.iter().filter(|cell| cell.row == root).count(),
            1,
            "the root type wrote exactly its index Stream"
        );
        assert_margins_reconcile(&account);
    }

    #[tokio::test]
    async fn a_column_account_is_one_row_of_its_own_stream_kinds() {
        let subject = fixture().await;
        let structure = subject.structure();
        let stripe = 0;
        let column = structure
            .streams
            .iter()
            .find(|stream| stream.stripe_ordinal == stripe && stream.column_id > 0)
            .expect("the fixture writes Streams for a named column")
            .column_id;
        let account = ask(
            &subject,
            QuickLookSubject::OrcColumn {
                stripe,
                column: column as usize,
            },
        );

        assert_eq!(account.rows.len(), 1);
        assert_eq!(
            account.rows[0].identity,
            Some(QuickLookIdentity::OrcColumn {
                stripe,
                column: column as usize
            })
        );
        assert!(account.cells.iter().all(|cell| cell.row == 0));
        assert!(account.ribbon.is_none());

        // The kind axis is this column's own Streams, so the picture draws no
        // kind the subject in front of the reader never wrote.
        let owned: Vec<&OrcStreamEvidence> = structure
            .streams
            .iter()
            .filter(|stream| stream.stripe_ordinal == stripe && stream.column_id == column)
            .collect();
        assert_eq!(account.cells.len(), owned.len());
        assert_eq!(account.columns.len(), stream_kinds(&owned).len());
        assert_eq!(
            account.rows[0].load.leaves,
            owned.len() as u64,
            "the row weighs exactly the Streams this column wrote"
        );
        assert_margins_reconcile(&account);

        // Every subject beneath the target reconciles, on every column of the
        // stripe.
        for declared in structure
            .columns
            .iter()
            .filter(|item| item.stripe_ordinal == stripe)
        {
            assert_margins_reconcile(&ask(
                &subject,
                QuickLookSubject::OrcColumn {
                    stripe,
                    column: declared.column_id as usize,
                },
            ));
        }
    }

    /// One column that wrote two Streams of one kind in one stripe sums them,
    /// opens neither, and says so.
    #[test]
    fn two_streams_of_one_kind_at_one_crossing_sum_and_open_nothing() {
        let kinds = |section: &'static str, kind: &str| OrcStreamEvidence {
            stream_reference: format!("test:{kind}"),
            stripe_ordinal: 0,
            stream_ordinal: 0,
            column_id: 1,
            kind: kind.to_string(),
            offset: 0,
            length: 8,
            section,
            retained_entry_count: None,
        };
        let first = OrcStreamEvidence {
            stream_ordinal: 0,
            ..kinds("data", "DATA")
        };
        let second = OrcStreamEvidence {
            stream_ordinal: 1,
            length: 16,
            ..kinds("data", "DATA")
        };
        let mut notes = NoteBook::default();
        let account = Projection {
            subject: QuickLookSubject::OrcStripe { stripe: 0 },
            row_kind: QuickLookAxisKind::Column,
            column_kind: QuickLookAxisKind::StreamKind,
            rows_native: true,
            columns_native: true,
            leaf_kind: QuickLookLeafKind::Stream,
            record_word: QuickLookRecordWord::Rows,
            row_noun: "Columns",
            column_noun: "Stream kinds",
            rows: vec![AxisHead {
                key: "column:1".to_string(),
                label: "value".to_string(),
                short: "value".to_string(),
                identity: Some(QuickLookIdentity::OrcColumn {
                    stripe: 0,
                    column: 1,
                }),
            }],
            columns: vec![AxisHead {
                key: "streamKind:DATA".to_string(),
                label: "DATA".to_string(),
                short: "DATA".to_string(),
                identity: None,
            }],
            cells: [&first, &second]
                .into_iter()
                .map(|stream| SourceCell {
                    row: 0,
                    column: 0,
                    load: QuickLookLoad {
                        bytes: stream.length,
                        records: None,
                        delete_records: None,
                        leaves: 1,
                    },
                    identity: Some(QuickLookIdentity::OrcStream {
                        stripe: 0,
                        stream: stream.stream_ordinal,
                    }),
                    flags: Vec::new(),
                    nested: None,
                })
                .collect(),
            ribbon: None,
        }
        // Proven in the `all` state, where nothing folds: a slot that receives
        // two source cells at one crossing drops its identity because the
        // crossing is crowded, not because a range stands over it.
        .finish(QuickLookDetail::All, {
            notes.state(
                "1 Streams share a column and kind with another Stream of this Stripe; those cells sum their Streams and open none of them"
                    .to_string(),
            );
            notes
        })
        .expect("a crowded crossing still projects");

        assert_eq!(account.cells.len(), 1);
        assert_eq!(account.cells[0].load.bytes, 24);
        assert_eq!(account.cells[0].load.leaves, 2);
        assert!(
            account.cells[0].identity.is_none(),
            "two Streams at one crossing are a reading of two, not one address"
        );
        assert!(
            account
                .notes
                .iter()
                .any(|note| note.contains("sum their Streams")),
            "{:?}",
            account.notes
        );

        // The kind axis puts an index kind before a data kind whatever order the
        // Streams were written in.
        let row_index = kinds(INDEX_SECTION, "ROW_INDEX");
        assert_eq!(
            stream_kinds(&[&first, &row_index]),
            vec!["ROW_INDEX", "DATA"]
        );
    }

    #[tokio::test]
    async fn a_target_account_carries_the_files_own_metadata_lineage() {
        let subject = fixture().await;
        let structure = subject.structure();
        let extents = subject.metadata_extents();
        let account = ask(&subject, QuickLookSubject::Target);
        let ribbon = account.ribbon.expect("a target carries its own lineage");

        assert!(ribbon.len() <= QUICK_LOOK_MAX_RIBBON_HEADS);
        assert_eq!(ribbon[0].kind, QuickLookRibbonHeadKind::Postscript);
        assert_eq!(ribbon[0].bytes, extents.postscript_bytes);
        assert!(ribbon[0].bytes > 0);
        assert_eq!(
            ribbon[0].lead.as_deref(),
            Some(postscript_lead(subject.overview()).as_str())
        );
        assert!(ribbon[0].chain && ribbon[0].members.is_empty());

        assert_eq!(ribbon[1].kind, QuickLookRibbonHeadKind::FileFooter);
        assert_eq!(ribbon[1].bytes, extents.footer_bytes);
        assert_eq!(
            ribbon[1].lead.as_deref(),
            Some(format!("{} stripes", structure.stripes.len()).as_str())
        );
        assert!(ribbon[1].chain);

        let statistics = ribbon
            .iter()
            .find(|head| head.kind == QuickLookRibbonHeadKind::StripeStatistics);
        assert_eq!(
            statistics.is_some(),
            extents.metadata_bytes > 0,
            "a stripe-statistics head exists exactly when the writer wrote the section"
        );
        if let Some(head) = statistics {
            assert_eq!(head.bytes, extents.metadata_bytes);
        }

        let footers = ribbon
            .iter()
            .find(|head| head.kind == QuickLookRibbonHeadKind::StripeFooters)
            .expect("a file with stripes carries their footers");
        assert!(!footers.chain, "a head with members is not a chain link");
        assert_eq!(
            footers.bytes,
            structure
                .stripes
                .iter()
                .map(|stripe| stripe.footer_bytes)
                .sum::<u64>()
        );
        assert!(footers.members.len() <= QUICK_LOOK_MAX_RIBBON_MEMBERS);
        assert_eq!(footers.members.len(), structure.stripes.len());
        assert_eq!(footers.members[0].label, "#0");
        assert_eq!(
            footers.members[0].lead,
            format!("{} streams", structure.stripes[0].stream_count)
        );
        assert_eq!(footers.members[0].bytes, structure.stripes[0].footer_bytes);
        assert!(footers.members[0].identity.is_none());

        // A layer beneath the target inherits nothing.
        assert!(
            ask(&subject, QuickLookSubject::OrcStripe { stripe: 0 })
                .ribbon
                .is_none()
        );
    }

    #[tokio::test]
    async fn a_subject_outside_the_retained_structure_is_rejected_rather_than_drawn() {
        let subject = fixture().await;
        let structure = subject.structure();

        let error = quick_look_account(
            &subject,
            &QuickLookRequest {
                subject: QuickLookSubject::OrcStripe {
                    stripe: structure.stripes.len(),
                },
                detail: QuickLookDetail::Folded,
            },
        )
        .expect_err("a Stripe beyond the Structure has no picture");
        assert!(error.contains("does not exist"), "{error}");

        let error = quick_look_account(
            &subject,
            &QuickLookRequest {
                subject: QuickLookSubject::OrcColumn {
                    stripe: 0,
                    column: 4_096,
                },
                detail: QuickLookDetail::All,
            },
        )
        .expect_err("a column this stripe never declared has no picture");
        assert!(error.contains("does not exist"), "{error}");

        for foreign in [
            QuickLookSubject::ParquetRowGroup { row_group: 0 },
            QuickLookSubject::PaimonPartition {
                partition_reference: "paimon-partition-1".to_string(),
            },
        ] {
            let error = quick_look_account(
                &subject,
                &QuickLookRequest {
                    subject: foreign,
                    detail: QuickLookDetail::Folded,
                },
            )
            .expect_err("a subject of another format is rejected, not answered");
            assert!(error.contains("ORC file"), "{error}");
        }
    }

    /// The `all` state elides nothing. No tracked ORC fixture writes more than
    /// 24 stripes or 48 Stream kinds, so the folded picture already draws every
    /// member; what this proves is that asking for all of it changes the state
    /// the account echoes and nothing else it publishes.
    #[tokio::test]
    async fn the_all_state_draws_the_same_inventory_with_nothing_elided() {
        let subject = fixture().await;
        let structure = subject.structure();
        let folded = ask(&subject, QuickLookSubject::Target);
        let all = asked(&subject, QuickLookSubject::Target, QuickLookDetail::All);

        assert_eq!(folded.detail, QuickLookDetail::Folded);
        assert_eq!(all.detail, QuickLookDetail::All);
        assert_eq!(all.rows.len(), structure.stripes.len());
        assert_eq!(all.columns.len(), structure.schema.len());
        assert!(all.rows.iter().all(|head| head.folded.is_none()));
        assert!(all.columns.iter().all(|head| head.folded.is_none()));
        assert_eq!(all.cells.len(), folded.cells.len());
        assert_eq!(all.coverage_leaves(), folded.coverage_leaves());
        assert!(all.ribbon.is_some(), "both states are the same subject");
        assert_margins_reconcile(&all);
        assert_eq!(
            margin(all.rows.iter().map(|head| head.load)),
            margin(folded.rows.iter().map(|head| head.load))
        );

        // A layer beneath the target answers both states just as well.
        let stripe = asked(
            &subject,
            QuickLookSubject::OrcStripe { stripe: 0 },
            QuickLookDetail::All,
        );
        assert_eq!(stripe.detail, QuickLookDetail::All);
        assert!(stripe.rows.iter().all(|head| head.folded.is_none()));
        assert_margins_reconcile(&stripe);
    }

    /// A footer that declared no type has no column axis, so the account states
    /// that rather than drawing a grid with one dimension.
    #[test]
    fn a_structure_with_no_schema_type_states_that_it_has_no_column_axis() {
        let structure = OrcStructure {
            overview: crate::OrcOverview {
                source_bytes: 0,
                rows: 0,
                compression: "NONE".to_string(),
                compression_block_size: 0,
                type_count: 0,
                stripe_count: 0,
                stream_count: 0,
                row_index_streams: 0,
                bloom_streams: 0,
                statistic_records: 0,
                row_index_coverage_records: 0,
                bloom_coverage_records: 0,
                normalized_records: 0,
                user_metadata_entries: 0,
                owned_string_bytes: 0,
                format_version: Vec::new(),
            },
            schema: Vec::new(),
            stripes: Vec::new(),
            columns: Vec::new(),
            streams: Vec::new(),
        };
        let reason = schema_refusal(&structure).expect("no type is no column axis");
        assert!(reason.contains("no column axis"), "{reason}");

        let mut node = structure;
        node.schema.push(crate::OrcSchemaNode {
            column_id: 0,
            field_name: None,
            kind: "STRUCT".to_string(),
            type_family: prisena_model::DataTypeFamily::Nested,
            children: Vec::new(),
            maximum_length: None,
            precision: None,
            scale: None,
        });
        assert!(
            schema_refusal(&node).is_none(),
            "a retained schema is a column axis, even for a file with no stripe"
        );
        assert_eq!(column_label(&node, 0), "0");
        assert_eq!(column_label(&node, 9), "9");
    }

    #[tokio::test]
    async fn the_account_serializes_as_the_frontend_contract() {
        let subject = fixture().await;
        let account = ask(&subject, QuickLookSubject::Target);
        let json = serde_json::to_value(&account).expect("an account should serialize");

        assert_eq!(json["subject"]["kind"], "target");
        assert_eq!(json["rowKind"], "stripe");
        assert_eq!(json["columnKind"], "column");
        assert_eq!(json["rowsNative"], true);
        assert_eq!(json["columnsNative"], true);
        assert_eq!(json["leafKind"], "stream");
        assert_eq!(json["recordWord"], "rows");
        assert_eq!(json["provenance"], "accountDerived");
        assert_eq!(json["coverage"]["kind"], "complete");
        assert_eq!(json["detail"], "folded");
        assert!(json.get("range").is_none());
        assert!(json["notes"].is_array());
        assert!(json.get("row_kind").is_none());
        assert!(json.get("record_word").is_none());

        let row = &json["rows"][0];
        assert_eq!(row["identity"]["kind"], "orcStripe");
        assert_eq!(row["identity"]["stripe"], 0);
        assert!(row["folded"].is_null());
        assert!(row["load"]["records"].is_null());
        assert!(row["load"]["deleteRecords"].is_null());
        assert!(row["load"]["leaves"].is_number());
        assert!(row["load"].get("delete_records").is_none());

        let cell = &json["cells"][0];
        assert_eq!(cell["identity"]["kind"], "orcColumn");
        assert!(cell["identity"]["stripe"].is_number());
        assert!(cell["identity"]["column"].is_number());
        assert!(cell["flags"].as_array().expect("flags").is_empty());

        let ribbon = &json["ribbon"][0];
        assert_eq!(ribbon["kind"], "postscript");
        assert_eq!(ribbon["chain"], true);
        assert!(
            json["ribbon"]
                .as_array()
                .expect("a ribbon is a list")
                .iter()
                .any(|head| head["kind"] == "stripeFooters")
        );

        // A layer beneath the target echoes its own subject and carries no
        // lineage, which is what the strict decoder checks first.
        let stripe = serde_json::to_value(ask(&subject, QuickLookSubject::OrcStripe { stripe: 0 }))
            .expect("a stripe account should serialize");
        assert_eq!(stripe["subject"]["kind"], "orcStripe");
        assert_eq!(stripe["subject"]["stripe"], 0);
        assert_eq!(stripe["columnKind"], "streamKind");
        assert!(stripe["ribbon"].is_null());
        assert_eq!(stripe["cells"][0]["identity"]["kind"], "orcStream");

        let column = serde_json::to_value(ask(
            &subject,
            QuickLookSubject::OrcColumn {
                stripe: 0,
                column: 1,
            },
        ))
        .expect("a column account should serialize");
        assert_eq!(column["subject"]["kind"], "orcColumn");
        assert_eq!(column["subject"]["column"], 1);
        assert_eq!(column["rows"].as_array().expect("one row").len(), 1);
        assert_eq!(column["rows"][0]["identity"]["kind"], "orcColumn");
    }

    /// The folded picture is `complete` for every retained ORC Session, because
    /// Open rejects a population past its budget instead of publishing a prefix
    /// and a folded axis of any length is drawn rather than refused.
    #[tokio::test]
    async fn an_orc_open_that_published_at_all_retains_its_whole_inventory() {
        let subject = fixture().await;
        for request in [
            QuickLookSubject::Target,
            QuickLookSubject::OrcStripe { stripe: 0 },
            QuickLookSubject::OrcColumn {
                stripe: 0,
                column: 1,
            },
        ] {
            assert!(matches!(
                ask(&subject, request).coverage,
                QuickLookCoverage::Complete { .. }
            ));
        }

        let file = tokio::fs::File::open(FIXTURE)
            .await
            .expect("the tracked ORC fixture should open");
        let staged = stage_orc_open(
            LocalOrcInput::new(file),
            "orc-quick-look-narrow",
            OrcOpenPolicy {
                // One fewer type than the fixture declares: the budget is valid
                // and the file simply exceeds it.
                max_types: 1,
                ..OrcOpenPolicy::default()
            },
            &runtime(),
        )
        .await;
        let Err(error) = staged else {
            panic!("a type budget below the file's own count rejects Open rather than capping it");
        };
        assert!(error.contains("exceeds Open policy"), "{error}");
    }
}
