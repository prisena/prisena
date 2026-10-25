//! Private conversion of the immutable original covered replay, after prior C.
//! No Action decoder, replay engine, Snapshot factory or source authority here.
use delta_kernel::actions::visitors::{visit_metadata_at, visit_protocol_at};
use delta_kernel::actions::{Metadata, Protocol};
use delta_kernel::engine_data::{GetData, ListItem, MapItem, StringArrayAccessor};
use deltalake_core::datafusion::datasource::listing::ListingTableUrl;
use deltalake_core::kernel::Add;
use deltalake_core::{DeltaResult, DeltaTableError};
use prisena_delta::{DeltaInspection, DeltaSourceCandidate, classify_no_dv_source_candidate};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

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
        classify_no_dv_source_candidate(i, || Ok::<(), std::convert::Infallible>(())),
        Ok(DeltaSourceCandidate::FlatScalarStringPartitionNoDvV1)
    ) {
        return Err("original strict source profile");
    }
    if i.version != 0
        || i.recipe.base.is_some()
        || i.captured_logs.len() != 1
        || i.captured_logs[0].version != 0
        || i.active_files.len() > 1
        || !byte_domain(i.captured_logs[0].bytes.len(), i.metadata.schema.raw.len())
        || !(2..=17).contains(&i.metadata.schema.nodes.len())
        || i.metadata.partition_columns.len() > 1
    {
        return Err("V0 log<=32768/schema<=8192/zero-or-one Add/1..16 fields");
    }
    // One original P/M and an exact zero-or-one Add census (+ CommitInfo).
    let Some(commit) = i.history.first() else {
        return Err("V0 action census");
    };
    let c = &commit.counts;
    if i.history.len() != 1
        || commit.version != 0
        || c.protocol != 1
        || c.metadata != 1
        || usize::try_from(c.add).ok() != Some(i.active_files.len())
        || c.remove != 0
        || c.txn != 0
        || c.cdc != 0
        || c.domain_metadata != 0
    {
        return Err("one original P/M and zero-or-one Add plus optional CommitInfo");
    }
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
            || !node
                .name
                .bytes()
                .enumerate()
                .all(|(j, b)| b == b'_' || b.is_ascii_alphabetic() || j > 0 && b.is_ascii_digit())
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
                .is_some_and(|v| v.is_empty())
            || i.metadata.schema.nodes[1..n + 1]
                .iter()
                .any(|old| old.name.eq_ignore_ascii_case(&node.name))
        {
            return Err("flat explicit unique ASCII field profile");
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
            || add.deletion_vector.is_some()
            || add.base_row_id.is_some()
            || add.default_row_commit_version.is_some()
            || add.clustering_provider.is_some()
        {
            return Err("original NoDV Add representation");
        }
        maps = maps
            .checked_add(add.partition_values.len())
            .and_then(|n| n.checked_add(add.tags.len()))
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
struct TopAction {
    #[serde(default)]
    add: Option<AddTagsPresence>,
}
#[derive(Deserialize)]
struct AddTagsPresence {
    #[serde(default)]
    tags: Option<serde::de::IgnoredAny>,
}
fn original_tags_present(held_v0_bytes: &[u8]) -> DeltaResult<Option<bool>> {
    let mut found = None;
    for action in serde_json::Deserializer::from_slice(held_v0_bytes).into_iter::<TopAction>() {
        if let Some(add) = action?.add {
            // Original leaf admission guarantees a tags object or null. The
            // original raw source is immutable and compared by the caller.
            if found.replace(add.tags.is_some()).is_some() {
                return Err(DeltaTableError::Generic(
                    "one original Add tags declaration required".into(),
                ));
            }
        }
    }
    Ok(found)
}
/// Caller invokes only after original C, with the private covered inspection
/// and EXACT held V0 bytes it has already compared to that original capture.
/// No mutable external DTO or shallow presence bit grants source authority.
pub(super) fn original_inputs(
    i: &DeltaInspection,
    held_v0_bytes: &[u8],
) -> DeltaResult<OriginalInputs> {
    let tags_present = match (i.active_files.len(), original_tags_present(held_v0_bytes)?) {
        (0, None) => false, // genuine no-Add census; no synthetic Add is made
        (1, Some(present)) => present,
        (_, None) => {
            return Err(DeltaTableError::Generic(
                "original Add tags declaration missing".into(),
            ));
        }
        _ => {
            return Err(DeltaTableError::Generic(
                "one original Add tags declaration required".into(),
            ));
        }
    };
    if !tags_present && i.active_files.iter().any(|a| !a.tags.is_empty()) {
        return Err(DeltaTableError::Generic(
            "original Add tags declaration/value mismatch".into(),
        ));
    }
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
            tags: if tags_present {
                Some(
                    a.tags
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect::<HashMap<_, _>>(),
                )
            } else {
                None
            },
            deletion_vector: None,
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

#[cfg(test)]
#[path = "logical_fixture_inputs_tests.rs"]
mod tests;
