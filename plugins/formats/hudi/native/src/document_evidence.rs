//! Inline projections of the original frozen COW declarations and observations.
//! No source I/O, physical/schema/row constructor, deferred Job or new authority.
use super::*;
use crate::cow_capture::{self, CowScope, FrozenCowRecipe};
use prisena_hudi::cow_selection::{Disposition, TextRange, WriteAction};
use prisena_json::{self as json, JsonError, JsonLimits, Kind};
use prisena_model::document::{MAX_DOCUMENT_PAGES, MAX_LABEL_BYTES, MAX_OUTLINE_NODES};

const WINDOW: usize = 16;
const PATH_BYTES: usize = 4096;
const ID_BYTES: usize = 256;
const DOC_WORK: usize = 8 * 1024 * 1024;
const DECIMAL_BYTES: usize = usize::MAX.ilog10() as usize + 1;
const KIND: &str = "Captured COW evidence";
const SCOPE: &str = "Captured COW recipe only: partition and file-ID text is declared metadata; member kinds and lengths are native observations. No physical schema, row count, all-history slice inventory or MOR log evidence is supplied.";

#[derive(Clone, Copy)]
enum Catalog {
    Partitions,
    Groups,
    Slices,
    Inventory,
    Transitions,
}
impl Catalog {
    fn prefix(self) -> &'static str {
        match self {
            Self::Partitions => "cow-partitions",
            Self::Groups => "cow-groups",
            Self::Slices => "cow-slices",
            Self::Inventory => "cow-inventory",
            Self::Transitions => "cow-transitions",
        }
    }
    fn kind(self) -> &'static str {
        match self {
            Self::Partitions => "Partitions",
            Self::Groups => "File groups",
            Self::Slices => "File slices",
            Self::Inventory => "Physical inventory",
            Self::Transitions => "Write transitions",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Partitions => "Selected partition declarations",
            Self::Groups => "Selected file groups",
            Self::Slices => "Captured COW file slices",
            Self::Inventory => "Observed physical inventory",
            Self::Transitions => "Captured write transitions",
        }
    }
    fn columns(self) -> Vec<TableColumn> {
        match self {
            Self::Partitions => vec![
                column("ordinal", "Partition ordinal", ValueKind::Number),
                column("partition", "Declared partition", ValueKind::Text),
                column("source", "Original metadata", ValueKind::Link),
            ],
            Self::Groups => vec![
                column("ordinal", "Group ordinal", ValueKind::Number),
                column("id", "Declared file ID", ValueKind::Text),
                column("partition", "Declared partition", ValueKind::Link),
                column("slice", "Selected COW slice", ValueKind::Link),
                column("source", "Original metadata", ValueKind::Link),
            ],
            Self::Slices => vec![
                column("ordinal", "Slice ordinal", ValueKind::Number),
                column("group", "Selected group", ValueKind::Link),
                column("instant", "Completed requested instant", ValueKind::Text),
                column("base", "Observed base member", ValueKind::Link),
                column("source", "Original metadata", ValueKind::Link),
            ],
            Self::Inventory => vec![
                column("ordinal", "Inventory ordinal", ValueKind::Number),
                column("path", "Observed relative path", ValueKind::Text),
                column("kind", "Observed native kind", ValueKind::Text),
                column("bytes", "Observed file bytes", ValueKind::Bytes),
                column("selection", "COW base disposition", ValueKind::Text),
            ],
            Self::Transitions => vec![
                column("instant", "Requested identifier", ValueKind::Text),
                column("action", "Declared write action", ValueKind::Text),
                column("requested", "Requested occurrence", ValueKind::Link),
                column("inflight", "Inflight occurrence", ValueKind::Link),
                column("completed", "Completed occurrence", ValueKind::Link),
            ],
        }
    }
}
const CATALOGS: [Catalog; 5] = [
    Catalog::Partitions,
    Catalog::Groups,
    Catalog::Slices,
    Catalog::Inventory,
    Catalog::Transitions,
];
fn refused(subject: &'static str) -> AdapterFailure {
    AdapterFailure::new("hudiDocumentEvidenceMismatch", subject)
}
fn limited(subject: &'static str) -> AdapterFailure {
    AdapterFailure::new("hudiDocumentLimit", subject)
}
fn add(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_add(b).ok_or_else(|| limited("arithmetic"))
}
fn mul(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_mul(b).ok_or_else(|| limited("arithmetic"))
}
fn pages(n: usize) -> usize {
    n.div_ceil(WINDOW).max(1)
}
fn reserve<T>(n: usize) -> Result<Vec<T>, AdapterFailure> {
    let mut out = Vec::new();
    out.try_reserve_exact(n)
        .map_err(|_| limited("allocation"))?;
    if out.capacity() != n {
        return Err(limited("capacity"));
    }
    Ok(out)
}

struct Declared {
    partition: String,
    file_id: String,
}
/// Catalog-model-only original-C contribution. Source/input/callback/error
/// owners stay separate; H5b document_encoding prices the ONE shared
/// whole-result count/Vec/error family, never a second catalog encoding.
/// Model copies use the same conservative geometric overlap factors as the
/// existing Document producer; actual model/source/serializer caps still refuse.
pub(crate) fn working_quote() -> Result<u64, AdapterFailure> {
    let selected = cow_capture::MAX_SELECTED;
    let rows = add(mul(selected, 4)?, cow_capture::MAX_PHYSICAL)?;
    let page_count = add(mul(pages(selected), 4)?, pages(cow_capture::MAX_PHYSICAL))?;
    let decoded = add(
        mul(
            selected,
            add(size_of::<Declared>(), add(PATH_BYTES, ID_BYTES)?)?,
        )?,
        add(PATH_BYTES, size_of::<json::Node>())?,
    )?;
    let indices = mul(selected, size_of::<usize>())?;
    let shells = add(
        mul(
            rows,
            add(size_of::<Vec<Value>>(), mul(5, size_of::<Value>())?)?,
        )?,
        mul(
            page_count,
            size_of::<Page>()
                + size_of::<OutlineNode>()
                + 4 * size_of::<Block>()
                + 5 * size_of::<TableColumn>()
                + 4 * size_of::<KeyValueRow>(),
        )?,
    )?;
    // Partition text once per distinct partition; file ID once per group;
    // physical paths once in the inventory. The existing recipe pays its own
    // independent path copy. Link labels/ids and fixed page/column/subject text
    // have named model bounds, never an assumed RSS or source-data margin.
    let observed_note = "Observed native length ".len()
        + 20
        + " bytes is outside exact numeric display range".len();
    let inventory_text = mul(
        cow_capture::MAX_PHYSICAL,
        observed_note + "not classified as a COW base declaration".len() + "Directory".len(),
    )?;
    let payload_text = add(
        add(
            add(
                mul(selected, PATH_BYTES + ID_BYTES + 32)?,
                cow_capture::MAX_PATH_BYTES,
            )?,
            inventory_text,
        )?,
        mul(mul(selected, 10)?, 2 * MAX_LABEL_BYTES + 128 + 64)?,
    )?;
    let fixed_text = mul(
        page_count,
        8 * MAX_LABEL_BYTES + 8 * 128 + 4 * DECIMAL_BYTES + SCOPE.len() + KIND.len(),
    )?;
    let bytes = add(
        add(decoded, indices)?,
        add(mul(add(payload_text, fixed_text)?, 4)?, mul(shells, 4)?)?,
    )?;
    u64::try_from(bytes).map_err(|_| limited("arithmetic"))
}
struct Meter<C> {
    used: usize,
    check: C,
}
impl<C: FnMut() -> Result<(), AdapterFailure>> Meter<C> {
    fn step(&mut self, n: usize) -> Result<(), AdapterFailure> {
        self.used = add(self.used, n)?;
        if self.used > DOC_WORK {
            return Err(limited("work"));
        }
        let mut left = n;
        while left > 0 {
            (self.check)()?;
            left -= left.min(1024);
        }
        Ok(())
    }
}
fn json_failure(error: JsonError<AdapterFailure>) -> AdapterFailure {
    match error {
        JsonError::Interrupted(original) => original,
        JsonError::Limit { .. } | JsonError::Allocation { .. } => limited("declaration-token"),
        _ => refused("declaration-token"),
    }
}
fn decode<C: FnMut() -> Result<(), AdapterFailure>>(
    range: TextRange,
    expected_active: usize,
    bytes: &[u8],
    maximum: usize,
    meter: &mut Meter<C>,
) -> Result<String, AdapterFailure> {
    if range.active_ordinal != expected_active || range.decoded_len > maximum {
        return Err(refused("declaration-source"));
    }
    let encoded = bytes
        .get(range.start..range.end)
        .ok_or_else(|| refused("declaration-range"))?;
    if encoded.len() > crate::timeline_capture::MAX_PAYLOAD_BYTES {
        return Err(limited("declaration-token"));
    }
    // One scalar token; shared grammar validates exactly its original extent.
    // Two index passes plus one decode and one bounded copy are prepaid here.
    meter.step(add(mul(encoded.len(), 4)?, add(range.decoded_len, 16)?)?)?;
    let limits = JsonLimits {
        max_input_bytes: crate::timeline_capture::MAX_PAYLOAD_BYTES,
        max_depth: 0,
        max_nodes: 1,
        max_string_bytes: crate::timeline_capture::MAX_PAYLOAD_BYTES,
        max_total_string_bytes: crate::timeline_capture::MAX_PAYLOAD_BYTES,
        max_container_items: 0,
        max_total_container_items: 0,
        max_number_bytes: 0,
        max_work_steps: DOC_WORK,
    };
    let index = json::index(encoded, &limits, &mut meter.check).map_err(json_failure)?;
    if index.node(0).kind != Kind::String {
        return Err(refused("declaration-token"));
    }
    let text = index.text(0).ok_or_else(|| refused("declaration-token"))?;
    if text.decoded_len() != range.decoded_len {
        return Err(refused("declaration-length"));
    }
    let mut scratch = [0; PATH_BYTES];
    let len = text
        .copy_into(&mut scratch[..maximum], &mut meter.check)
        .map_err(json_failure)?;
    let decoded = std::str::from_utf8(&scratch[..len]).map_err(|_| refused("declaration-utf8"))?;
    let mut out = String::new();
    out.try_reserve_exact(len)
        .map_err(|_| limited("allocation"))?;
    if out.capacity() != len {
        return Err(limited("capacity"));
    }
    out.push_str(decoded);
    Ok(out)
}
fn page_id(catalog: Catalog, ordinal: usize) -> String {
    format!("{}-{}", catalog.prefix(), ordinal / WINDOW * WINDOW)
}
fn catalog_link(catalog: Catalog, ordinal: usize, noun: &str) -> Value {
    link(page_id(catalog, ordinal), format!("{noun} #{ordinal}"))
}
fn source_link(range: TextRange) -> Value {
    link(
        format!(
            "timeline-raw-{}-{}",
            range.active_ordinal,
            range.start / RAW_WINDOW * RAW_WINDOW
        ),
        "Original captured metadata".into(),
    )
}
fn occurrence(ordinal: Option<usize>) -> Value {
    ordinal.map_or_else(
        || Value::absent("state occurrence not captured"),
        |n| {
            link(
                format!("timeline-{}", n / WINDOW * WINDOW),
                format!("Captured occurrence #{n}"),
            )
        },
    )
}
fn append_catalog<C, R>(
    document: &mut InspectionDocumentV1,
    catalog: Catalog,
    total: usize,
    meter: &mut Meter<C>,
    mut row: R,
) -> Result<(), AdapterFailure>
where
    C: FnMut() -> Result<(), AdapterFailure>,
    R: FnMut(usize, &mut Meter<C>) -> Result<Vec<Value>, AdapterFailure>,
{
    for offset in (0..total.max(1)).step_by(WINDOW) {
        meter.step(1)?;
        let end = offset.saturating_add(WINDOW).min(total);
        let mut rows = reserve(end - offset)?;
        for ordinal in offset..end {
            rows.push(row(ordinal, meter)?);
        }
        let mut blocks = reserve(4)?;
        blocks.push(properties_facts(
            "Catalog scope",
            vec![
                KeyValueRow::new(
                    "Captured recipe",
                    link("cow-recipe".into(), "Frozen COW base members".into()),
                ),
                KeyValueRow::new("Catalog entries", Value::count(total as u64)),
            ],
        ));
        if let Some(browse) = navigation(catalog.prefix(), offset, total, WINDOW) {
            blocks.push(browse);
        }
        blocks.push(Block::Table {
            title: Some(catalog.title().into()),
            columns: catalog.columns(),
            rows,
            offset: Some(offset as u64),
            total: Some(total as u64),
            more: None,
            previous: None,
            tool: None,
            icon: Some("dataFile".into()),
            tone: None,
            provenance: Some(BlockProvenance::DecoderNative),
        });
        let mut result = page(
            page_id(catalog, offset),
            format!("{} · {offset}–{end}", catalog.title()),
            blocks,
        );
        result.kind = Some(catalog.kind().into());
        document.outline.push(OutlineNode {
            id: result.id.clone(),
            label: result.title.clone(),
            page_id: Some(result.id.clone()),
            icon: Some("dataFile".into()),
            ..Default::default()
        });
        document.pages.push(result);
    }
    Ok(())
}
fn page_upper(
    selected: usize,
    physical: usize,
    transitions: usize,
    active_entries: usize,
) -> Result<usize, AdapterFailure> {
    if active_entries > crate::timeline_capture::MAX_ENTRIES
        || selected > cow_capture::MAX_SELECTED
        || transitions > cow_capture::MAX_SELECTED
        || physical > cow_capture::MAX_PHYSICAL
    {
        return Err(limited("evidence-count"));
    }
    add(
        mul(pages(selected), 3)?,
        add(pages(physical), pages(transitions))?,
    )
}
fn check_shape(document: &InspectionDocumentV1, additional: usize) -> Result<(), AdapterFailure> {
    if add(document.pages.len(), additional)? > MAX_DOCUMENT_PAGES
        || add(document.outline.len(), additional)? > MAX_OUTLINE_NODES
    {
        return Err(limited("document-shape"));
    }
    Ok(())
}
fn counts(recipe: &FrozenCowRecipe, active_entries: usize) -> Result<usize, AdapterFailure> {
    if recipe.selection.physical_bases().len() > recipe.physical.len() {
        return Err(limited("evidence-count"));
    }
    page_upper(
        recipe.selection.selected().len(),
        recipe.physical.len(),
        recipe.selection.transitions().len(),
        active_entries,
    )
}
fn validate_paths<C: FnMut() -> Result<(), AdapterFailure>>(
    physical: &[cow_capture::PhysicalEvidence],
    meter: &mut Meter<C>,
) -> Result<(), AdapterFailure> {
    if physical.len() > cow_capture::MAX_PHYSICAL {
        return Err(limited("evidence-count"));
    }
    let mut paths = 0;
    for member in physical {
        meter.step(add(member.relative.len(), 1)?)?;
        paths = add(paths, member.relative.len())?;
        if member.relative.len() > PATH_BYTES || paths > cow_capture::MAX_PATH_BYTES {
            return Err(limited("physical-paths"));
        }
    }
    Ok(())
}
/// Source accessor is the original capture's metadata-only ordinal bridge.
/// It grants no path/member read and is not retained by the Document or Session.
pub(crate) fn append<'a>(
    document: &mut InspectionDocumentV1,
    scope: &CowScope,
    active_entries: usize,
    mut payload: impl FnMut(usize) -> Result<&'a [u8], AdapterFailure>,
    check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    let mut meter = Meter { used: 0, check };
    meter.step(1)?;
    let CowScope::Frozen(recipe) = scope else {
        if let Some(overview) = document.pages.first_mut() {
            overview.blocks.push(properties_facts("COW evidence catalogs", vec![KeyValueRow::new("Partitions, groups, slices and inventory", Value::absent("a frozen COW recipe was not captured; MOR candidate catalogs are unavailable here and no catalog is inferred from directory names"))]));
        }
        return Ok(());
    };
    let maximum_pages = counts(recipe, active_entries)?;
    check_shape(document, maximum_pages)?;
    validate_paths(&recipe.physical, &mut meter)?;
    for base in recipe.selection.physical_bases() {
        meter.step(1)?;
        if base.physical_ordinal >= recipe.physical.len() {
            return Err(refused("physical-ordinal"));
        }
    }
    for transition in recipe.selection.transitions() {
        meter.step(1)?;
        if transition
            .states
            .into_iter()
            .flatten()
            .any(|n| n >= active_entries)
        {
            return Err(refused("transition-source"));
        }
    }
    let mut declared = reserve(recipe.selection.selected().len())?;
    let mut partitions: Vec<usize> = reserve(recipe.selection.selected().len())?;
    for selected in recipe.selection.selected() {
        meter.step(1)?;
        if selected.active_ordinal >= active_entries {
            return Err(refused("declaration-source"));
        }
        let physical = recipe
            .physical
            .get(selected.physical_ordinal)
            .ok_or_else(|| refused("physical-ordinal"))?;
        if physical.kind != prisena_format_worker_runtime::LocalSourceEntryKind::File
            || physical.witness.length != selected.inventory_bytes
        {
            return Err(refused("physical-witness"));
        }
        let bytes = payload(selected.active_ordinal)?;
        let partition = decode(
            selected.partition,
            selected.active_ordinal,
            bytes,
            PATH_BYTES,
            &mut meter,
        )?;
        let file_id = decode(
            selected.file_id,
            selected.active_ordinal,
            bytes,
            ID_BYTES,
            &mut meter,
        )?;
        let path = decode(
            selected.path,
            selected.active_ordinal,
            bytes,
            PATH_BYTES,
            &mut meter,
        )?;
        meter.step(add(path.len(), physical.relative.len())?)?;
        if path != physical.relative {
            return Err(refused("declared-observed-path"));
        }
        let mut first = true;
        for &prior in &partitions {
            let earlier: &Declared = &declared[prior];
            meter.step(add(partition.len().min(earlier.partition.len()), 1)?)?;
            if partition == earlier.partition {
                first = false;
                break;
            }
        }
        if first {
            partitions.push(declared.len());
        }
        declared.push(Declared { partition, file_id });
    }
    append_catalog(
        document,
        Catalog::Partitions,
        partitions.len(),
        &mut meter,
        |n, meter| {
            let row = partitions[n];
            meter.step(add(declared[row].partition.len(), 1)?)?;
            Ok(vec![
                Value::count(n as u64),
                Value::text(&declared[row].partition),
                source_link(recipe.selection.selected()[row].partition),
            ])
        },
    )?;
    append_catalog(
        document,
        Catalog::Groups,
        declared.len(),
        &mut meter,
        |n, meter| {
            let mut partition = None;
            for (ordinal, &row) in partitions.iter().enumerate() {
                meter.step(add(
                    declared[n]
                        .partition
                        .len()
                        .min(declared[row].partition.len()),
                    1,
                )?)?;
                if declared[n].partition == declared[row].partition {
                    partition = Some(ordinal);
                    break;
                }
            }
            meter.step(add(declared[n].file_id.len(), 1)?)?;
            Ok(vec![
                Value::count(n as u64),
                Value::text(&declared[n].file_id),
                catalog_link(
                    Catalog::Partitions,
                    partition.ok_or_else(|| refused("partition-index"))?,
                    "Partition",
                ),
                catalog_link(Catalog::Slices, n, "Slice"),
                source_link(recipe.selection.selected()[n].file_id),
            ])
        },
    )?;
    append_catalog(
        document,
        Catalog::Slices,
        declared.len(),
        &mut meter,
        |n, meter| {
            let selected = &recipe.selection.selected()[n];
            meter.step(add(selected.instant.as_str().len(), 1)?)?;
            Ok(vec![
                Value::count(n as u64),
                catalog_link(Catalog::Groups, n, "Group"),
                Value::text(selected.instant.as_str()),
                catalog_link(
                    Catalog::Inventory,
                    selected.physical_ordinal,
                    "Observed member",
                ),
                source_link(selected.path),
            ])
        },
    )?;
    append_catalog(
        document,
        Catalog::Inventory,
        recipe.physical.len(),
        &mut meter,
        |n, meter| {
            let physical = &recipe.physical[n];
            meter.step(add(physical.relative.len(), 1)?)?;
            let mut disposition = Value::absent("not classified as a COW base declaration");
            for base in recipe.selection.physical_bases() {
                meter.step(1)?;
                if base.physical_ordinal == n {
                    disposition = Value::text(match base.disposition {
                        Disposition::Selected => "Selected",
                        Disposition::NonSelectedCommitted => "Nonselected committed",
                        Disposition::Pending => "Pending",
                    });
                    break;
                }
            }
            let directory =
                physical.kind == prisena_format_worker_runtime::LocalSourceEntryKind::Directory;
            Ok(vec![
                Value::count(n as u64),
                Value::text(&physical.relative),
                Value::text(if directory { "Directory" } else { "File" }),
                if directory {
                    Value::absent("directory; no file-size fact")
                } else {
                    super::cow::observed_bytes(physical.witness.length)
                },
                disposition,
            ])
        },
    )?;
    append_catalog(
        document,
        Catalog::Transitions,
        recipe.selection.transitions().len(),
        &mut meter,
        |n, meter| {
            let transition = &recipe.selection.transitions()[n];
            meter.step(add(transition.instant.as_str().len(), 1)?)?;
            Ok(vec![
                Value::text(transition.instant.as_str()),
                Value::text(match transition.action {
                    WriteAction::Commit => "commit",
                    WriteAction::ReplaceCommit => "replacecommit",
                }),
                occurrence(transition.states[0]),
                occurrence(transition.states[1]),
                occurrence(transition.states[2]),
            ])
        },
    )?;
    if let Some(overview) = document.pages.first_mut() {
        overview.blocks.push(facts(
            "Captured COW catalogs",
            CATALOGS
                .into_iter()
                .map(|catalog| {
                    KeyValueRow::new(
                        catalog.title(),
                        link(page_id(catalog, 0), catalog.title().into()),
                    )
                })
                .collect(),
            BlockProvenance::DecoderNative,
        ));
    }
    meter.step(1)
}

#[cfg(test)]
#[path = "document_evidence_tests.rs"]
mod tests;
