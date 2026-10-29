//! Projection of existing C-owned MOR candidate observations/associations only.
//! No I/O, log parser, JSON DOM, P/W, row/schema constructor or source authority.
//! Caller prepays working_quote from original Open C through shared encoding.
use super::*;
use crate::{
    cow_capture::{
        self, PhysicalEvidence,
        mor::{self, FrozenMorCandidate},
    },
    timeline_capture::{self, ActiveTimeline},
};
use prisena_format_worker_runtime::{LocalSourceEntryKind, LocalSourceWitness};
use prisena_hudi::commit::mor::WrittenMemberKind;
use prisena_model::document::{MAX_DOCUMENT_PAGES, MAX_OUTLINE_NODES};
use prisena_plugin_sdk::local_table::TableMemberId;
use std::{alloc::Layout, ops::Range};

const WINDOW: usize = 16;
/// The rows of one association window, as a page that links into the
/// associations names its window.
pub(crate) const ASSOCIATION_WINDOW: usize = WINDOW;
/// The widest catalog's columns: the associations' eight.
const COLUMNS: usize = 8;
const PAGE_BLOCKS: usize = 4 + WINDOW;
const PATH_BYTES: usize = 4096;
const WORK: usize = 4 * 1024 * 1024;
const DIGITS: usize = usize::MAX.ilog10() as usize + 1;
const KIND: &str = "Captured MOR candidate evidence";
const SCOPE: &str = "Observed native member paths/kinds/lengths and Required-held candidate associations only. Parent/filename text is not a typed partition. No merged snapshot, physical schema, row count or captured log-block/content fact is supplied. A log row's metadata link names its associated BASE write declaration, not a log-write origin.";
const HELD_FACT: &str = "Required-held candidate member; content not captured by Open";
const NOT_HELD: &str =
    "no retained candidate-member association; other captured metadata roles are separate";
const ROOT_PARENT: &str = "table-root member; no relative parent component";
const ORIGINAL_PATH: &str =
    "original observed relative-path UTF-8 bytes are in this page's labelled hex Code";
const HEX_TITLE: &str = "Observed relative path UTF-8 bytes (hex) · inventory ordinal ";
const NO_FOOTER: &str = "a log file has no Parquet footer";
const SIZE_NOTE: usize =
    "Observed native length ".len() + 20 + " bytes is outside exact numeric display range".len();

fn limit(s: &'static str) -> AdapterFailure {
    AdapterFailure::new("hudiDocumentLimit", s)
}
fn mismatch(s: &'static str) -> AdapterFailure {
    AdapterFailure::new("hudiDocumentEvidenceMismatch", s)
}
fn add(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_add(b)
        .ok_or_else(|| limit("mor-catalog-arithmetic"))
}
fn mul(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_mul(b)
        .ok_or_else(|| limit("mor-catalog-arithmetic"))
}
fn slots<T>(n: usize) -> Result<usize, AdapterFailure> {
    Layout::array::<T>(n)
        .map(|l| l.size())
        .map_err(|_| limit("mor-catalog-layout"))
}
fn reserve<T>(n: usize) -> Result<Vec<T>, AdapterFailure> {
    let mut out = Vec::new();
    out.try_reserve_exact(n)
        .map_err(|_| limit("mor-catalog-allocation"))?;
    if out.capacity() != n {
        return Err(limit("mor-catalog-capacity"));
    }
    Ok(out)
}
fn pages(n: usize) -> usize {
    n.div_ceil(WINDOW).max(1)
}
#[derive(Clone, Copy)]
enum Catalog {
    Inventory,
    Associations,
}
/// The id prefixes of the catalogs' windows, which the Outline nests.
pub(super) const CATALOG_PREFIXES: [&str; 2] = ["mor-observed", "mor-associated"];
impl Catalog {
    fn prefix(self) -> &'static str {
        match self {
            Self::Inventory => "mor-observed",
            Self::Associations => "mor-associated",
        }
    }
    fn kind(self) -> &'static str {
        match self {
            Self::Inventory => "Observed members",
            Self::Associations => "Base and log associations",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Inventory => "Observed MOR candidate member inventory",
            Self::Associations => "Required-held MOR base/log associations",
        }
    }
    fn definitions(self) -> &'static [(&'static str, &'static str, ValueKind)] {
        match self {
            Self::Inventory => &INVENTORY_COLUMNS,
            Self::Associations => &ASSOCIATION_COLUMNS,
        }
    }
    fn columns(self) -> Result<Vec<TableColumn>, AdapterFailure> {
        let mut out = reserve(self.definitions().len())?;
        for &(id, label, kind) in self.definitions() {
            out.push(column(id, label, kind));
        }
        Ok(out)
    }
}
const INVENTORY_COLUMNS: [(&str, &str, ValueKind); 7] = [
    ("ordinal", "Inventory ordinal", ValueKind::Number),
    ("path", "Observed relative path", ValueKind::Text),
    ("parent", "Observed relative parent", ValueKind::Text),
    ("filename", "Observed filename", ValueKind::Text),
    ("kind", "Observed native kind", ValueKind::Text),
    ("bytes", "Observed native file bytes", ValueKind::Bytes),
    (
        "held",
        "Required-held candidate association",
        ValueKind::Link,
    ),
];
const ASSOCIATION_COLUMNS: [(&str, &str, ValueKind); COLUMNS] = [
    ("ordinal", "Held candidate ordinal", ValueKind::Number),
    ("role", "Captured candidate role", ValueKind::Text),
    ("member", "Observed member", ValueKind::Link),
    ("base", "Associated observed base", ValueKind::Link),
    ("required", "Required-held association", ValueKind::Text),
    ("bytes", "Observed native file bytes", ValueKind::Bytes),
    ("origin", "Associated BASE declaration", ValueKind::Link),
    ("footer", "Footer", ValueKind::Link),
];
/// Ordinary source locators, not opaque SDK IDs or an authority/payment token.
struct Origin {
    base: usize,
    raw_ordinal: usize,
    stat: Range<usize>,
    captured_bytes: usize,
}
struct Held {
    physical: usize,
    base: usize,
    kind: WrittenMemberKind,
    observed: LocalSourceWitness,
}
struct Projection {
    origins: Vec<Origin>,
    held: Vec<Held>,
}
struct Model<'a> {
    latest: &'a str,
    /// The Open's Revision, which a base file's footer link echoes.
    revision: &'a str,
    physical: &'a [PhysicalEvidence],
    origins: &'a [Origin],
    held: &'a [Held],
}

/// Additional original-C requested-Layout contribution ONLY. Existing capture,
/// callback/error owners and ONE shared document_encoding quote stay separate.
/// No COW component is subtracted or treated as free credit.
pub(crate) fn working_quote() -> Result<u64, AdapterFailure> {
    let page_count = add(pages(cow_capture::MAX_PHYSICAL), pages(mor::MAX_HELD))?;
    let rows = add(cow_capture::MAX_PHYSICAL, mor::MAX_HELD)?;
    let bridge = add(
        slots::<Origin>(mor::MAX_GROUPS)?,
        slots::<Held>(mor::MAX_HELD)?,
    )?;
    let model_rows = add(
        slots::<Vec<Value>>(rows)?,
        slots::<Value>(mul(rows, COLUMNS)?)?,
    )?;
    let model_pages = mul(
        page_count,
        size_of::<Page>()
            + size_of::<OutlineNode>()
            + PAGE_BLOCKS * size_of::<Block>()
            + COLUMNS * size_of::<TableColumn>()
            + 6 * size_of::<KeyValueRow>()
            + size_of::<Breadcrumb>(),
    )?;
    // Full path plus parent+filename total at most2*original bytes. Original hex
    // for nonrepresentable paths adds at most2*original bytes, in <=16KiB Code.
    let path_text = mul(4, cow_capture::MAX_PATH_BYTES)?;
    let route = (Catalog::Inventory
        .prefix()
        .len()
        .max(Catalog::Associations.prefix().len())
        + 1
        + DIGITS)
        .max("timeline-raw-".len() + 2 * DIGITS + 1);
    let label = "Associated BASE declaration · bytes –".len() + 2 * DIGITS;
    let link_text = mul(2, add(route, label)?)?;
    let inventory_fixed = mul(
        cow_capture::MAX_PHYSICAL,
        NOT_HELD.len()
            + ROOT_PARENT.len()
            + 3 * ORIGINAL_PATH.len()
            + SIZE_NOTE
            + HEX_TITLE.len()
            + DIGITS
            + "DirectoryFile".len()
            + link_text,
    )?;
    let held_fixed = mul(
        mor::MAX_HELD,
        HELD_FACT.len() + SIZE_NOTE + "BaseLog".len() + 3 * link_text,
    )?;
    // A base file's footer link, or a log file's absent reason, made once.
    let footers = mul(
        mor::MAX_HELD,
        crate::footer::link_bytes().max(NO_FOOTER.len()),
    )?;
    // Page ids/titles are copied into Page/Breadcrumb/Outline and navigation.
    // The fixed allowance states each bounded family, not an unbounded cell cap.
    let column_text = [Catalog::Inventory, Catalog::Associations]
        .into_iter()
        .map(|c| {
            c.definitions()
                .iter()
                .map(|(id, label, _)| id.len() + label.len())
                .sum::<usize>()
        })
        .max()
        .unwrap_or(0);
    let page_fixed = mul(
        page_count,
        6 * (Catalog::Associations
            .title()
            .len()
            .max(Catalog::Inventory.title().len())
            + 2 * DIGITS
            + 8)
            + 8 * (64 + DIGITS)
            + column_text
            + SCOPE.len()
            + KIND.len()
            + 256,
    )?;
    let append = add(
        slots::<Page>(2 * MAX_DOCUMENT_PAGES)?,
        add(
            slots::<OutlineNode>(2 * MAX_OUTLINE_NODES)?,
            slots::<Block>(2 * MAX_PAGE_BLOCKS)?,
        )?,
    )?;
    // Pinned1.98.1 alloc BTree nodes:11 key/value slots+12 edges+parent/u16s,
    // each field rounded separately to pointer alignment, independent of order.
    // New table column/page/outline sets get <=one node per added key plus roots.
    let a = std::mem::align_of::<usize>();
    let align = |n: usize| n.div_ceil(a) * a;
    let node = align(size_of::<usize>())
        + 2 * align(size_of::<u16>())
        + 11 * (align(size_of::<String>()) + align(size_of::<usize>()))
        + 12 * align(size_of::<usize>());
    let validator = add(
        mul(page_count * (COLUMNS + 3), node + 64 + DIGITS)?,
        slots::<usize>(6 * WINDOW * COLUMNS)?,
    )?;
    // Each associated declaration, marked in its instant's windows (D25).
    let marks = super::timeline::payload_marks_quote(mor::MAX_GROUPS, MARK_LABEL_BYTES)
        .ok_or_else(|| limit("mor-catalog-arithmetic"))?;
    let total = [
        bridge,
        model_rows,
        model_pages,
        path_text,
        inventory_fixed,
        held_fixed,
        footers,
        page_fixed,
        append,
        validator,
        marks,
    ]
    .into_iter()
    .try_fold(0, add)?;
    u64::try_from(total).map_err(|_| limit("mor-catalog-arithmetic"))
}

/// A token mark's label at most: the declaration's name and its ordinal.
const MARK_LABEL_BYTES: usize = 64;
struct Meter<C> {
    used: usize,
    check: C,
}
impl<C: FnMut() -> Result<(), AdapterFailure>> Meter<C> {
    fn step(&mut self, n: usize) -> Result<(), AdapterFailure> {
        self.used = add(self.used, n)?;
        if self.used > WORK {
            return Err(limit("mor-catalog-work"));
        }
        let mut left = n.max(1);
        while left != 0 {
            (self.check)()?;
            left -= left.min(1024);
        }
        Ok(())
    }
}
fn raw_id(origin: &Origin) -> String {
    format!(
        "timeline-raw-{}-{}",
        origin.raw_ordinal,
        origin.stat.start / RAW_WINDOW * RAW_WINDOW
    )
}
fn catalog_id(catalog: Catalog, n: usize) -> String {
    format!("{}-{}", catalog.prefix(), n / WINDOW * WINDOW)
}
fn member_link(catalog: Catalog, n: usize, label: &str) -> Value {
    link(catalog_id(catalog, n), format!("{label} #{n}"))
}
fn origin_link(origin: &Origin) -> Value {
    link(
        raw_id(origin),
        format!(
            "Associated BASE declaration · bytes {}–{}",
            origin.stat.start, origin.stat.end
        ),
    )
}
fn shape(
    document: &InspectionDocumentV1,
    physical: usize,
    held: usize,
) -> Result<usize, AdapterFailure> {
    if physical > cow_capture::MAX_PHYSICAL || held > mor::MAX_HELD {
        return Err(limit("mor-catalog-count"));
    }
    let n = add(pages(physical), pages(held))?;
    if add(document.pages.len(), n)? > MAX_DOCUMENT_PAGES
        || add(document.outline.len(), n)? > MAX_OUTLINE_NODES
    {
        return Err(limit("mor-catalog-document-shape"));
    }
    if document
        .pages
        .first()
        .is_none_or(|p| p.blocks.len() >= MAX_PAGE_BLOCKS)
    {
        return Err(limit("mor-catalog-overview-blocks"));
    }
    Ok(n)
}
fn original_page<C: FnMut() -> Result<(), AdapterFailure>>(
    document: &InspectionDocumentV1,
    origin: &Origin,
    meter: &mut Meter<C>,
) -> Result<(), AdapterFailure> {
    if origin.stat.start >= origin.stat.end
        || origin.stat.end > origin.captured_bytes
        || origin.captured_bytes > timeline_capture::MAX_PAYLOAD_BYTES
    {
        return Err(mismatch("mor-origin-span"));
    }
    let target = raw_id(origin);
    let mut found = 0;
    for p in &document.pages {
        meter.step(target.len() + p.id.len() + 1)?;
        if p.id == target {
            found += 1;
        }
    }
    if found != 1 {
        return Err(mismatch("mor-origin-original-page"));
    }
    Ok(())
}
/// `matches` is ONLY actual TableMemberId equality in production; tests pass an
/// ordinary ordinal predicate to exercise the same finite locator validation.
/// The returned locator itself has no SDK/source/payment authority.
fn source_origin<C: FnMut() -> Result<(), AdapterFailure>>(
    document: &InspectionDocumentV1,
    timeline: &ActiveTimeline,
    base: usize,
    stat: Range<usize>,
    bytes: usize,
    mut matches: impl FnMut(usize) -> bool,
    meter: &mut Meter<C>,
) -> Result<Origin, AdapterFailure> {
    let mut chosen = None;
    if timeline.entries.len() > timeline_capture::MAX_ENTRIES {
        return Err(limit("mor-origin-count"));
    }
    for (n, entry) in timeline.entries.iter().enumerate() {
        meter.step(1)?;
        if matches(n) {
            if chosen.is_some() {
                return Err(mismatch("mor-origin-ambiguous-member"));
            }
            if !entry.canonical || !entry.completed || entry.kind != LocalSourceEntryKind::File {
                return Err(mismatch("mor-origin-completed-canonical-member"));
            }
            chosen = Some(entry.ordinal);
        }
    }
    let out = Origin {
        base,
        raw_ordinal: chosen.ok_or_else(|| mismatch("mor-origin-unknown-member"))?,
        stat,
        captured_bytes: bytes,
    };
    original_page(document, &out, meter)?;
    Ok(out)
}
fn project<'a, C: FnMut() -> Result<(), AdapterFailure>>(
    document: &InspectionDocumentV1,
    candidate: &FrozenMorCandidate,
    timeline: &ActiveTimeline,
    mut metadata: impl FnMut(TableMemberId) -> Result<&'a [u8], AdapterFailure>,
    meter: &mut Meter<C>,
) -> Result<Projection, AdapterFailure> {
    if candidate.origins.len() > mor::MAX_GROUPS
        || candidate.held.len() > mor::MAX_HELD
        || candidate.physical.len() > cow_capture::MAX_PHYSICAL
    {
        return Err(limit("mor-catalog-count"));
    }
    let mut origins = reserve(candidate.origins.len())?;
    let mut held = reserve(candidate.held.len())?;
    for source in &candidate.origins {
        meter.step(1)?;
        let bytes = metadata(source.metadata_member)?;
        origins.push(source_origin(
            document,
            timeline,
            source.physical_ordinal,
            source.stat_source.clone(),
            bytes.len(),
            |n| timeline.entries[n].payload == Some(source.metadata_member),
            meter,
        )?);
    }
    for (n, h) in candidate.held.iter().enumerate() {
        for old in &candidate.held[..n] {
            meter.step(1)?;
            if old.member == h.member {
                return Err(mismatch("mor-held-opaque-alias"));
            }
        }
        held.push(Held {
            physical: h.physical_ordinal,
            base: h.base_physical_ordinal,
            kind: h.kind,
            observed: h.observed,
        });
    }
    Ok(Projection { origins, held })
}
fn validate<C: FnMut() -> Result<(), AdapterFailure>>(
    document: &InspectionDocumentV1,
    model: &Model<'_>,
    meter: &mut Meter<C>,
) -> Result<(), AdapterFailure> {
    shape(document, model.physical.len(), model.held.len())?;
    if model.origins.len() > mor::MAX_GROUPS {
        return Err(limit("mor-origin-count"));
    }
    if model.latest.is_empty()
        || model.latest.len() > 32
        || !model.latest.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(mismatch("mor-candidate-completed-identifier"));
    }
    let mut total = 0;
    for p in model.physical {
        meter.step(p.relative.len() + 1)?;
        total = add(total, p.relative.len())?;
        if p.relative.is_empty()
            || p.relative.len() > PATH_BYTES
            || total > cow_capture::MAX_PATH_BYTES
        {
            return Err(limit("mor-observed-paths"));
        }
    }
    for (n, o) in model.origins.iter().enumerate() {
        meter.step(1)?;
        let p = model
            .physical
            .get(o.base)
            .ok_or_else(|| mismatch("mor-origin-base-index"))?;
        if p.kind != LocalSourceEntryKind::File {
            return Err(mismatch("mor-origin-base-kind"));
        }
        for old in &model.origins[..n] {
            meter.step(1)?;
            if old.base == o.base {
                return Err(mismatch("mor-origin-duplicate-base"));
            }
        }
        original_page(document, o, meter)?;
        let mut bases = 0;
        for h in model.held {
            meter.step(1)?;
            if h.physical == o.base && h.base == o.base && h.kind == WrittenMemberKind::Base {
                bases += 1;
            }
        }
        if bases != 1 {
            return Err(mismatch("mor-origin-required-base-association"));
        }
    }
    let mut logs = 0;
    for (n, h) in model.held.iter().enumerate() {
        meter.step(1)?;
        let p = model
            .physical
            .get(h.physical)
            .ok_or_else(|| mismatch("mor-held-physical-index"))?;
        if p.kind != LocalSourceEntryKind::File || p.witness != h.observed {
            return Err(mismatch("mor-held-observed-witness"));
        }
        if h.kind == WrittenMemberKind::Base && h.physical != h.base
            || h.kind == WrittenMemberKind::Log && h.physical == h.base
        {
            return Err(mismatch("mor-held-base-log-association"));
        }
        if h.kind == WrittenMemberKind::Log {
            logs += 1;
        }
        for old in &model.held[..n] {
            meter.step(1)?;
            if old.physical == h.physical {
                return Err(mismatch("mor-held-duplicate-physical"));
            }
        }
        let mut found = 0;
        for o in model.origins {
            meter.step(1)?;
            if o.base == h.base {
                found += 1;
            }
        }
        if found != 1 {
            return Err(mismatch("mor-held-base-origin"));
        }
    }
    if logs > mor::MAX_LOGS {
        return Err(limit("mor-held-log-count"));
    }
    Ok(())
}
fn observed_text(s: &str) -> Value {
    if representable(s) && s.len() <= MAX_TEXT_BYTES {
        Value::text(s)
    } else {
        Value::absent(ORIGINAL_PATH)
    }
}
fn row<C: FnMut() -> Result<(), AdapterFailure>>(
    catalog: Catalog,
    n: usize,
    model: &Model<'_>,
    meter: &mut Meter<C>,
) -> Result<Vec<Value>, AdapterFailure> {
    meter.step(1)?;
    Ok(match catalog {
        Catalog::Inventory => {
            let p = &model.physical[n];
            meter.step(2 * p.relative.len() + 1)?;
            let (parent, name) = p
                .relative
                .rsplit_once('/')
                .unwrap_or(("", p.relative.as_str()));
            let mut association = Value::absent(NOT_HELD);
            for (ordinal, h) in model.held.iter().enumerate() {
                meter.step(1)?;
                if h.physical == n {
                    association = member_link(Catalog::Associations, ordinal, "Held candidate");
                    break;
                }
            }
            vec![
                Value::count(n as u64),
                observed_text(&p.relative),
                if parent.is_empty() {
                    Value::absent(ROOT_PARENT)
                } else {
                    observed_text(parent)
                },
                observed_text(name),
                Value::text(if p.kind == LocalSourceEntryKind::File {
                    "File"
                } else {
                    "Directory"
                }),
                if p.kind == LocalSourceEntryKind::File {
                    super::cow::observed_bytes(p.witness.length)
                } else {
                    Value::absent("native directory; no file-byte fact")
                },
                association,
            ]
        }
        Catalog::Associations => {
            let h = &model.held[n];
            let mut source = None;
            for o in model.origins {
                meter.step(1)?;
                if o.base == h.base {
                    source = Some(o);
                    break;
                }
            }
            vec![
                Value::count(n as u64),
                Value::text(match h.kind {
                    WrittenMemberKind::Base => "Base",
                    WrittenMemberKind::Log => "Log",
                }),
                member_link(Catalog::Inventory, h.physical, "Observed member"),
                member_link(Catalog::Inventory, h.base, "Associated base"),
                Value::text(HELD_FACT),
                super::cow::observed_bytes(h.observed.length),
                origin_link(source.ok_or_else(|| mismatch("mor-held-base-origin"))?),
                match h.kind {
                    WrittenMemberKind::Base => crate::footer::link(h.physical, model.revision)?,
                    WrittenMemberKind::Log => Value::absent(NO_FOOTER),
                },
            ]
        }
    })
}
fn catalog_pages<C: FnMut() -> Result<(), AdapterFailure>>(
    catalog: Catalog,
    model: &Model<'_>,
    meter: &mut Meter<C>,
    out: &mut Vec<Page>,
    outline: &mut Vec<OutlineNode>,
) -> Result<(), AdapterFailure> {
    let total = match catalog {
        Catalog::Inventory => model.physical.len(),
        Catalog::Associations => model.held.len(),
    };
    for offset in (0..total.max(1)).step_by(WINDOW) {
        meter.step(1)?;
        let end = (offset + WINDOW).min(total);
        let mut rows = reserve(end - offset)?;
        for n in offset..end {
            rows.push(row(catalog, n, model, meter)?);
        }
        let mut blocks = reserve(PAGE_BLOCKS)?;
        // The catalog's figure opens each of its windows (D26).
        blocks.push(page_figures(
            catalog.title(),
            "dataFile",
            vec![
                KeyValueRow::new(catalog.title(), Value::count(total as u64))
                    .with_icon("dataFile")
                    .with_detail("In the frozen MOR candidate"),
            ],
        ));
        blocks.push(properties_facts(
            "Catalog scope",
            vec![
                KeyValueRow::new(
                    "Captured candidate completed identifier",
                    Value::text(model.latest),
                ),
                KeyValueRow::new("Catalog entries", Value::count(total as u64)),
            ],
        ));
        blocks.push(Block::Table {
            title: Some(catalog.title().into()),
            columns: catalog.columns()?,
            rows,
            offset: Some(offset as u64),
            total: Some(total as u64),
            more: None,
            previous: None,
            tool: None,
            icon: Some("dataFile".into()),
            tone: None,
            provenance: Some(match catalog {
                Catalog::Inventory => BlockProvenance::ObservedRead,
                Catalog::Associations => BlockProvenance::DecoderNative,
            }),
        });
        if matches!(catalog, Catalog::Inventory) {
            for n in offset..end {
                let path = &model.physical[n].relative;
                if !representable(path) {
                    meter.step(2 * path.len() + 1)?;
                    blocks.push(Block::Code {
                        title: Some(format!("{HEX_TITLE}{n}")),
                        language: "text".into(),
                        text: hex_of(path.as_bytes()),
                        tool: None,
                        icon: Some("dataFile".into()),
                        tone: None,
                        provenance: Some(BlockProvenance::ObservedRead),
                    });
                }
            }
        }
        let mut page = page(
            catalog_id(catalog, offset),
            format!("{} · {offset}–{end}", catalog.title()),
            blocks,
        );
        page.kind = Some(catalog.kind().into());
        // The previous and next windows are the subject bar's (D25).
        page.actions = paging(catalog.prefix(), offset, total, WINDOW);
        outline.push(OutlineNode {
            id: page.id.clone(),
            label: page.title.clone(),
            page_id: Some(page.id.clone()),
            icon: Some("dataFile".into()),
            ..Default::default()
        });
        out.push(page);
    }
    Ok(())
}
fn append_model<C: FnMut() -> Result<(), AdapterFailure>>(
    document: &mut InspectionDocumentV1,
    model: Model<'_>,
    meter: &mut Meter<C>,
) -> Result<(), AdapterFailure> {
    validate(document, &model, meter)?;
    let count = shape(document, model.physical.len(), model.held.len())?;
    let mut out = reserve(count)?;
    let mut outline = reserve(count)?;
    for catalog in [Catalog::Inventory, Catalog::Associations] {
        let prefix = catalog.prefix();
        if document.pages.iter().any(|p| p.id.starts_with(prefix))
            || document.outline.iter().any(|p| p.id.starts_with(prefix))
        {
            return Err(mismatch("mor-catalog-duplicate-page"));
        }
        catalog_pages(catalog, &model, meter, &mut out, &mut outline)?;
    }
    meter.step(1)?;
    document
        .pages
        .try_reserve_exact(count)
        .map_err(|_| limit("mor-catalog-page-allocation"))?;
    document
        .outline
        .try_reserve_exact(count)
        .map_err(|_| limit("mor-catalog-outline-allocation"))?;
    document.pages[0]
        .blocks
        .try_reserve_exact(1)
        .map_err(|_| limit("mor-catalog-navigation-allocation"))?;
    document.pages.extend(out);
    document.outline.extend(outline);
    document.pages[0].blocks.push(properties_facts(
        "Captured MOR candidate catalogs",
        vec![
            KeyValueRow::new(
                "Observed member inventory",
                member_link(Catalog::Inventory, 0, "Observed inventory"),
            ),
            KeyValueRow::new(
                "Required-held base/log associations",
                member_link(Catalog::Associations, 0, "Candidate associations"),
            ),
        ],
    ));
    Ok(())
}
/// `revision` is the Open's, which each base file's footer link echoes.
pub(crate) fn append<'a>(
    document: &mut InspectionDocumentV1,
    candidate: &FrozenMorCandidate,
    timeline: &ActiveTimeline,
    revision: &str,
    metadata: impl FnMut(TableMemberId) -> Result<&'a [u8], AdapterFailure>,
    check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    let mut meter = Meter { used: 0, check };
    meter.step(1)?;
    let projected = project(document, candidate, timeline, metadata, &mut meter)?;
    // Each associated BASE declaration, marked where its instant's captured
    // bytes show it, as its link names it (D25).
    let mut tokens = reserve(projected.origins.len())?;
    for (n, origin) in projected.origins.iter().enumerate() {
        meter.step(1)?;
        tokens.push(super::timeline::PayloadToken {
            ordinal: origin.raw_ordinal,
            range: origin.stat.clone(),
            label: format!("Associated BASE declaration #{n}"),
        });
    }
    super::timeline::mark_payload_tokens(document, &tokens, &mut meter.check)?;
    drop(tokens);
    append_model(
        document,
        Model {
            latest: &candidate.latest_completed,
            revision,
            physical: &candidate.physical,
            origins: &projected.origins,
            held: &projected.held,
        },
        &mut meter,
    )
}
#[cfg(test)]
#[path = "document_mor_evidence_tests.rs"]
mod tests;
