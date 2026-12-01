//! Complete decoded strings and rendered retained values, never synthetic source JSON.
use super::*;
use prisena_delta::{DeltaActionOrigin, DeltaJsonValue};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum TextPart {
    Name,
    #[default]
    Value,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "subject", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum ValueRequest {
    Metadata {
        entry: u32,
        #[serde(default)]
        part: TextPart,
        #[serde(default)]
        offset: u32,
    },
    FilePartition {
        file: u32,
        entry: u32,
        #[serde(default)]
        part: TextPart,
        #[serde(default)]
        offset: u32,
    },
    FileTag {
        file: u32,
        entry: u32,
        #[serde(default)]
        part: TextPart,
        #[serde(default)]
        offset: u32,
    },
    FileDeletionVector {
        file: u32,
        #[serde(default)]
        offset: u32,
    },
    TombstonePartition {
        entry: u32,
        item: u32,
        #[serde(default)]
        part: TextPart,
        #[serde(default)]
        offset: u32,
    },
    TombstoneTag {
        entry: u32,
        item: u32,
        #[serde(default)]
        part: TextPart,
        #[serde(default)]
        offset: u32,
    },
    TombstoneStats {
        entry: u32,
        #[serde(default)]
        offset: u32,
    },
    TombstoneDeletionVector {
        entry: u32,
        #[serde(default)]
        offset: u32,
    },
    TransactionAppId {
        entry: u32,
        #[serde(default)]
        offset: u32,
    },
    DomainConfiguration {
        entry: u32,
        #[serde(default)]
        part: TextPart,
        #[serde(default)]
        offset: u32,
    },
    UnprojectedField {
        member: u32,
        entry: u32,
        #[serde(default)]
        offset: u32,
    },
}
impl ValueRequest {
    /// The trail of the page whose value this window reads.
    fn parent(&self, i: &DeltaInspection) -> Vec<Breadcrumb> {
        // Each entry crumb reads as the entry's page is titled (D22).
        let entry_of = |listing: &str, title: String, icon: &str| {
            vec![
                Breadcrumb::with_icon(listing, icon),
                Breadcrumb::with_icon(title, icon),
            ]
        };
        let state = |section, entry| super::state::entry_title(i, section, entry);
        match *self {
            Self::Metadata { .. } => vec![Breadcrumb::with_icon("Metadata", FILE)],
            Self::FilePartition { file, .. }
            | Self::FileTag { file, .. }
            | Self::FileDeletionVector { file, .. } => super::file_trail(i, file),
            Self::TombstonePartition { entry, .. }
            | Self::TombstoneTag { entry, .. }
            | Self::TombstoneStats { entry, .. }
            | Self::TombstoneDeletionVector { entry, .. } => entry_of(
                "Tombstones",
                state(super::state::StateSection::Tombstones, entry),
                TOMBSTONE,
            ),
            Self::TransactionAppId { entry, .. } => entry_of(
                "Transactions",
                state(super::state::StateSection::Transactions, entry),
                FILE,
            ),
            Self::DomainConfiguration { entry, .. } => entry_of(
                "Domain actions",
                state(super::state::StateSection::Domains, entry),
                FILE,
            ),
            Self::UnprojectedField { member, .. } => entry_of(
                "Checkpoint base",
                format!("Checkpoint member #{member}"),
                FILE,
            ),
        }
    }
    fn coordinates(&self) -> (String, String, u32) {
        let part = |part: TextPart| match part {
            TextPart::Name => "name",
            TextPart::Value => "value",
        };
        match self {
            Self::Metadata {
                entry,
                part: p,
                offset,
            } => (
                format!("metadata-{entry}-{}", part(*p)),
                format!("Metadata {} #{entry}", part(*p)),
                *offset,
            ),
            Self::FilePartition {
                file,
                entry,
                part: p,
                offset,
            } => (
                format!("file-{file}-partition-{entry}-{}", part(*p)),
                format!("File #{file} partition {}", part(*p)),
                *offset,
            ),
            Self::FileTag {
                file,
                entry,
                part: p,
                offset,
            } => (
                format!("file-{file}-tag-{entry}-{}", part(*p)),
                format!("File #{file} tag {}", part(*p)),
                *offset,
            ),
            Self::FileDeletionVector { file, offset } => (
                format!("file-{file}-dv"),
                format!("File #{file} DV identity"),
                *offset,
            ),
            Self::TombstonePartition {
                entry,
                item,
                part: p,
                offset,
            } => (
                format!("tombstone-{entry}-partition-{item}-{}", part(*p)),
                format!("Tombstone #{entry} partition {}", part(*p)),
                *offset,
            ),
            Self::TombstoneTag {
                entry,
                item,
                part: p,
                offset,
            } => (
                format!("tombstone-{entry}-tag-{item}-{}", part(*p)),
                format!("Tombstone #{entry} tag {}", part(*p)),
                *offset,
            ),
            Self::TombstoneStats { entry, offset } => (
                format!("tombstone-{entry}-stats"),
                format!("Tombstone #{entry} stats string"),
                *offset,
            ),
            Self::TombstoneDeletionVector { entry, offset } => (
                format!("tombstone-{entry}-dv"),
                format!("Tombstone #{entry} DV identity"),
                *offset,
            ),
            Self::TransactionAppId { entry, offset } => (
                format!("transaction-{entry}-app"),
                format!("Transaction #{entry} application ID"),
                *offset,
            ),
            Self::DomainConfiguration {
                entry,
                part: p,
                offset,
            } => (
                format!("domain-{entry}-{}", part(*p)),
                format!("Domain #{entry} {}", part(*p)),
                *offset,
            ),
            Self::UnprojectedField {
                member,
                entry,
                offset,
            } => (
                format!("member-{member}-field-{entry}"),
                format!("Member #{member} unprojected field #{entry}"),
                *offset,
            ),
        }
    }
    fn with_offset(&self, next: u32) -> Self {
        let mut request = self.clone();
        match &mut request {
            Self::Metadata { offset, .. }
            | Self::FilePartition { offset, .. }
            | Self::FileTag { offset, .. }
            | Self::FileDeletionVector { offset, .. }
            | Self::TombstonePartition { offset, .. }
            | Self::TombstoneTag { offset, .. }
            | Self::TombstoneStats { offset, .. }
            | Self::TombstoneDeletionVector { offset, .. }
            | Self::TransactionAppId { offset, .. }
            | Self::DomainConfiguration { offset, .. }
            | Self::UnprojectedField { offset, .. } => *offset = next,
        }
        request
    }
    fn other_part(&self) -> Option<Self> {
        let mut request = self.with_offset(0);
        let target = match &mut request {
            Self::Metadata { part, .. }
            | Self::FilePartition { part, .. }
            | Self::FileTag { part, .. }
            | Self::TombstonePartition { part, .. }
            | Self::TombstoneTag { part, .. }
            | Self::DomainConfiguration { part, .. } => part,
            _ => return None,
        };
        *target = match target {
            TextPart::Name => TextPart::Value,
            TextPart::Value => TextPart::Name,
        };
        Some(request)
    }
}
pub(super) fn descriptor(i: &DeltaInspection, request: ValueRequest) -> PageDescriptor {
    let (id, title, offset) = request.coordinates();
    let mut trail = request.parent(i);
    let mut d = super::descriptor(
        format!("value-{id}-{offset}"),
        format!("{title} · byte {offset}"),
        FILE,
        "value",
        json!(request),
    );
    trail.push(Breadcrumb::with_icon(d.title.clone(), FILE));
    d.kind = Some("Declared value".into());
    d.breadcrumbs = trail;
    d
}
#[derive(Clone, Copy)]
pub(super) enum MetadataOrigin {
    Metadata,
    Protocol,
    Checkpoint,
}
pub(super) enum MetadataValue<'a> {
    String(&'a str),
    Nullable(Option<&'a str>),
    Json(&'a DeltaJsonValue),
}
pub(super) struct MetadataEntry<'a> {
    pub section: Cow<'a, str>,
    pub name: Cow<'a, str>,
    pub value: MetadataValue<'a>,
    pub origin: MetadataOrigin,
}
impl MetadataValue<'_> {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::String(_) | Self::Nullable(Some(_)) => "string",
            Self::Nullable(None) => "null",
            Self::Json(v) => json_type(v),
        }
    }
    pub fn cell(&self) -> Value {
        match self {
            Self::String(v) | Self::Nullable(Some(v)) => cell(v),
            Self::Nullable(None) => Value::text("null"),
            Self::Json(v) => json_cell(v),
        }
    }
}
pub(super) fn metadata_total(i: &DeltaInspection) -> usize {
    i.metadata.configuration.len()
        + i.metadata.format_options.len()
        + i.metadata.partition_columns.len()
        + i.protocol.reader_features.len()
        + i.protocol.writer_features.len()
        + i.recipe.base.as_ref().map_or(0, |base| {
            base.checkpoint_metadata
                .as_ref()
                .map_or(0, |m| m.tags.len())
                + base
                    .sidecar_declarations
                    .iter()
                    .map(|s| s.tags.len())
                    .sum::<usize>()
        })
}
pub(super) fn metadata_entry(i: &DeltaInspection, ordinal: usize) -> Option<MetadataEntry<'_>> {
    let mut n = ordinal;
    if n < i.metadata.configuration.len() {
        let (k, v) = i.metadata.configuration.iter().nth(n)?;
        return Some(MetadataEntry {
            section: "Configuration".into(),
            name: k.as_str().into(),
            value: MetadataValue::Nullable(v.as_deref()),
            origin: MetadataOrigin::Metadata,
        });
    }
    n -= i.metadata.configuration.len();
    if n < i.metadata.format_options.len() {
        let (k, v) = i.metadata.format_options.iter().nth(n)?;
        return Some(MetadataEntry {
            section: "Format option".into(),
            name: k.as_str().into(),
            value: MetadataValue::Json(v),
            origin: MetadataOrigin::Metadata,
        });
    }
    n -= i.metadata.format_options.len();
    if n < i.metadata.partition_columns.len() {
        return Some(MetadataEntry {
            section: "Partition column".into(),
            name: n.to_string().into(),
            value: MetadataValue::String(&i.metadata.partition_columns[n]),
            origin: MetadataOrigin::Metadata,
        });
    }
    n -= i.metadata.partition_columns.len();
    if n < i.protocol.reader_features.len() {
        return Some(MetadataEntry {
            section: "Reader feature".into(),
            name: n.to_string().into(),
            value: MetadataValue::String(&i.protocol.reader_features[n]),
            origin: MetadataOrigin::Protocol,
        });
    }
    n -= i.protocol.reader_features.len();
    if n < i.protocol.writer_features.len() {
        return Some(MetadataEntry {
            section: "Writer feature".into(),
            name: n.to_string().into(),
            value: MetadataValue::String(&i.protocol.writer_features[n]),
            origin: MetadataOrigin::Protocol,
        });
    }
    n -= i.protocol.writer_features.len();
    let base = i.recipe.base.as_ref()?;
    if let Some(m) = &base.checkpoint_metadata {
        if n < m.tags.len() {
            let (k, v) = m.tags.iter().nth(n)?;
            return Some(MetadataEntry {
                section: "Checkpoint tag".into(),
                name: k.as_str().into(),
                value: MetadataValue::Nullable(v.as_deref()),
                origin: MetadataOrigin::Checkpoint,
            });
        }
        n -= m.tags.len();
    }
    for (sidecar, declaration) in base.sidecar_declarations.iter().enumerate() {
        if n < declaration.tags.len() {
            let (k, v) = declaration.tags.iter().nth(n)?;
            return Some(MetadataEntry {
                section: format!("Sidecar #{sidecar} tag").into(),
                name: k.as_str().into(),
                value: MetadataValue::Nullable(v.as_deref()),
                origin: MetadataOrigin::Checkpoint,
            });
        }
        n -= declaration.tags.len();
    }
    None
}
pub(super) fn metadata_source(i: &DeltaInspection, origin: MetadataOrigin) -> Value {
    let metadata = match origin {
        MetadataOrigin::Metadata => true,
        MetadataOrigin::Protocol => false,
        MetadataOrigin::Checkpoint => return checkpoint::base_link(),
    };
    latest_action(i, metadata).map_or_else(
        || {
            if i.recipe.base.is_some() {
                checkpoint::base_link()
            } else {
                Value::absent("source action not retained")
            }
        },
        |version| link(raw_descriptor(i, "log", 0, None, Some(version))),
    )
}
fn map_text<'a>(
    map: &'a std::collections::BTreeMap<String, Option<String>>,
    entry: u32,
    part: TextPart,
) -> Result<(Cow<'a, str>, &'static str), AdapterFailure> {
    let (name, value) = map
        .iter()
        .nth(entry as usize)
        .ok_or_else(|| failure("delta-value-entry"))?;
    Ok(match part {
        TextPart::Name => (Cow::Borrowed(name), "string"),
        TextPart::Value => (
            Cow::Borrowed(value.as_deref().unwrap_or("null")),
            if value.is_some() { "string" } else { "null" },
        ),
    })
}
/// serde writes through a fixed-size UTF-8 grid. Escaping a retained control
/// character must not allocate a whole expanded copy of a large string.
struct EscapedWindow {
    requested: usize,
    start: usize,
    total: usize,
    previous: Option<usize>,
    requested_previous: Option<usize>,
    found: bool,
    bytes: [u8; 4],
    pending: usize,
    text: String,
}
impl EscapedWindow {
    fn new(requested: usize) -> Self {
        Self {
            requested,
            start: 0,
            total: 0,
            previous: None,
            requested_previous: None,
            found: requested == 0,
            bytes: [0; 4],
            pending: 0,
            text: String::with_capacity(MAX_CODE_BYTES),
        }
    }
    fn character(&mut self, ch: char) -> std::io::Result<()> {
        let length = ch.len_utf8();
        if self.total - self.start + length > MAX_CODE_BYTES {
            self.previous = Some(self.start);
            self.start = self.total;
            if self.start == self.requested {
                self.found = true;
                self.requested_previous = self.previous;
            }
        }
        self.total = self
            .total
            .checked_add(length)
            .ok_or_else(|| std::io::Error::other("value representation length overflow"))?;
        if self.start == self.requested {
            self.text.push(ch);
        }
        Ok(())
    }
}
impl std::io::Write for EscapedWindow {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        for &byte in bytes {
            if self.pending == self.bytes.len() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "invalid rendered UTF-8",
                ));
            }
            self.bytes[self.pending] = byte;
            self.pending += 1;
            match std::str::from_utf8(&self.bytes[..self.pending]) {
                Ok(text) => {
                    let ch = text.chars().next().ok_or_else(|| {
                        std::io::Error::new(std::io::ErrorKind::InvalidData, "empty rendered UTF-8")
                    })?;
                    self.character(ch)?;
                    self.pending = 0;
                }
                Err(error) if error.error_len().is_none() => {}
                Err(_) => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "invalid rendered UTF-8",
                    ));
                }
            }
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
pub(super) fn escaped_window(
    text: &str,
    offset: u32,
) -> Result<(String, usize, Option<usize>), AdapterFailure> {
    use std::io::Write;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut writer = EscapedWindow::new(offset as usize);
    let render = (|| -> std::io::Result<()> {
        writer.write_all(b"\"")?;
        for ch in text.chars() {
            match ch {
                '"' => writer.write_all(b"\\\"")?,
                '\\' => writer.write_all(b"\\\\")?,
                ch if ch.is_control() => {
                    let code = ch as u32;
                    let escaped = [
                        b'\\',
                        b'u',
                        HEX[((code >> 12) & 15) as usize],
                        HEX[((code >> 8) & 15) as usize],
                        HEX[((code >> 4) & 15) as usize],
                        HEX[(code & 15) as usize],
                    ];
                    writer.write_all(&escaped)?;
                }
                ch => {
                    let mut bytes = [0; 4];
                    writer.write_all(ch.encode_utf8(&mut bytes).as_bytes())?;
                }
            }
        }
        writer.write_all(b"\"")
    })();
    render.map_err(|_| failure("delta-value-representation"))?;
    if !writer.found || writer.pending != 0 {
        return Err(failure("delta-value-window"));
    }
    Ok((writer.text, writer.total, writer.requested_previous))
}

pub(crate) fn value(i: &DeltaInspection, request: ValueRequest) -> Result<Page, AdapterFailure> {
    let mut origin: Option<&DeltaActionOrigin> = None;
    let mut metadata_origin = None;
    let mut member_origin = None;
    let (text, source_value_type): (Cow<'_, str>, &'static str) = match &request {
        ValueRequest::Metadata { entry, part, .. } => {
            let field = metadata_entry(i, *entry as usize)
                .ok_or_else(|| failure("delta-value-metadata"))?;
            metadata_origin = Some(field.origin);
            let source_value_type = match part {
                TextPart::Name => "string",
                TextPart::Value => field.value.kind(),
            };
            let text = match part {
                TextPart::Name => field.name,
                TextPart::Value => match field.value {
                    MetadataValue::String(s) => Cow::Borrowed(s),
                    MetadataValue::Nullable(s) => Cow::Borrowed(s.unwrap_or("null")),
                    MetadataValue::Json(s) => match &**s {
                        Json::String(s) => Cow::Borrowed(s.as_str()),
                        _ => Cow::Owned(
                            serde_json::to_string(s).map_err(|_| failure("delta-value"))?,
                        ),
                    },
                },
            };
            (text, source_value_type)
        }
        ValueRequest::FilePartition {
            file, entry, part, ..
        }
        | ValueRequest::FileTag {
            file, entry, part, ..
        } => {
            let f = i
                .active_files
                .get(*file as usize)
                .ok_or_else(|| failure("delta-value-file"))?;
            origin = Some(&f.origin);
            map_text(
                if matches!(&request, ValueRequest::FilePartition { .. }) {
                    &f.partition_values
                } else {
                    f.tags
                        .as_ref()
                        .ok_or_else(|| failure("delta-value-file-tag-absent"))?
                },
                *entry,
                *part,
            )?
        }
        ValueRequest::FileDeletionVector { file, .. } => {
            let f = i
                .active_files
                .get(*file as usize)
                .ok_or_else(|| failure("delta-value-file"))?;
            origin = Some(&f.origin);
            (
                Cow::Borrowed(
                    &f.deletion_vector
                        .as_ref()
                        .ok_or_else(|| failure("delta-value-dv"))?
                        .identity
                        .path_or_inline,
                ),
                "string",
            )
        }
        ValueRequest::TombstonePartition {
            entry, item, part, ..
        }
        | ValueRequest::TombstoneTag {
            entry, item, part, ..
        } => {
            let f = i
                .tombstones
                .get(*entry as usize)
                .ok_or_else(|| failure("delta-value-tombstone"))?;
            origin = Some(&f.origin);
            map_text(
                if matches!(&request, ValueRequest::TombstonePartition { .. }) {
                    &f.partition_values
                } else {
                    &f.tags
                },
                *item,
                *part,
            )?
        }
        ValueRequest::TombstoneStats { entry, .. } => {
            let f = i
                .tombstones
                .get(*entry as usize)
                .ok_or_else(|| failure("delta-value-tombstone"))?;
            origin = Some(&f.origin);
            (
                Cow::Borrowed(
                    f.stats_raw
                        .as_deref()
                        .ok_or_else(|| failure("delta-value-stats"))?,
                ),
                "string",
            )
        }
        ValueRequest::TombstoneDeletionVector { entry, .. } => {
            let f = i
                .tombstones
                .get(*entry as usize)
                .ok_or_else(|| failure("delta-value-tombstone"))?;
            origin = Some(&f.origin);
            (
                Cow::Borrowed(
                    &f.deletion_vector
                        .as_ref()
                        .ok_or_else(|| failure("delta-value-dv"))?
                        .identity
                        .path_or_inline,
                ),
                "string",
            )
        }
        ValueRequest::TransactionAppId { entry, .. } => {
            let t = i
                .transactions
                .get(*entry as usize)
                .ok_or_else(|| failure("delta-value-transaction"))?;
            origin = Some(&t.origin);
            (Cow::Borrowed(&t.app_id), "string")
        }
        ValueRequest::DomainConfiguration { entry, part, .. } => {
            let d = i
                .domains
                .get(*entry as usize)
                .ok_or_else(|| failure("delta-value-domain"))?;
            origin = Some(&d.origin);
            (
                Cow::Borrowed(match part {
                    TextPart::Name => &d.domain,
                    TextPart::Value => &d.configuration,
                }),
                "string",
            )
        }
        ValueRequest::UnprojectedField { member, entry, .. } => {
            member_origin = Some(*member);
            (
                Cow::Borrowed(
                    checkpoint::member(i, *member)?
                        .unprojected_fields
                        .get(*entry as usize)
                        .ok_or_else(|| failure("delta-value-field"))?,
                ),
                "string",
            )
        }
    };
    let (_, _, offset) = request.coordinates();
    let escaped = text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'));
    let (window, total, previous) = if escaped {
        let (window, total, previous) = escaped_window(&text, offset)?;
        (Cow::Owned(window), total, previous)
    } else {
        let (start, end, previous) = json_window(&text, offset)?;
        (Cow::Borrowed(&text[start..end]), text.len(), previous)
    };
    let start = offset as usize;
    let end = start + window.len();
    let mut d = descriptor(i, request.clone());
    let (kind, trail) = (d.kind.take(), std::mem::take(&mut d.breadcrumbs));
    let mut p = page(
        d.id,
        d.title,
        FILE,
        vec![
            facts(
                "Retained value coordinates",
                vec![
                    key("Source value type", Value::text(source_value_type)),
                    key("Total representation UTF-8 bytes", byte_value(total as u64)),
                    key("Byte offset", byte_value(start as u64)),
                    key("Window bytes", byte_value((end - start) as u64)),
                ],
                true,
                BlockProvenance::DecoderNative,
            ),
            Block::Code {
                title: Some(format!("Retained representation UTF-8 bytes {start}–{end}")),
                language: "text".into(),
                text: window.into_owned(),
                tool: None,
                icon: Some(FILE.into()),
                tone: None,
                provenance: Some(BlockProvenance::DecoderNative),
            },
        ],
    );
    if end < total {
        p.actions
            .push(link(descriptor(i, request.with_offset(end as u32))));
    }
    if let Some(previous) = previous {
        p.actions
            .push(link(descriptor(i, request.with_offset(previous as u32))));
    }
    if let Some(origin) = origin {
        p.actions.push(checkpoint::origin(i, origin));
    } else if let Some(origin) = metadata_origin {
        p.actions.push(metadata_source(i, origin));
    } else if let Some(member) = member_origin {
        p.actions.push(link(checkpoint::descriptor(member)));
    }
    if let Some(other) = request.other_part() {
        p.actions.push(link(descriptor(i, other)));
    }
    p.kind = kind;
    p.breadcrumbs = trail;
    Ok(p)
}
