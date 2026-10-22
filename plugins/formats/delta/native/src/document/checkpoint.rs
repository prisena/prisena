//! Retained checkpoint recipe, checked physical facts and original member bytes.
use super::*;
use prisena_delta::{
    DeltaCheckpointEncoding, DeltaCheckpointFormat, DeltaCheckpointInstance, DeltaCheckpointMember,
    DeltaCheckpointMemberRole,
};
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CheckpointRequest {
    #[serde(default)]
    pub member: Option<u32>,
    #[serde(default)]
    pub offset: u32,
    #[serde(default)]
    pub json: bool,
}

pub(super) fn member(
    i: &DeltaInspection,
    ordinal: u32,
) -> Result<&DeltaCheckpointMember, AdapterFailure> {
    let base = i
        .recipe
        .base
        .as_ref()
        .ok_or_else(|| failure("delta-checkpoint"))?;
    base.members
        .iter()
        .chain(&base.sidecars)
        .nth(ordinal as usize)
        .ok_or_else(|| failure("delta-checkpoint-member"))
}
pub(super) fn descriptor(ordinal: u32) -> PageDescriptor {
    super::descriptor(
        format!("checkpoint-member-{ordinal}"),
        format!("Checkpoint member #{ordinal}"),
        FILE,
        "checkpoint",
        json!({"member":ordinal}),
    )
}
fn json_descriptor(member: u32, offset: usize) -> PageDescriptor {
    super::descriptor(
        format!("checkpoint-json-{member}-{offset}"),
        format!("Checkpoint member #{member} JSON · byte {offset}"),
        FILE,
        "checkpoint",
        json!({"member":member,"json":true,"offset":offset}),
    )
}
pub(super) fn base_link() -> Value {
    link(super::descriptor(
        "checkpoint",
        "Checkpoint base",
        FILE,
        "checkpoint",
        json!({}),
    ))
}
pub(super) fn origin(origin: &prisena_delta::DeltaActionOrigin) -> Value {
    match origin {
        prisena_delta::DeltaActionOrigin::Json { version, line } => Value::icon_link(
            format!("JSON Version {version} · line {line}"),
            LinkTarget::DeferredPage {
                page: Box::new(raw_descriptor("log", 0, None, Some(*version))),
            },
            FILE,
        ),
        prisena_delta::DeltaActionOrigin::Checkpoint {
            version,
            member,
            row,
        } => Value::icon_link(
            format!("Checkpoint Version {version} · member #{member} · row {row}"),
            LinkTarget::DeferredPage {
                page: Box::new(descriptor(*member as u32)),
            },
            FILE,
        ),
    }
}
pub(super) fn source_action(i: &DeltaInspection, p: &mut Page, metadata: bool) {
    if let Some(version) = latest_action(i, metadata) {
        add_log_action(p, Some(version));
    } else if i.recipe.base.is_some() {
        p.actions.push(base_link());
    }
}
pub(crate) fn checkpoint(
    i: &DeltaInspection,
    request: CheckpointRequest,
) -> Result<Page, AdapterFailure> {
    match (request.member, request.json) {
        (None, false) => overview(i, request.offset),
        (Some(ordinal), false) => detail(i, ordinal, request.offset),
        (Some(ordinal), true) => original_json(i, ordinal, request.offset),
        (None, true) => Err(failure("delta-checkpoint-request")),
    }
}
fn overview(i: &DeltaInspection, offset: u32) -> Result<Page, AdapterFailure> {
    let Some(base) = &i.recipe.base else {
        if offset != 0 {
            return Err(failure("delta-checkpoint"));
        }
        return Ok(page(
            "checkpoint",
            "Checkpoint base",
            FILE,
            vec![facts(
                "Replay base",
                vec![key(
                    "Checkpoint",
                    Value::absent("complete JSON history selected"),
                )],
                false,
                BlockProvenance::DecoderNative,
            )],
        ));
    };
    let total = base.members.len() + base.sidecars.len();
    let offset = start(offset, total, "delta-checkpoint")?;
    let rows = base
        .members
        .iter()
        .chain(&base.sidecars)
        .enumerate()
        .skip(offset)
        .take(WINDOW)
        .map(|(n, m)| {
            vec![
                link(descriptor(n as u32)),
                cell(&m.relative_path),
                Value::text(role(m.role)),
                Value::text(encoding(m.encoding)),
                m.part.map_or_else(
                    || Value::absent("not a multipart member"),
                    |v| Value::count(v.into()),
                ),
                byte_value(m.bytes.len() as u64),
                Value::count(m.action_count as u64),
            ]
        })
        .collect();
    let instance = match &base.instance {
        DeltaCheckpointInstance::Classic => "Classic".into(),
        DeltaCheckpointInstance::Multipart { parts } => format!("Multipart · {parts} parts"),
        DeltaCheckpointInstance::Uuid { filename } => filename.clone(),
    };
    let mut p = page(
        "checkpoint",
        "Checkpoint base",
        FILE,
        vec![
            properties(
                "Selected checkpoint",
                vec![
                    key("Checkpoint version", exact_integer(base.version)),
                    key("Instance", cell(&instance)),
                    key(
                        "Format",
                        Value::text(match base.format {
                            DeltaCheckpointFormat::V1 => "V1",
                            DeltaCheckpointFormat::V2Json => "V2 JSON",
                            DeltaCheckpointFormat::V2Parquet => "V2 Parquet",
                        }),
                    ),
                    key(
                        "Root / part members",
                        Value::count(base.members.len() as u64),
                    ),
                    key("Sidecar members", Value::count(base.sidecars.len() as u64)),
                ],
                BlockProvenance::DecoderNative,
            ),
            table(
                "Captured checkpoint members",
                vec![
                    column("member", "Member", ValueKind::Link),
                    column("path", "Relative member path", ValueKind::Text),
                    column("role", "Role", ValueKind::Text),
                    column("encoding", "Encoding", ValueKind::Text),
                    column("part", "Part ordinal", ValueKind::Number),
                    column("bytes", "Captured bytes", ValueKind::Bytes),
                    column("actions", "Action records", ValueKind::Number),
                ],
                rows,
                offset,
                total,
                "checkpoint",
            ),
            warning(
                "Checkpoint action records describe an unordered state base, not historical commits. Member and row ordinals are zero-based; multipart part ordinals are one-based. Only the actual JSON tail supplies commit history and original Add versions.",
                "Checkpoint scope",
            ),
        ],
    );
    if let Some(metadata) = &base.checkpoint_metadata {
        p.blocks.push(facts(
            "Declared checkpoint metadata",
            vec![
                key("Declared version", exact_integer(metadata.version)),
                key("Declared tags", Value::count(metadata.tags.len() as u64)),
            ],
            false,
            BlockProvenance::SourceArtifact,
        ));
    }
    Ok(p)
}
fn role(role: DeltaCheckpointMemberRole) -> &'static str {
    match role {
        DeltaCheckpointMemberRole::Root => "Root",
        DeltaCheckpointMemberRole::Part => "Part",
        DeltaCheckpointMemberRole::Sidecar => "Sidecar",
    }
}
fn encoding(encoding: DeltaCheckpointEncoding) -> &'static str {
    match encoding {
        DeltaCheckpointEncoding::Json => "JSON",
        DeltaCheckpointEncoding::Parquet => "Parquet",
    }
}
fn detail(i: &DeltaInspection, ordinal: u32, offset: u32) -> Result<Page, AdapterFailure> {
    let m = member(i, ordinal)?;
    let offset = start(
        offset,
        m.unprojected_fields.len(),
        "delta-checkpoint-fields",
    )?;
    let rows = m
        .unprojected_fields
        .iter()
        .enumerate()
        .skip(offset)
        .take(WINDOW)
        .map(|(entry, field)| {
            vec![
                link(super::value::descriptor(
                    super::value::ValueRequest::UnprojectedField {
                        member: ordinal,
                        entry: entry as u32,
                        offset: 0,
                    },
                )),
                cell(field),
            ]
        })
        .collect();
    let mut fields = table(
        "Unprojected Parquet field paths",
        vec![
            column("value", "Full field path", ValueKind::Link),
            column("path", "Path", ValueKind::Text),
        ],
        rows,
        offset,
        m.unprojected_fields.len(),
        "checkpoint",
    );
    if let Block::Table {
        more,
        previous,
        provenance,
        ..
    } = &mut fields
    {
        let next = offset.saturating_add(WINDOW);
        *more = (next < m.unprojected_fields.len())
            .then(|| operation("checkpoint", json!({"member":ordinal,"offset":next})));
        *previous = (offset > 0).then(|| {
            operation(
                "checkpoint",
                json!({"member":ordinal,"offset":offset.saturating_sub(WINDOW)}),
            )
        });
        *provenance = Some(BlockProvenance::DecoderNative);
    }
    let mut blocks = vec![
        properties(
            "Captured member",
            vec![
                key("Relative path", cell(&m.relative_path)),
                key("Captured bytes", byte_value(m.bytes.len() as u64)),
            ],
            BlockProvenance::ObservedRead,
        ),
        facts(
            "Member recipe",
            vec![
                key("Member ordinal", Value::count(ordinal.into())),
                key("Role", Value::text(role(m.role))),
                key("Encoding", Value::text(encoding(m.encoding))),
                key(
                    "Part ordinal",
                    m.part.map_or_else(
                        || Value::absent("not a multipart member"),
                        |part| Value::count(part.into()),
                    ),
                ),
                key("Recipe member bytes", byte_value(m.declared_size)),
                key(
                    "Captured action records",
                    Value::count(m.action_count as u64),
                ),
            ],
            false,
            BlockProvenance::DecoderNative,
        ),
    ];
    if let Some(stats) = &m.physical_stats {
        blocks.push(facts(
            "Checked physical read",
            vec![
                key("Rows", Value::count(stats.rows as u64)),
                key("Batches", Value::count(stats.batches as u64)),
                key("Row Groups", Value::count(stats.row_groups as u64)),
                key("Column Chunks", Value::count(stats.column_chunks as u64)),
                key("Pages", Value::count(stats.pages as u64)),
                key(
                    "Physical values",
                    Value::count(stats.physical_values as u64),
                ),
                key(
                    "Decoded payload and header bytes",
                    byte_value(stats.decoded_bytes),
                ),
                key("Dictionary bytes", byte_value(stats.dictionary_bytes)),
                key(
                    "Expanded binary bytes",
                    byte_value(stats.expanded_binary_bytes),
                ),
                key("Work steps", Value::count(stats.work_steps as u64)),
                key(
                    "Physical working allowance",
                    byte_value(stats.peak_working_bytes_upper_bound),
                ),
            ],
            false,
            BlockProvenance::DecoderNative,
        ));
    }
    blocks.push(fields);
    if let Some(base) = &i.recipe.base
        && let Some(sidecar) = (ordinal as usize).checked_sub(base.members.len())
        && let Some(declaration) = base.sidecar_declarations.get(sidecar)
    {
        blocks.push(facts(
            "Declared sidecar",
            vec![
                key("Sidecar reference", cell(&declaration.raw_path)),
                key(
                    "Resolved relative reference",
                    cell(&declaration.relative_path),
                ),
                key(
                    "Declared sidecar bytes",
                    byte_value(declaration.size_in_bytes),
                ),
                key(
                    "Declared modification timestamp",
                    timestamp(declaration.modification_time),
                ),
                key("Declared tags", Value::count(declaration.tags.len() as u64)),
            ],
            false,
            BlockProvenance::SourceArtifact,
        ));
        blocks.push(warning("Sidecar tags are available in the Metadata catalog with complete name/value access. The declared modification timestamp is evidence from the selected manifest, not the filesystem witness used for source identity.", "Sidecar declaration"));
    }
    blocks.push(source_bytes::block(
        i,
        &BytesRequest::Checkpoint { member: ordinal },
        "Captured member bytes",
    )?);
    blocks.push(warning("Bytes are the complete immutable member captured at Open, with no new source read. Parquet rows are decoded declarations, not original JSON. Unprojected paths were structurally admitted but their values were not read. Physical working allowance is a component bound, not RSS and not the joint Delta peak.", "Member coverage"));
    let mut p = page(
        format!("checkpoint-member-{ordinal}"),
        format!("Checkpoint member #{ordinal}"),
        FILE,
        blocks,
    );
    if m.encoding == DeltaCheckpointEncoding::Json {
        p.actions.push(link(json_descriptor(ordinal, 0)));
    }
    Ok(p)
}
fn original_json(i: &DeltaInspection, ordinal: u32, offset: u32) -> Result<Page, AdapterFailure> {
    let m = member(i, ordinal)?;
    if m.encoding != DeltaCheckpointEncoding::Json {
        return Err(failure("delta-checkpoint-json"));
    }
    let text = std::str::from_utf8(&m.bytes).map_err(|_| failure("delta-checkpoint-json"))?;
    let (start, end, previous) = json_window(text, offset)?;
    let displayable = source_bytes::text_representable(&text[start..end]);
    let representation = if displayable {
        Block::Code {
            title: Some(format!("UTF-8 bytes {start}–{end}")),
            language: "json".into(),
            text: text[start..end].into(),
            tool: None,
            icon: Some(FILE.into()),
            tone: None,
            provenance: Some(BlockProvenance::SourceArtifact),
        }
    } else {
        source_bytes::block(
            i,
            &BytesRequest::Checkpoint { member: ordinal },
            "Original captured member bytes",
        )?
    };
    let d = json_descriptor(ordinal, start);
    let mut p = page(
        d.id,
        d.title,
        FILE,
        vec![
            facts(
                "Original JSON coordinates",
                vec![
                    key("Total bytes", byte_value(text.len() as u64)),
                    key("Byte offset", byte_value(start as u64)),
                    key("Window bytes", byte_value((end - start) as u64)),
                ],
                true,
                BlockProvenance::DecoderNative,
            ),
            representation,
            warning(
                "This is the original captured JSON checkpoint member. Windows can start or end inside JSON syntax; this is state-base evidence rather than a historical JSON commit.",
                "Source representation",
            ),
        ],
    );
    if !displayable {
        p.blocks.push(warning(
            "This original JSON text window contains control characters that the Document text surface cannot represent. The Bytes view preserves the complete captured member unchanged; no rewritten JSON or synthetic Parquet representation is substituted.",
            "Text representation",
        ));
    }
    if end < text.len() {
        p.actions.push(link(json_descriptor(ordinal, end)));
    }
    if let Some(previous) = previous {
        p.actions.push(link(json_descriptor(ordinal, previous)));
    }
    Ok(p)
}
