//! Private conversion of the immutable original covered replay, after prior C.
//! No Action decoder, replay engine, Snapshot factory or source authority here.
use delta_kernel::actions::visitors::{visit_metadata_at, visit_protocol_at};
use delta_kernel::actions::{Metadata, Protocol};
use delta_kernel::engine_data::{GetData, ListItem, MapItem, StringArrayAccessor};
use deltalake_core::datafusion::datasource::listing::ListingTableUrl;
use deltalake_core::kernel::Add;
use deltalake_core::{DeltaResult, DeltaTableError};
use prisena_delta::{DeltaActionOrigin, DeltaInspection, DeltaSourceCandidate};
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

#[path = "checkpoint_recipe.rs"]
mod recipe;
pub(super) use recipe::Member as RecipeMember;
pub(super) fn recipe_shape(i: &DeltaInspection) -> Result<recipe::Shape, &'static str> {
    recipe::profile(i)
}
pub(super) fn recipe_member_bytes(i: &DeltaInspection, member: RecipeMember) -> Option<&[u8]> {
    match member {
        RecipeMember::Json(index) => Some(i.captured_logs.get(index)?.bytes.as_ref()),
        RecipeMember::Root(index) => {
            Some(i.recipe.base.as_ref()?.members.get(index)?.bytes.as_ref())
        }
        RecipeMember::Sidecar(index) => {
            Some(i.recipe.base.as_ref()?.sidecars.get(index)?.bytes.as_ref())
        }
    }
}
pub(super) const MAX_ACTIVE_ADDS: usize = 16;
pub(super) const MAX_JSON_LOGS: usize = 64;
pub(super) const MAX_LOG_BYTES: usize = 32 * 1024;
pub(super) const MAX_SCHEMA_BYTES: usize = 8 * 1024;
pub(super) fn byte_domain(log: usize, schema: usize) -> bool {
    log <= MAX_LOG_BYTES && schema <= MAX_SCHEMA_BYTES
}
pub(super) fn canonical_root_text(root: &Path) -> Option<&str> {
    let text = root.to_str()?;
    if text.len() > prisena_format_plugin_contract::MAX_SOURCE_PATH_BYTES
        || !text.starts_with('/')
        || text.bytes().any(|byte| byte.is_ascii_control())
        || (text != "/"
            && text[1..]
                .split('/')
                .any(|s| s.is_empty() || matches!(s, "." | "..")))
    {
        return None;
    }
    Some(text)
}
/// Pure URL geometry via existing DF public types; no cwd/stat/mkdir/registry.
/// Argument is already checked by canonical_root_text, not user URL syntax.
pub(super) fn canonical_root_url(text: &str) -> DeltaResult<ListingTableUrl> {
    let local = ListingTableUrl::parse("file:///").map_err(|e| DeltaTableError::GenericError {
        source: Box::new(e),
    })?;
    let mut url = local.get_url().clone();
    {
        let mut parts = url
            .path_segments_mut()
            .map_err(|_| DeltaTableError::Generic("fixed file URL path".into()))?;
        parts.clear();
        if text != "/" {
            for part in text[1..].split('/') {
                parts.push(part);
            }
        }
        parts.push("");
    }
    ListingTableUrl::try_new(url, None).map_err(|e| DeltaTableError::GenericError {
        source: Box::new(e),
    })
}

/// Borrowed representation/profile checks precede original constructor C.
/// This is no source/callability token; caller still needs its covered Session.
pub(super) fn borrowed_profile(i: &DeltaInspection) -> Result<(), &'static str> {
    if !matches!(
        prisena_delta::classify_local_source_candidate(
            i,
            || Ok::<(), std::convert::Infallible>(())
        ),
        Ok(DeltaSourceCandidate::FlatScalarStringPartitionNoDvV1
            | DeltaSourceCandidate::FlatScalarStringPartitionDvV1
            | DeltaSourceCandidate::FlatScalarStringPartitionMappedV1)
    ) {
        return Err("original strict source profile");
    }
    let mapped = super::mapping_source::mode(i).is_some();
    let recipe = recipe::profile(i)?;
    if i.active_files.len() > MAX_ACTIVE_ADDS
        || !byte_domain(recipe.json_bytes, i.metadata.schema.raw.len())
        || !(2..=17).contains(&i.metadata.schema.nodes.len())
        || i.metadata.partition_columns.len() > 1
    {
        return Err("finite original checkpoint/JSON/schema/Add profile");
    }
    for (index, (log, commit)) in i.captured_logs.iter().zip(&i.history).enumerate() {
        let version = recipe
            .json_first
            .checked_add(index as u64)
            .ok_or("original JSON Version overflow")?;
        let canonical = log
            .relative_path
            .strip_prefix("_delta_log/")
            .and_then(|name| name.strip_suffix(".json"));
        if log.version != version
            || commit.version != version
            || !canonical.is_some_and(|name| {
                name.len() == 20
                    && name.bytes().all(|b| b.is_ascii_digit())
                    && name.parse::<u64>().ok() == Some(version)
            })
        {
            return Err("original contiguous canonical JSON recipe");
        }
        let c = &commit.counts;
        let actions = [c.protocol, c.metadata, c.add, c.remove, c.commit_info]
            .into_iter()
            .try_fold(0u64, u64::checked_add);
        if actions.and_then(|n| usize::try_from(n).ok()) != Some(log.action_count)
            || c.protocol > 1
            || c.protocol != u64::from(commit.protocol_change.is_some())
            || c.metadata != u64::from(commit.metadata_change.is_some())
            || c.metadata > 1
            || (i.recipe.base.is_none() && index == 0 && (c.protocol != 1 || c.metadata != 1))
            || c.txn != 0
            || c.cdc != 0
            || c.domain_metadata != 0
            || commit
                .protocol_change
                .as_ref()
                .is_some_and(|p| p != &i.protocol)
            || commit.metadata_change.as_ref().is_some_and(|m| {
                m.id != i.metadata.id
                    || (i
                        .protocol
                        .reader_features
                        .iter()
                        .any(|feature| feature == "deletionVectors")
                        && m.schema_string != i.metadata.schema.raw)
                    || m.partition_columns != i.metadata.partition_columns
            })
        {
            return Err(
                "same Protocol/table/partitions plus bounded metadata/Add/Remove/CommitInfo",
            );
        }
    }
    recipe::origins(i)?;
    if i32::try_from(i.protocol.min_reader_version).is_err()
        || i32::try_from(i.protocol.min_writer_version).is_err()
        || i.metadata.configuration.values().any(Option::is_none)
        || !i.metadata.format_options.is_empty()
    {
        return Err("official visitor input representation");
    }
    let Some(root) = i.metadata.schema.json.as_object() else {
        return Err("original schema object");
    };
    if root.get("type").and_then(|v| v.as_str()) != Some("struct")
        || root
            .keys()
            .any(|k| !matches!(k.as_str(), "type" | "fields"))
    {
        return Err("closed raw schema root");
    }
    let Some(fields) = root.get("fields").and_then(|v| v.as_array()) else {
        return Err("original field inventory");
    };
    if fields.len() + 1 != i.metadata.schema.nodes.len() {
        return Err("original field inventory");
    }
    for (n, node) in i.metadata.schema.nodes.iter().skip(1).enumerate() {
        let Some(field) = fields[n].as_object() else {
            return Err("original field object");
        };
        let ty = field.get("type").and_then(|v| v.as_str());
        if field
            .keys()
            .any(|k| !matches!(k.as_str(), "name" | "type" | "nullable" | "metadata"))
            || !matches!(
                ty,
                Some("boolean" | "integer" | "long" | "string" | "binary")
            )
            || ty != Some(node.data_type.as_str())
            || node.name.is_empty()
            || node.name.len() > 64
            || if mapped {
                node.name.chars().any(char::is_control)
            } else {
                !node.name.bytes().enumerate().all(|(j, b)| {
                    b == b'_' || b.is_ascii_alphabetic() || j > 0 && b.is_ascii_digit()
                })
            }
            || node
                .name
                .get(..11)
                .is_some_and(|p| p.eq_ignore_ascii_case("__delta_rs_"))
            || node.parent != Some(0)
            || field.get("name").and_then(|v| v.as_str()) != Some(node.name.as_str())
            || field.get("nullable").and_then(|v| v.as_bool()) != node.nullable
            || node.nullable.is_none()
            || !field
                .get("metadata")
                .and_then(|v| v.as_object())
                .is_some_and(|v| {
                    if mapped {
                        v.len() == 2
                            && v.get("delta.columnMapping.id").and_then(|v| v.as_u64())
                                == node.mapping_id
                            && v.get("delta.columnMapping.physicalName")
                                .and_then(|v| v.as_str())
                                == node.physical_name.as_deref()
                            && node
                                .mapping_id
                                .is_some_and(|id| (1..=i32::MAX as u64).contains(&id))
                            && node.physical_name.as_deref().is_some_and(|name| {
                                !name.is_empty()
                                    && name.len() <= 64
                                    && name.bytes().all(|b| {
                                        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')
                                    })
                                    && !name
                                        .get(..11)
                                        .is_some_and(|p| p.eq_ignore_ascii_case("__delta_rs_"))
                            })
                            && !i.metadata.schema.nodes[1..n + 1].iter().any(|old| {
                                old.mapping_id == node.mapping_id
                                    || old
                                        .physical_name
                                        .as_deref()
                                        .zip(node.physical_name.as_deref())
                                        .is_some_and(|(old, current)| {
                                            old.eq_ignore_ascii_case(current)
                                        })
                            })
                    } else {
                        v.is_empty()
                    }
                })
            || i.metadata.schema.nodes[1..n + 1].iter().any(|old| {
                if mapped {
                    super::mapping_source::logical_names_overlap(&old.name, &node.name)
                } else {
                    old.name.eq_ignore_ascii_case(&node.name)
                }
            })
        {
            return Err("flat unique logical/physical field and original CM metadata profile");
        }
    }
    for name in &i.metadata.partition_columns {
        if !i
            .metadata
            .schema
            .nodes
            .iter()
            .skip(1)
            .any(|n| n.name == *name && n.data_type == "string" && n.nullable == Some(true))
        {
            return Err("nullable String partition profile");
        }
    }
    let mut maps = i.metadata.configuration.len();
    for add in &i.active_files {
        if i64::try_from(add.size).is_err()
            || add.modification_time.is_none()
            || add.base_row_id.is_some()
            || add.default_row_commit_version.is_some()
            || add.clustering_provider.is_some()
        {
            return Err("original NoDV Add representation");
        }
        maps = maps
            .checked_add(add.partition_values.len())
            .and_then(|n| n.checked_add(add.tags.as_ref().map_or(0, BTreeMap::len)))
            .ok_or("map count overflow")?;
    }
    if maps > 1024 {
        return Err("constructor map profile");
    }
    Ok(())
}

struct Text<'a>(Option<&'a str>);
impl<'a> GetData<'a> for Text<'a> {
    fn get_str(&'a self, _: usize, _: &str) -> delta_kernel::DeltaResult<Option<&'a str>> {
        Ok(self.0)
    }
}
struct Int(i32);
impl<'a> GetData<'a> for Int {
    fn get_int(&'a self, _: usize, _: &str) -> delta_kernel::DeltaResult<Option<i32>> {
        Ok(Some(self.0))
    }
}
struct Long(Option<i64>);
impl<'a> GetData<'a> for Long {
    fn get_long(&'a self, _: usize, _: &str) -> delta_kernel::DeltaResult<Option<i64>> {
        Ok(self.0)
    }
}
struct Strings<'a>(&'a [String]);
impl StringArrayAccessor for Strings<'_> {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn value(&self, n: usize) -> &str {
        &self.0[n]
    }
    fn is_valid(&self, n: usize) -> bool {
        n < self.0.len()
    }
}
impl<'a> GetData<'a> for Strings<'a> {
    fn get_list(&'a self, _: usize, _: &str) -> delta_kernel::DeltaResult<Option<ListItem<'a>>> {
        Ok(Some(ListItem::new(self, 0..self.0.len())))
    }
}
struct Keys<'a>(&'a BTreeMap<String, Option<String>>);
struct Values<'a>(&'a BTreeMap<String, Option<String>>);
impl StringArrayAccessor for Keys<'_> {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn value(&self, n: usize) -> &str {
        self.0.keys().nth(n).expect("bounded official map index")
    }
    fn is_valid(&self, n: usize) -> bool {
        n < self.0.len()
    }
}
impl StringArrayAccessor for Values<'_> {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn value(&self, n: usize) -> &str {
        self.0
            .values()
            .nth(n)
            .and_then(Option::as_deref)
            .unwrap_or("")
    }
    fn is_valid(&self, n: usize) -> bool {
        self.0.values().nth(n).is_some_and(Option::is_some)
    }
}
struct Map<'a> {
    keys: Keys<'a>,
    values: Values<'a>,
}
impl<'a> GetData<'a> for Map<'a> {
    fn get_map(&'a self, _: usize, _: &str) -> delta_kernel::DeltaResult<Option<MapItem<'a>>> {
        Ok(Some(MapItem::new(
            &self.keys,
            &self.values,
            0..self.keys.len(),
        )))
    }
}

pub(super) struct OriginalInputs {
    pub protocol: Protocol,
    pub metadata: Metadata,
    pub adds: Vec<Add>,
}
// Only the one information bit not retained by DeltaFile's semantic tag map.
// Unknown actions/fields (including CommitInfo) deserialize as IgnoredAny: no
// Action payload, owned String map or arbitrary Value tree is materialized.
#[derive(Deserialize)]
struct TopAction<'a> {
    #[serde(borrow)]
    add: Option<AddTagsPresence<'a>>,
}
#[derive(Deserialize)]
struct AddTagsPresence<'a> {
    #[serde(borrow)]
    path: Cow<'a, str>,
    #[serde(default)]
    tags: Option<serde::de::IgnoredAny>,
}
// An equality check over already-admitted held input, not path admission or a
// second replay. Leaf admission already validated every escape and UTF-8 byte.
// Compare one percent decode without constructing another path/URL/String.
pub(super) fn original_path_matches(encoded: &str, decoded: &str) -> bool {
    let mut source = encoded.bytes();
    let mut expected = decoded.bytes();
    while let Some(byte) = source.next() {
        let byte = if byte == b'%' {
            let digit = |b: u8| match b {
                b'0'..=b'9' => Some(b - b'0'),
                b'a'..=b'f' => Some(b - b'a' + 10),
                b'A'..=b'F' => Some(b - b'A' + 10),
                _ => None,
            };
            let Some(hi) = source.next().and_then(digit) else {
                return false;
            };
            let Some(lo) = source.next().and_then(digit) else {
                return false;
            };
            (hi << 4) | lo
        } else {
            byte
        };
        if expected.next() != Some(byte) {
            return false;
        }
    }
    expected.next().is_none()
}
fn validate_original_add_sources<'a>(
    inspection: &DeltaInspection,
    mut held_member: impl FnMut(RecipeMember) -> DeltaResult<&'a [u8]>,
) -> DeltaResult<()> {
    for file in &inspection.active_files {
        let (member, original, row, json) = match file.origin {
            DeltaActionOrigin::Json { version, line } => {
                let index = recipe::json_index(inspection, version).ok_or_else(|| {
                    DeltaTableError::Generic("original Add JSON provenance missing".into())
                })?;
                let log = &inspection.captured_logs[index];
                (
                    RecipeMember::Json(index),
                    log.bytes.as_ref(),
                    line.checked_sub(1).ok_or_else(|| {
                        DeltaTableError::Generic("original Add line missing".into())
                    })?,
                    true,
                )
            }
            DeltaActionOrigin::Checkpoint { member, row, .. } => {
                let (key, source) =
                    recipe::checkpoint_member(inspection, member).ok_or_else(|| {
                        DeltaTableError::Generic("original Add checkpoint member missing".into())
                    })?;
                (
                    key,
                    source.bytes.as_ref(),
                    usize::try_from(row).map_err(|_| {
                        DeltaTableError::Generic("original Add checkpoint row missing".into())
                    })?,
                    source.encoding == prisena_delta::DeltaCheckpointEncoding::Json,
                )
            }
        };
        let bytes = held_member(member)?;
        if bytes != original {
            return Err(DeltaTableError::Generic(
                "held recipe bytes mismatch".into(),
            ));
        }
        if json {
            let bytes = bytes
                .split(|b| *b == b'\n')
                .nth(row)
                .ok_or_else(|| DeltaTableError::Generic("original Add line missing".into()))?;
            let action: TopAction<'_> = serde_json::from_slice(bytes)?;
            let add = action
                .add
                .ok_or_else(|| DeltaTableError::Generic("original Add line missing".into()))?;
            if add.path.as_ref() != file.identity.path
                || !original_path_matches(&add.path, &file.relative_path)
                || add.tags.is_some() != file.tags.is_some()
            {
                return Err(DeltaTableError::Generic(
                    "original Add path/tags declaration mismatch".into(),
                ));
            }
        }
        // Parquet tags came from the actual original typed cell under its
        // original meter; we never serialize a row into purported source JSON.
        // The immutable native covered Session, member witness/full-byte binding
        // and actual recorded member/physical-row origin remain prerequisites.
    }
    Ok(())
}
/// Original typed values from the immutable covered recipe, AFTER original C.
/// Caller lends exact held roots/parts/sidecars/tail, never alternate row DTOs.
pub(super) fn original_inputs_from_recipe<'a>(
    i: &DeltaInspection,
    held_member: impl FnMut(RecipeMember) -> DeltaResult<&'a [u8]>,
) -> DeltaResult<OriginalInputs> {
    let mut held_member = held_member;
    super::mapping_source::validate_history(i, &mut held_member)?;
    validate_original_add_sources(i, held_member)?;
    let reader = Int(i32::try_from(i.protocol.min_reader_version)
        .map_err(|_| delta_kernel::Error::generic("original reader version"))?);
    let writer = Int(i32::try_from(i.protocol.min_writer_version)
        .map_err(|_| delta_kernel::Error::generic("original writer version"))?);
    let rf = Strings(&i.protocol.reader_features);
    let wf = Strings(&i.protocol.writer_features);
    let absent = ();
    // Leaf feature_list enforces absent/null below3/7 and present lists above.
    let pg: [&dyn GetData<'_>; 4] = [
        &reader,
        &writer,
        if i.protocol.min_reader_version >= 3 {
            &rf
        } else {
            &absent
        },
        if i.protocol.min_writer_version >= 7 {
            &wf
        } else {
            &absent
        },
    ];
    let protocol = visit_protocol_at(0, &pg)?
        .ok_or_else(|| delta_kernel::Error::generic("original Protocol missing"))?;
    let m = &i.metadata;
    let id = Text(Some(&m.id));
    let name = Text(m.name.as_deref());
    let description = Text(m.description.as_deref());
    let provider = Text(Some(&m.format_provider));
    let schema = Text(Some(&m.schema.raw));
    let partitions = Strings(&m.partition_columns);
    let created = Long(m.created_time);
    let configuration = Map {
        keys: Keys(&m.configuration),
        values: Values(&m.configuration),
    };
    let mg: [&dyn GetData<'_>; 9] = [
        &id,
        &name,
        &description,
        &provider,
        &absent,
        &schema,
        &partitions,
        &created,
        &configuration,
    ];
    // The official visitor does not retain format options; precheck requires
    // the actual original options empty, rather than silently dropping them.
    let metadata = visit_metadata_at(0, &mg)?
        .ok_or_else(|| delta_kernel::Error::generic("original Metadata missing"))?;
    let mut adds = Vec::with_capacity(i.active_files.len());
    for a in &i.active_files {
        let size =
            i64::try_from(a.size).map_err(|_| delta_kernel::Error::generic("original Add size"))?;
        let modification_time = a
            .modification_time
            .ok_or_else(|| delta_kernel::Error::generic("original Add modificationTime"))?;
        adds.push(Add {
            path: a.relative_path.clone(),
            size,
            modification_time,
            data_change: a.data_change,
            partition_values: a
                .partition_values
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect::<HashMap<_, _>>(),
            stats: a.stats_raw.clone(),
            // Missing/null is the original None; {} is original Some(empty).
            // These produce different canonical Scalars and must not collapse.
            tags: a.tags.as_ref().map(|tags| {
                tags.iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect::<HashMap<_, _>>()
            }),
            deletion_vector: a
                .deletion_vector
                .as_ref()
                .map(|dv| super::dv_source::core_descriptor(dv))
                .transpose()?,
            base_row_id: None,
            default_row_commit_version: None,
            clustering_provider: None,
        });
    }
    Ok(OriginalInputs {
        protocol,
        metadata,
        adds,
    })
}

/// JSON-only convenience for existing source tests; checkpoint callers must
/// supply every real recipe member via original_inputs_from_recipe.
#[cfg(test)]
pub(super) fn original_inputs_from_logs<'a>(
    i: &DeltaInspection,
    mut log: impl FnMut(usize) -> DeltaResult<&'a [u8]>,
) -> DeltaResult<OriginalInputs> {
    original_inputs_from_recipe(i, |member| match member {
        RecipeMember::Json(index) => log(index),
        _ => Err(DeltaTableError::Generic(
            "checkpoint member requires original recipe".into(),
        )),
    })
}

/// V0 conversion-unit convenience only. Production always lends all genuine
/// held members through original_inputs_from_recipe after its complete binding.
#[cfg(test)]
fn original_inputs(i: &DeltaInspection, bytes: &[u8]) -> DeltaResult<OriginalInputs> {
    if i.captured_logs.len() != 1 || bytes != i.captured_logs[0].bytes.as_ref() {
        return Err(DeltaTableError::Generic(
            "held recipe bytes mismatch".into(),
        ));
    }
    original_inputs_from_logs(i, |_| Ok(bytes))
}

#[cfg(test)]
#[path = "logical_fixture_inputs_tests.rs"]
mod tests;
