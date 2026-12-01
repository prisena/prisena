//! Snapshot state declarations, with real action origins and bounded value catalogs.
use super::*;
use serde::Deserialize;

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum StateSection {
    #[default]
    Tombstones,
    Transactions,
    Domains,
    FileFields,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct StateRequest {
    #[serde(default)]
    pub section: StateSection,
    #[serde(default)]
    pub offset: u32,
    #[serde(default)]
    pub entry: Option<u32>,
}
/// A tombstone draws its own mark and a file's declared values the data
/// file's; transactions and domain actions are captured log actions.
fn section_icon(section: StateSection) -> &'static str {
    match section {
        StateSection::Tombstones => TOMBSTONE,
        StateSection::FileFields => DATA_FILE,
        StateSection::Transactions | StateSection::Domains => FILE,
    }
}
fn section_name(section: StateSection) -> &'static str {
    match section {
        StateSection::Tombstones => "tombstones",
        StateSection::Transactions => "transactions",
        StateSection::Domains => "domains",
        StateSection::FileFields => "fileFields",
    }
}
/// An entry page's title by its subject (D22): a tombstone by its file's
/// name, a transaction by its application ID and a domain by its name, or
/// the entry's ordinal when the subject has no name a label holds; a
/// file's declared values under the file's title.
pub(super) fn entry_title(i: &DeltaInspection, section: StateSection, entry: u32) -> String {
    let at = entry as usize;
    let (name, noun) = match section {
        StateSection::Tombstones => (
            i.tombstones
                .get(at)
                .map(|tombstone| super::file_name(&tombstone.relative_path)),
            "Tombstone",
        ),
        StateSection::Transactions => (
            i.transactions
                .get(at)
                .map(|transaction| transaction.app_id.as_str()),
            "Transaction",
        ),
        StateSection::Domains => (
            i.domains.get(at).map(|domain| domain.domain.as_str()),
            "Domain",
        ),
        StateSection::FileFields => return super::suffixed(i, entry, "declared values"),
    };
    name.and_then(super::named)
        .map_or_else(|| format!("{noun} #{entry}"), str::to_owned)
}
fn descriptor(i: &DeltaInspection, section: StateSection, entry: u32) -> PageDescriptor {
    let id = match section {
        StateSection::Tombstones => format!("tombstone-{entry}"),
        StateSection::Transactions => format!("transaction-{entry}"),
        StateSection::Domains => format!("domain-{entry}"),
        StateSection::FileFields => format!("file-fields-{entry}"),
    };
    let title = entry_title(i, section, entry);
    let mut d = super::descriptor(
        id,
        title,
        section_icon(section),
        "state",
        json!({"section":section_name(section),"entry":entry}),
    );
    // Each entry sits under its listing; a file's declared values under it.
    let (kind, mut trail) = match section {
        StateSection::Tombstones => (
            "Tombstone",
            vec![Breadcrumb::with_icon("Tombstones", TOMBSTONE)],
        ),
        StateSection::Transactions => (
            "Transaction",
            vec![Breadcrumb::with_icon("Transactions", FILE)],
        ),
        StateSection::Domains => (
            "Domain action",
            vec![Breadcrumb::with_icon("Domain actions", FILE)],
        ),
        StateSection::FileFields => ("Declared values", super::file_trail(i, entry)),
    };
    trail.push(Breadcrumb::with_icon(
        d.title.clone(),
        section_icon(section),
    ));
    d.kind = Some(kind.into());
    d.breadcrumbs = trail;
    d
}
/// The File page's way to its declared values: a short action label, since
/// the page title already names the file (D22).
/// A file's declared-values page, which lists every partition value and tag.
pub(super) fn file_fields_descriptor(i: &DeltaInspection, file: u32) -> PageDescriptor {
    descriptor(i, StateSection::FileFields, file)
}
pub(super) fn file_fields_link(i: &DeltaInspection, file: u32) -> Value {
    let d = file_fields_descriptor(i, file);
    Value::icon_link(
        "Declared values",
        LinkTarget::DeferredPage { page: Box::new(d) },
        DATA_FILE,
    )
}
pub(crate) fn state(i: &DeltaInspection, request: StateRequest) -> Result<Page, AdapterFailure> {
    let mut page = select(i, &request)?;
    if let Some(entry) = request.entry {
        super::adopt(&mut page, descriptor(i, request.section, entry));
    }
    Ok(page)
}
fn select(i: &DeltaInspection, request: &StateRequest) -> Result<Page, AdapterFailure> {
    match (request.section, request.entry) {
        (StateSection::Tombstones, None) => tombstones(i, request.offset),
        (StateSection::Transactions, None) => transactions(i, request.offset),
        (StateSection::Domains, None) => domains(i, request.offset),
        (StateSection::Tombstones, Some(entry)) => tombstone(i, entry, request.offset),
        (StateSection::Transactions, Some(entry)) if request.offset == 0 => transaction(i, entry),
        (StateSection::Domains, Some(entry)) if request.offset == 0 => domain(i, entry),
        (StateSection::FileFields, Some(entry)) => file_fields(i, entry, request.offset),
        _ => Err(failure("delta-state-request")),
    }
}
fn state_table(
    title: &str,
    columns: Vec<TableColumn>,
    rows: Vec<Vec<Value>>,
    offset: usize,
    total: usize,
    section: StateSection,
    entry: Option<u32>,
) -> Block {
    let mut block = table(
        title,
        section_icon(section),
        columns,
        rows,
        offset,
        total,
        "state",
    );
    if let Block::Table {
        rows,
        more,
        previous,
        ..
    } = &mut block
    {
        let next = offset + rows.len();
        *more = (next < total).then(|| {
            operation(
                "state",
                json!({"section":section_name(section),"entry":entry,"offset":next}),
            )
        });
        *previous=(offset>0).then(||operation("state",json!({"section":section_name(section),"entry":entry,"offset":offset.saturating_sub(WINDOW)})));
    }
    block
}
fn tombstones(i: &DeltaInspection, offset: u32) -> Result<Page, AdapterFailure> {
    let offset = start(offset, i.tombstones.len(), "delta-tombstones")?;
    let rows = i
        .tombstones
        .iter()
        .enumerate()
        .skip(offset)
        .take(WINDOW)
        .map(|(n, t)| {
            vec![
                link(descriptor(i, StateSection::Tombstones, n as u32)),
                cell(&t.relative_path),
                timestamp(t.deletion_timestamp),
                t.data_change
                    .map_or_else(|| Value::absent("not declared"), Value::boolean),
                t.size
                    .map_or_else(|| Value::absent("not declared"), byte_cell),
                Value::boolean(t.deletion_vector.is_some()),
                checkpoint::origin(i, &t.origin),
            ]
        })
        .collect();
    // Figures, then the listing (D26).
    let declared = i
        .tombstones
        .iter()
        .try_fold(0u64, |sum, t| sum.checked_add(t.size?))
        .filter(|sum| *sum <= MAX_EXACT_INTEGER);
    let deletion_vectors = i
        .tombstones
        .iter()
        .filter(|t| t.deletion_vector.is_some())
        .count();
    Ok(page(
        "tombstones",
        "Tombstones",
        TOMBSTONE,
        vec![
            facts(
                "Tombstones",
                vec![
                    key("Tombstones", Value::count(i.tombstones.len() as u64))
                        .with_icon(TOMBSTONE)
                        .with_detail(format!("Retained at Version {}", i.version)),
                    key(
                        "Declared file bytes",
                        declared.map_or_else(
                            || Value::absent("A Remove declares no size"),
                            Value::bytes,
                        ),
                    )
                    .with_icon(TOMBSTONE)
                    .with_detail("Of the removed files"),
                    key("Deletion vectors", Value::count(deletion_vectors as u64))
                        .with_icon(TOMBSTONE)
                        .with_detail("Removes that declare one"),
                ],
                true,
                BlockProvenance::DecoderNative,
            ),
            state_table(
                "Retained Remove declarations",
                vec![
                    column("entry", "Tombstone", ValueKind::Link),
                    column("path", "Decoded relative reference", ValueKind::Text),
                    column(
                        "timestamp",
                        "Declared deletion timestamp",
                        ValueKind::Timestamp,
                    ),
                    column("change", "dataChange", ValueKind::Boolean),
                    column("size", "Declared file bytes", ValueKind::Bytes),
                    column("dv", "DV declaration", ValueKind::Boolean),
                    column("origin", "Action origin", ValueKind::Link),
                ],
                rows,
                offset,
                i.tombstones.len(),
                StateSection::Tombstones,
                None,
            ),
        ],
    ))
}
fn transactions(i: &DeltaInspection, offset: u32) -> Result<Page, AdapterFailure> {
    let offset = start(offset, i.transactions.len(), "delta-transactions")?;
    let rows = i
        .transactions
        .iter()
        .enumerate()
        .skip(offset)
        .take(WINDOW)
        .map(|(n, t)| {
            vec![
                link(descriptor(i, StateSection::Transactions, n as u32)),
                cell(&t.app_id),
                Value::text(t.version.to_string()),
                timestamp(t.last_updated),
                checkpoint::origin(i, &t.origin),
            ]
        })
        .collect();
    Ok(page(
        "transactions",
        "Transactions",
        FILE,
        vec![
            facts(
                "Transactions",
                vec![
                    key("Transactions", Value::count(i.transactions.len() as u64))
                        .with_icon(COMMIT)
                        .with_detail("Latest per application"),
                ],
                true,
                BlockProvenance::DecoderNative,
            ),
            state_table(
                "Latest application transactions",
                vec![
                    column("entry", "Transaction", ValueKind::Link),
                    column("app", "Application ID", ValueKind::Text),
                    column("version", "Signed application version", ValueKind::Text),
                    column("updated", "Declared last updated", ValueKind::Timestamp),
                    column("origin", "Action origin", ValueKind::Link),
                ],
                rows,
                offset,
                i.transactions.len(),
                StateSection::Transactions,
                None,
            ),
        ],
    ))
}
fn domains(i: &DeltaInspection, offset: u32) -> Result<Page, AdapterFailure> {
    let offset = start(offset, i.domains.len(), "delta-domains")?;
    let rows = i
        .domains
        .iter()
        .enumerate()
        .skip(offset)
        .take(WINDOW)
        .map(|(n, d)| {
            vec![
                link(descriptor(i, StateSection::Domains, n as u32)),
                cell(&d.domain),
                Value::boolean(d.removed),
                link(value::descriptor(
                    i,
                    value::ValueRequest::DomainConfiguration {
                        entry: n as u32,
                        part: value::TextPart::Value,
                        offset: 0,
                    },
                )),
                checkpoint::origin(i, &d.origin),
            ]
        })
        .collect();
    let removed = i.domains.iter().filter(|d| d.removed).count();
    Ok(page(
        "domains",
        "Domain actions",
        FILE,
        vec![
            facts(
                "Domain actions",
                vec![
                    key("Domain actions", Value::count(i.domains.len() as u64))
                        .with_icon(COMMIT)
                        .with_detail("Latest per domain"),
                    key("Removed", Value::count(removed as u64))
                        .with_icon(COMMIT)
                        .with_detail("Domains whose latest action removes them"),
                ],
                true,
                BlockProvenance::DecoderNative,
            ),
            state_table(
                "Latest domain actions",
                vec![
                    column("entry", "Domain action", ValueKind::Link),
                    column("domain", "Domain", ValueKind::Text),
                    column("removed", "Removed", ValueKind::Boolean),
                    column("configuration", "Complete configuration", ValueKind::Link),
                    column("origin", "Action origin", ValueKind::Link),
                ],
                rows,
                offset,
                i.domains.len(),
                StateSection::Domains,
                None,
            ),
        ],
    ))
}
fn transaction(i: &DeltaInspection, entry: u32) -> Result<Page, AdapterFailure> {
    let t = i
        .transactions
        .get(entry as usize)
        .ok_or_else(|| failure("delta-transaction"))?;
    let d = descriptor(i, StateSection::Transactions, entry);
    let mut p = page(
        d.id,
        d.title,
        FILE,
        vec![
            facts(
                "Transaction",
                vec![
                    key("Application version", Value::text(t.version.to_string()))
                        .with_icon(COMMIT)
                        .with_detail("Signed, as declared"),
                    key("Last updated", timestamp(t.last_updated))
                        .with_icon(COMMIT)
                        .with_detail("Declared by the application"),
                ],
                true,
                BlockProvenance::SourceArtifact,
            ),
            properties(
                "Declared transaction",
                vec![
                    key("Application ID", cell(&t.app_id)),
                    key(
                        "Signed application version",
                        Value::text(t.version.to_string()),
                    ),
                    key("Declared last updated", timestamp(t.last_updated)),
                    key("Action origin", checkpoint::origin(i, &t.origin)),
                ],
                BlockProvenance::SourceArtifact,
            ),
        ],
    );
    p.actions.push(link(value::descriptor(
        i,
        value::ValueRequest::TransactionAppId { entry, offset: 0 },
    )));
    p.actions.push(checkpoint::origin(i, &t.origin));
    Ok(p)
}
fn domain(i: &DeltaInspection, entry: u32) -> Result<Page, AdapterFailure> {
    let d = i
        .domains
        .get(entry as usize)
        .ok_or_else(|| failure("delta-domain"))?;
    let descriptor = descriptor(i, StateSection::Domains, entry);
    let mut p = page(
        descriptor.id,
        descriptor.title,
        FILE,
        vec![
            facts(
                "Domain action",
                vec![
                    key(
                        "Configuration bytes",
                        byte_value(d.configuration.len() as u64),
                    )
                    .with_icon(COMMIT)
                    .with_detail("Declared by its latest action"),
                    key("Removed", Value::boolean(d.removed))
                        .with_icon(COMMIT)
                        .with_detail("By its latest action"),
                ],
                true,
                BlockProvenance::SourceArtifact,
            ),
            properties(
                "Declared domain action",
                vec![
                    key("Domain", cell(&d.domain)),
                    key("Removed", Value::boolean(d.removed)),
                    key(
                        "Configuration bytes",
                        byte_value(d.configuration.len() as u64),
                    ),
                    key("Action origin", checkpoint::origin(i, &d.origin)),
                ],
                BlockProvenance::SourceArtifact,
            ),
        ],
    );
    p.actions.push(link(value::descriptor(
        i,
        value::ValueRequest::DomainConfiguration {
            entry,
            part: value::TextPart::Value,
            offset: 0,
        },
    )));
    p.actions.push(checkpoint::origin(i, &d.origin));
    Ok(p)
}
fn declared_values(
    i: &DeltaInspection,
    partitions: &std::collections::BTreeMap<String, Option<String>>,
    tags: Option<&std::collections::BTreeMap<String, Option<String>>>,
    offset: usize,
    mut request: impl FnMut(bool, u32) -> value::ValueRequest,
) -> Vec<Vec<Value>> {
    partitions
        .iter()
        .map(|(n, v)| ("Partition", n, v))
        .chain(
            tags.into_iter()
                .flat_map(|tags| tags.iter())
                .map(|(n, v)| ("Tag", n, v)),
        )
        .enumerate()
        .skip(offset)
        .take(WINDOW)
        .map(|(n, (section, name, text))| {
            let tag = n >= partitions.len();
            let item = if tag { n - partitions.len() } else { n };
            vec![
                link(value::descriptor(i, request(tag, item as u32))),
                Value::text(section),
                cell(name),
                Value::text(if text.is_some() { "string" } else { "null" }),
                text.as_deref().map_or_else(|| Value::text("null"), cell),
            ]
        })
        .collect()
}
/// A declared-values page's figures: its partition values and tags.
fn values_figures(partitions: usize, tags: Option<usize>, icon: &str) -> Block {
    facts(
        "Declared values",
        vec![
            key("Partition values", Value::count(partitions as u64))
                .with_icon(SCHEMA)
                .with_detail("Declared by the action"),
            key(
                "Tags",
                tags.map_or_else(
                    || Value::absent("not declared or null"),
                    |tags| Value::count(tags as u64),
                ),
            )
            .with_icon(icon)
            .with_detail("Declared by the action"),
        ],
        true,
        BlockProvenance::SourceArtifact,
    )
}
fn declared_columns() -> Vec<TableColumn> {
    vec![
        column("value", "Complete value", ValueKind::Link),
        column("section", "Section", ValueKind::Text),
        column("name", "Name", ValueKind::Text),
        column("type", "Value type", ValueKind::Text),
        column("text", "Decoded value", ValueKind::Text),
    ]
}
fn file_fields(i: &DeltaInspection, entry: u32, offset: u32) -> Result<Page, AdapterFailure> {
    let f = i
        .active_files
        .get(entry as usize)
        .ok_or_else(|| failure("delta-file-values"))?;
    let total =
        f.partition_values.len() + f.tags.as_ref().map_or(0, std::collections::BTreeMap::len);
    let offset = start(offset, total, "delta-file-values")?;
    let rows = declared_values(
        i,
        &f.partition_values,
        f.tags.as_ref(),
        offset,
        |tag, item| {
            if tag {
                value::ValueRequest::FileTag {
                    file: entry,
                    entry: item,
                    part: value::TextPart::Value,
                    offset: 0,
                }
            } else {
                value::ValueRequest::FilePartition {
                    file: entry,
                    entry: item,
                    part: value::TextPart::Value,
                    offset: 0,
                }
            }
        },
    );
    let d = descriptor(i, StateSection::FileFields, entry);
    let mut p = page(
        d.id,
        d.title,
        DATA_FILE,
        vec![
            values_figures(
                f.partition_values.len(),
                f.tags.as_ref().map(std::collections::BTreeMap::len),
                DATA_FILE,
            ),
            state_table(
                "Declared partition values and tags",
                declared_columns(),
                rows,
                offset,
                total,
                StateSection::FileFields,
                Some(entry),
            ),
        ],
    );
    p.actions.push(link(file_descriptor(i, entry)));
    p.actions.push(checkpoint::origin(i, &f.origin));
    Ok(p)
}
fn tombstone(i: &DeltaInspection, entry: u32, offset: u32) -> Result<Page, AdapterFailure> {
    let t = i
        .tombstones
        .get(entry as usize)
        .ok_or_else(|| failure("delta-tombstone"))?;
    let total = t.partition_values.len() + t.tags.len();
    let offset = start(offset, total, "delta-tombstone-values")?;
    let rows = declared_values(
        i,
        &t.partition_values,
        Some(&t.tags),
        offset,
        |tag, item| {
            if tag {
                value::ValueRequest::TombstoneTag {
                    entry,
                    item,
                    part: value::TextPart::Value,
                    offset: 0,
                }
            } else {
                value::ValueRequest::TombstonePartition {
                    entry,
                    item,
                    part: value::TextPart::Value,
                    offset: 0,
                }
            }
        },
    );
    let d = descriptor(i, StateSection::Tombstones, entry);
    let mut p = page(
        d.id,
        d.title,
        TOMBSTONE,
        vec![
            facts(
                "Tombstone",
                vec![
                    key(
                        "Declared file bytes",
                        t.size
                            .map_or_else(|| Value::absent("not declared"), byte_value),
                    )
                    .with_icon(TOMBSTONE)
                    .with_detail("Of the removed file"),
                    key("Deleted at", timestamp(t.deletion_timestamp))
                        .with_icon(TOMBSTONE)
                        .with_detail("Declared by the Remove"),
                    key(
                        "Partition values",
                        Value::count(t.partition_values.len() as u64),
                    )
                    .with_icon(SCHEMA)
                    .with_detail("Declared by the Remove"),
                ],
                true,
                BlockProvenance::SourceArtifact,
            ),
            properties(
                "Declared Remove",
                vec![
                    key("Remove path", cell(&t.identity.path)),
                    key("Decoded local reference", cell(&t.relative_path)),
                    key(
                        "Declared deletion timestamp",
                        timestamp(t.deletion_timestamp),
                    ),
                    key(
                        "dataChange",
                        t.data_change
                            .map_or_else(|| Value::absent("not declared"), Value::boolean),
                    ),
                    key(
                        "Extended file metadata",
                        t.extended_file_metadata
                            .map_or_else(|| Value::absent("not declared"), Value::boolean),
                    ),
                    key(
                        "Declared file bytes",
                        t.size
                            .map_or_else(|| Value::absent("not declared"), byte_value),
                    ),
                    key(
                        "Declared physical records",
                        t.declared_records
                            .map_or_else(|| Value::absent("not declared"), exact_integer),
                    ),
                    key(
                        "Base row ID",
                        t.base_row_id
                            .map_or_else(|| Value::absent("not declared"), exact_integer),
                    ),
                    key(
                        "Default row commit version",
                        t.default_row_commit_version
                            .map_or_else(|| Value::absent("not declared"), exact_integer),
                    ),
                    key("Action origin", checkpoint::origin(i, &t.origin)),
                ],
                BlockProvenance::SourceArtifact,
            ),
            state_table(
                "Declared partition values and tags",
                declared_columns(),
                rows,
                offset,
                total,
                StateSection::Tombstones,
                Some(entry),
            ),
        ],
    );
    if let Some(dv) = &t.deletion_vector {
        p.blocks.push(properties(
            "Deletion vector declaration",
            vec![
                key(
                    "Storage",
                    Value::text(match dv.identity.storage {
                        prisena_delta::DeltaDvStorage::Inline => "inline",
                        prisena_delta::DeltaDvStorage::UuidRelative => "UUID-relative",
                    }),
                ),
                key("Declared identity", cell(&dv.identity.path_or_inline)),
                key(
                    "Offset",
                    dv.identity
                        .offset
                        .map_or_else(|| Value::absent("not declared"), exact_integer),
                ),
                key("Declared bytes", byte_value(dv.size_in_bytes)),
                key("Declared cardinality", exact_integer(dv.cardinality)),
                key("Payload", Value::absent("not read")),
            ],
            BlockProvenance::SourceArtifact,
        ));
        p.actions.push(link(value::descriptor(
            i,
            value::ValueRequest::TombstoneDeletionVector { entry, offset: 0 },
        )));
    }
    if t.stats_raw.is_some() {
        p.actions.push(link(value::descriptor(
            i,
            value::ValueRequest::TombstoneStats { entry, offset: 0 },
        )));
    }
    p.actions.push(checkpoint::origin(i, &t.origin));
    draw_cards(&mut p, TOMBSTONE);
    Ok(p)
}
