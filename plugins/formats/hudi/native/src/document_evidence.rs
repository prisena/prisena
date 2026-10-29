//! Inline projections of the original frozen COW declarations and observations.
//! No source I/O, physical/schema/row constructor, deferred Job or new authority.
use super::*;
use crate::cow_capture::{self, CowScope, FrozenCowRecipe};
use prisena_hudi::cow_selection::{Disposition, TextRange, WriteAction};
use prisena_json::{self as json, JsonError, JsonLimits, Kind};
use prisena_model::document::{MAX_DOCUMENT_PAGES, MAX_LABEL_BYTES, MAX_OUTLINE_NODES};

const WINDOW: usize = 16;
/// The rows of one catalog window, as a page that links into a catalog
/// names its window.
pub(crate) const CATALOG_WINDOW: usize = WINDOW;
const PATH_BYTES: usize = 4096;
const ID_BYTES: usize = 256;
const DOC_WORK: usize = 8 * 1024 * 1024;
const DECIMAL_BYTES: usize = usize::MAX.ilog10() as usize + 1;
const KIND: &str = "Captured COW evidence";
/// File groups whose partitions, file groups and slices each get their own
/// page; a larger recipe keeps the tree, whose rows then open the evidence
/// windows that list them.
pub(super) const ENTITY_GROUPS: usize = 32;
/// The partition → file group → slice tree: a grouping row that opens no page.
pub(super) const TREE: &str = "cow-tree";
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
            // Every slice offers its rows and its base file's footer, its
            // own page or not (D21).
            Self::Slices => vec![
                column("ordinal", "Slice ordinal", ValueKind::Number),
                column("group", "Selected group", ValueKind::Link),
                column("instant", "Completed requested instant", ValueKind::Text),
                column("base", "Observed base member", ValueKind::Link),
                column("source", "Original metadata", ValueKind::Link),
                column("rows", "Rows", ValueKind::Link),
                column("footer", "Footer", ValueKind::Link),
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
/// The id prefixes of the catalogs' windows, which the Outline nests.
pub(super) const CATALOG_PREFIXES: [&str; 5] = [
    "cow-partitions",
    "cow-groups",
    "cow-slices",
    "cow-inventory",
    "cow-transitions",
];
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
    // Each group's partition ordinal, beside its selected-row index.
    let indices = mul(selected, 2 * size_of::<usize>())?;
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
                + 7 * size_of::<TableColumn>()
                + 4 * size_of::<KeyValueRow>(),
        )?,
    )?;
    // A slice row's two more cells: its rows read and its base file's footer
    // link, each made once (D21).
    let slice_links = mul(
        selected,
        add(
            mul(2, size_of::<Value>())?,
            add(crate::footer::link_bytes(), super::slice::page_bytes())?,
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
    // The partition → file group → slice tree: one row per partition, file
    // group and slice under one grouping row, each with its label and ids.
    let tree = mul(
        add(mul(selected, 3)?, 1)?,
        add(size_of::<OutlineNode>(), add(MAX_LABEL_BYTES, 96)?)?,
    )?;
    // A recipe of at most ENTITY_GROUPS groups also gets a page per
    // partition, file group and slice: their shells and crumbs, one table
    // row per group on each, and the declared text and links they show.
    let entity_pages = mul(ENTITY_GROUPS, 3)?;
    let entity_shells = mul(
        entity_pages,
        size_of::<Page>()
            + 4 * size_of::<Block>()
            + 6 * size_of::<KeyValueRow>()
            + 4 * size_of::<TableColumn>()
            + 4 * size_of::<Breadcrumb>()
            + 4 * MAX_LABEL_BYTES
            + 1024,
    )?;
    let entity_rows = mul(
        entity_pages,
        size_of::<Vec<Value>>() + 4 * size_of::<Value>() + 2 * MAX_LABEL_BYTES + 128,
    )?;
    let entity_text = mul(ENTITY_GROUPS, 2 * PATH_BYTES + 2 * ID_BYTES + 512)?;
    // Each slice page's footer action, made once: its action Vec and link;
    // and the slice's own rows block and Preview action.
    let entity_links = mul(
        ENTITY_GROUPS,
        add(
            add(size_of::<Value>(), crate::footer::link_bytes())?,
            super::slice::page_bytes(),
        )?,
    )?;
    let entities = add(
        tree,
        add(
            entity_shells,
            add(entity_rows, add(entity_text, entity_links)?)?,
        )?,
    )?;
    let bytes = add(
        add(add(decoded, indices)?, mul(slice_links, 4)?)?,
        add(
            mul(add(payload_text, fixed_text)?, 4)?,
            add(mul(shells, 4)?, mul(entities, 4)?)?,
        )?,
    )?;
    // Each selected file's three tokens, marked in their instant's windows.
    let marks = super::timeline::payload_marks_quote(mul(selected, 3)?, MARK_LABEL_BYTES)
        .ok_or_else(|| limited("arithmetic"))?;
    u64::try_from(add(bytes, marks)?).map_err(|_| limited("arithmetic"))
}

/// A token mark's label at most: "Group #" and an ordinal, then what it reads.
const MARK_LABEL_BYTES: usize = 64;

/// Marks the tokens each selected base file's pages read, its partition
/// path, file ID and path, in its instant's captured windows (D25). Each is
/// labelled with its group, as the landing page's bars number them.
fn mark_sources<C: FnMut() -> Result<(), AdapterFailure>>(
    document: &mut InspectionDocumentV1,
    recipe: &FrozenCowRecipe,
    meter: &mut Meter<C>,
) -> Result<(), AdapterFailure> {
    let selected = recipe.selection.selected();
    let mut tokens = reserve(mul(selected.len(), 3)?)?;
    for (group, entry) in selected.iter().enumerate() {
        for (range, reads) in [
            (entry.partition, "partition path"),
            (entry.file_id, "file ID"),
            (entry.path, "base file path"),
        ] {
            meter.step(1)?;
            tokens.push(super::timeline::PayloadToken {
                ordinal: range.active_ordinal,
                range: range.start..range.end,
                label: format!("Group #{group} {reads}"),
            });
        }
    }
    super::timeline::mark_payload_tokens(document, &tokens, &mut meter.check)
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
/// Whether declared text can stand as a row or crumb label as it is.
fn labelled(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_LABEL_BYTES && !text.chars().any(char::is_control)
}
/// A partition's label: its declared text, else what it is.
fn partition_label(partition: &str, ordinal: usize) -> String {
    if partition.is_empty() {
        "Non-partitioned".into()
    } else if labelled(partition) {
        partition.into()
    } else {
        format!("Partition #{ordinal}")
    }
}
/// A file group's label: its declared file ID, else its ordinal.
fn group_label(file_id: &str, ordinal: usize) -> String {
    if labelled(file_id) {
        file_id.into()
    } else {
        format!("File group #{ordinal}")
    }
}
/// A slice's label: its completed instant, else its ordinal.
pub(super) fn slice_label(instant: &str, ordinal: usize) -> String {
    if labelled(instant) {
        instant.into()
    } else {
        format!("File slice #{ordinal}")
    }
}
fn entity_id(kind: &str, ordinal: usize) -> String {
    format!("cow-{kind}-{ordinal}")
}
/// The pages a file group may have, in the order a link prefers them: its
/// own page, then the Groups window that lists it.
pub(super) fn group_pages(ordinal: usize) -> [String; 2] {
    [
        entity_id("group", ordinal),
        page_id(Catalog::Groups, ordinal),
    ]
}
/// The selected file groups as a partition → file group → slice tree under
/// one grouping row. Each row opens its own page when `entity` holds, else
/// the evidence window that lists it.
fn tree<C: FnMut() -> Result<(), AdapterFailure>>(
    recipe: &FrozenCowRecipe,
    declared: &[Declared],
    partitions: &[usize],
    group_partition: &[usize],
    entity: bool,
    meter: &mut Meter<C>,
) -> Result<OutlineNode, AdapterFailure> {
    let target = |kind: &str, catalog: Catalog, ordinal: usize| {
        if entity {
            entity_id(kind, ordinal)
        } else {
            page_id(catalog, ordinal)
        }
    };
    let mut rows = reserve(partitions.len())?;
    for (k, &first) in partitions.iter().enumerate() {
        meter.step(add(group_partition.len(), 1)?)?;
        let members = group_partition.iter().filter(|&&p| p == k).count();
        let mut groups = reserve(members)?;
        for (n, _) in group_partition.iter().enumerate().filter(|(_, p)| **p == k) {
            meter.step(1)?;
            let instant = recipe.selection.selected()[n].instant.as_str();
            let mut slices = reserve(1)?;
            slices.push(OutlineNode {
                id: format!("cow-tree-slice-{n}"),
                label: slice_label(instant, n),
                icon: Some(FILE_SLICE.into()),
                page_id: Some(target("slice", Catalog::Slices, n)),
                ..Default::default()
            });
            groups.push(OutlineNode {
                id: format!("cow-tree-group-{n}"),
                label: group_label(&declared[n].file_id, n),
                icon: Some(FILE_GROUP.into()),
                page_id: Some(target("group", Catalog::Groups, n)),
                count: Some(1),
                children: slices,
                ..Default::default()
            });
        }
        rows.push(OutlineNode {
            id: format!("cow-tree-partition-{k}"),
            label: partition_label(&declared[first].partition, k),
            icon: Some(PARTITION.into()),
            page_id: Some(target("partition", Catalog::Partitions, k)),
            count: Some(members as u64),
            children: groups,
            ..Default::default()
        });
    }
    Ok(OutlineNode {
        id: TREE.into(),
        label: "Partitions".into(),
        icon: Some(PARTITION.into()),
        count: Some(partitions.len() as u64),
        children: rows,
        ..Default::default()
    })
}
/// Figures on an entity page, each with its caption.
fn figures(title: &str, rows: Vec<KeyValueRow>) -> Block {
    Block::KeyValues {
        title: Some(title.into()),
        rows,
        layout: Some(KeyValuesLayout::Metrics),
        tool: None,
        icon: Some(DATA_FILE.into()),
        tone: None,
        provenance: Some(BlockProvenance::DecoderNative),
    }
}
fn listing(title: &str, icon: &str, columns: Vec<TableColumn>, rows: Vec<Vec<Value>>) -> Block {
    let total = rows.len() as u64;
    Block::Table {
        title: Some(title.into()),
        columns,
        rows,
        offset: Some(0),
        total: Some(total),
        more: None,
        previous: None,
        tool: None,
        icon: Some(icon.into()),
        tone: None,
        provenance: Some(BlockProvenance::DecoderNative),
    }
}
fn entity_page(
    id: String,
    title: String,
    kind: &str,
    icon: &str,
    trail: Vec<Breadcrumb>,
    blocks: Vec<Block>,
) -> Page {
    let mut result = page(id, title, blocks);
    result.kind = Some(kind.into());
    result.icon = Some(icon.into());
    result.breadcrumbs = trail;
    result
}
/// A page per partition, file group and slice of the selected file groups,
/// each trailing under the tree and opening the next level.
fn entity_pages<C: FnMut() -> Result<(), AdapterFailure>>(
    document: &mut InspectionDocumentV1,
    recipe: &FrozenCowRecipe,
    revision: &str,
    declared: &[Declared],
    partitions: &[usize],
    group_partition: &[usize],
    meter: &mut Meter<C>,
) -> Result<(), AdapterFailure> {
    let selected = recipe.selection.selected();
    let bytes = |n: usize| {
        recipe
            .physical
            .get(selected[n].physical_ordinal)
            .map(|physical| physical.witness.length)
            .ok_or_else(|| refused("physical-ordinal"))
    };
    let observed = |total: Option<u64>| {
        total.map_or_else(
            || Value::absent("A base file's observed length is past the exact range"),
            super::cow::observed_bytes,
        )
    };
    let partition_names = |k: usize| partition_label(&declared[partitions[k]].partition, k);
    let crumb = |label: String, icon: &str| Breadcrumb::with_icon(label, icon);
    for (k, &first) in partitions.iter().enumerate() {
        meter.step(add(group_partition.len(), 1)?)?;
        let label = partition_names(k);
        let members = group_partition.iter().filter(|&&p| p == k).count();
        let mut rows = reserve(members)?;
        let mut total = Some(0u64);
        for (n, _) in group_partition.iter().enumerate().filter(|(_, p)| **p == k) {
            meter.step(1)?;
            let length = bytes(n)?;
            total = total.and_then(|sum| sum.checked_add(length));
            rows.push(vec![
                Value::icon_link(
                    group_label(&declared[n].file_id, n),
                    LinkTarget::page(entity_id("group", n)),
                    FILE_GROUP,
                ),
                Value::icon_link(
                    slice_label(selected[n].instant.as_str(), n),
                    LinkTarget::page(entity_id("slice", n)),
                    FILE_SLICE,
                ),
                super::cow::observed_bytes(length),
            ]);
        }
        let partition = &declared[first].partition;
        let blocks = vec![
            figures(
                "Partition",
                vec![
                    KeyValueRow::new("File groups", Value::count(members as u64))
                        .with_icon(FILE_GROUP)
                        .with_detail("Selected for the frozen recipe"),
                    KeyValueRow::new("Base-file bytes", observed(total))
                        .with_icon(DATA_FILE)
                        .with_detail("Observed at capture"),
                ],
            ),
            listing(
                "File groups",
                FILE_GROUP,
                vec![
                    column("group", "File group", ValueKind::Link),
                    column("slice", "Selected slice", ValueKind::Link),
                    column("bytes", "Base-file bytes", ValueKind::Bytes),
                ],
                rows,
            ),
            properties_facts(
                "Declaration",
                vec![
                    KeyValueRow::new(
                        "Declared partition",
                        if partition.is_empty() {
                            Value::absent("an empty partition path: the table is not partitioned")
                        } else {
                            cell(partition)
                        },
                    ),
                    KeyValueRow::new("Original metadata", source_link(selected[first].partition)),
                ],
            ),
        ];
        document.pages.push(entity_page(
            entity_id("partition", k),
            label.clone(),
            "Partition",
            PARTITION,
            vec![
                crumb("Partitions".into(), PARTITION),
                crumb(label, PARTITION),
            ],
            blocks,
        ));
    }
    for (n, entry) in declared.iter().enumerate() {
        meter.step(add(add(entry.partition.len(), entry.file_id.len())?, 1)?)?;
        let chosen = &selected[n];
        let length = bytes(n)?;
        let physical = &recipe.physical[chosen.physical_ordinal];
        let partition = partition_names(group_partition[n]);
        let group = group_label(&entry.file_id, n);
        let slice = slice_label(chosen.instant.as_str(), n);
        let group_blocks = vec![
            figures(
                "File group",
                vec![
                    KeyValueRow::new("File slices", Value::count(1))
                        .with_icon(FILE_SLICE)
                        .with_detail("The recipe's selected slice"),
                    KeyValueRow::new("Base-file bytes", super::cow::observed_bytes(length))
                        .with_icon(DATA_FILE)
                        .with_detail("Observed at capture"),
                ],
            ),
            listing(
                "File slices",
                FILE_SLICE,
                vec![
                    column("slice", "File slice", ValueKind::Link),
                    column("base", "Base member", ValueKind::Text),
                    column("bytes", "Base-file bytes", ValueKind::Bytes),
                ],
                vec![vec![
                    Value::icon_link(
                        slice.clone(),
                        LinkTarget::page(entity_id("slice", n)),
                        FILE_SLICE,
                    ),
                    cell(&physical.relative),
                    super::cow::observed_bytes(length),
                ]],
            ),
            properties_facts(
                "Declaration",
                vec![
                    KeyValueRow::new("Declared file ID", cell(&entry.file_id)),
                    KeyValueRow::new(
                        "Declared partition",
                        Value::icon_link(
                            partition.clone(),
                            LinkTarget::page(entity_id("partition", group_partition[n])),
                            PARTITION,
                        ),
                    ),
                    KeyValueRow::new("Original metadata", source_link(chosen.file_id)),
                ],
            ),
        ];
        document.pages.push(entity_page(
            entity_id("group", n),
            group.clone(),
            "File group",
            FILE_GROUP,
            vec![
                crumb("Partitions".into(), PARTITION),
                crumb(partition.clone(), PARTITION),
                crumb(group.clone(), FILE_GROUP),
            ],
            group_blocks,
        ));
        let slice_blocks = vec![
            figures(
                "File slice",
                vec![
                    KeyValueRow::new("Base-file bytes", super::cow::observed_bytes(length))
                        .with_icon(DATA_FILE)
                        .with_detail("Observed at capture"),
                    KeyValueRow::new("Completed instant", Value::text(chosen.instant.as_str()))
                        .with_icon(COMMIT)
                        .with_detail("The write that made this slice"),
                ],
            ),
            listing(
                "Members",
                DATA_FILE,
                vec![
                    column("member", "Observed member", ValueKind::Text),
                    column("role", "Role", ValueKind::Text),
                    column("bytes", "Observed bytes", ValueKind::Bytes),
                    column("inventory", "Inventory", ValueKind::Link),
                ],
                vec![vec![
                    cell(&physical.relative),
                    Value::text("Base file"),
                    super::cow::observed_bytes(length),
                    catalog_link(
                        Catalog::Inventory,
                        chosen.physical_ordinal,
                        "Observed member",
                    ),
                ]],
            ),
            properties_facts(
                "Declaration",
                vec![
                    KeyValueRow::new("Declared base path", source_link(chosen.path)),
                    KeyValueRow::new(
                        "File group",
                        Value::icon_link(
                            group.clone(),
                            LinkTarget::page(entity_id("group", n)),
                            FILE_GROUP,
                        ),
                    ),
                ],
            ),
            super::slice::rows(n),
        ];
        let mut slice_page = entity_page(
            entity_id("slice", n),
            slice.clone(),
            "File slice",
            FILE_SLICE,
            vec![
                crumb("Partitions".into(), PARTITION),
                crumb(partition, PARTITION),
                crumb(group, FILE_GROUP),
                crumb(slice, FILE_SLICE),
            ],
            slice_blocks,
        );
        // The slice offers its own rows, and its base file opens its Parquet
        // footer.
        slice_page.actions = vec![
            super::slice::action(n),
            crate::footer::link(chosen.physical_ordinal, revision)?,
        ];
        document.pages.push(slice_page);
    }
    Ok(())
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
        // The catalog's figure opens each of its windows (D26).
        blocks.push(figures(
            catalog.title(),
            vec![
                KeyValueRow::new(catalog.title(), Value::count(total as u64))
                    .with_icon(DATA_FILE)
                    .with_detail("In the frozen recipe"),
            ],
        ));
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
        // The previous and next windows are the subject bar's (D25).
        result.actions = paging(catalog.prefix(), offset, total, WINDOW);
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
/// `revision` is the Open's, which each slice's footer link echoes.
/// Returns whether the selected file groups got their own partition, file
/// group and slice pages, which a held base file's footer page links back to.
pub(crate) fn append<'a>(
    document: &mut InspectionDocumentV1,
    scope: &CowScope,
    revision: &str,
    active_entries: usize,
    mut payload: impl FnMut(usize) -> Result<&'a [u8], AdapterFailure>,
    check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<bool, AdapterFailure> {
    let mut meter = Meter { used: 0, check };
    meter.step(1)?;
    let CowScope::Frozen(recipe) = scope else {
        if let Some(overview) = document.pages.first_mut() {
            overview.blocks.push(properties_facts("COW evidence catalogs", vec![KeyValueRow::new("Partitions, groups, slices and inventory", Value::absent("a frozen COW recipe was not captured; MOR candidate catalogs are unavailable here and no catalog is inferred from directory names"))]));
        }
        return Ok(false);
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
    // Each group's partition: the ordinal of the first group declaring it.
    let mut group_partition = reserve(declared.len())?;
    for entry in &declared {
        let mut found = None;
        for (ordinal, &row) in partitions.iter().enumerate() {
            meter.step(add(
                entry.partition.len().min(declared[row].partition.len()),
                1,
            )?)?;
            if entry.partition == declared[row].partition {
                found = Some(ordinal);
                break;
            }
        }
        group_partition.push(found.ok_or_else(|| refused("partition-index"))?);
    }
    mark_sources(document, recipe, &mut meter)?;
    // The tree comes first among the evidence rows. Its rows open their own
    // pages while the document has room for them.
    let entity = declared.len() <= ENTITY_GROUPS
        && add(
            add(document.pages.len(), maximum_pages)?,
            add(partitions.len(), mul(declared.len(), 2)?)?,
        )? <= MAX_DOCUMENT_PAGES;
    document.outline.push(tree(
        recipe,
        &declared,
        &partitions,
        &group_partition,
        entity,
        &mut meter,
    )?);
    if entity {
        entity_pages(
            document,
            recipe,
            revision,
            &declared,
            &partitions,
            &group_partition,
            &mut meter,
        )?;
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
            meter.step(add(declared[n].file_id.len(), 1)?)?;
            Ok(vec![
                Value::count(n as u64),
                Value::text(&declared[n].file_id),
                catalog_link(Catalog::Partitions, group_partition[n], "Partition"),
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
                super::slice::action(n),
                crate::footer::link(selected.physical_ordinal, revision)?,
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
    meter.step(1)?;
    Ok(entity)
}

#[cfg(test)]
#[path = "document_evidence_tests.rs"]
mod tests;
