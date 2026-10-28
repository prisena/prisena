//! The scope and annotations of a Rows header, for both funded Rows encoders
//! (`rows_frame_funding` and `nested_rows_frame_funding`): checked against
//! the model's caps and priced by their actual lengths and counts, without
//! allocating. A header keeps a prefix of each annotation's values and the
//! targets of the values it keeps, so the window's whole price covers it.

use std::alloc::Layout;

use prisena_model::document::{
    Breadcrumb, DocumentRowsAnnotation, DocumentRowsAnnotationTarget, MAX_ANNOTATION_TARGETS,
    MAX_BREADCRUMBS, MAX_EXACT_INTEGER, MAX_REQUEST_BYTES, MAX_ROWS_ANNOTATIONS, MAX_ROWS_WINDOW,
    PageDescriptor,
};

use crate::document_support::RowsWindow;
use crate::query_funding::FundingError;
use crate::rows_frame_funding::{add, bytes, mul, round, sum, vector};

/// What a header's failed validation copies into its temporary error: its
/// subject, at most this long (the longest is "rows unavailable message").
pub(crate) const VALIDATION_SUBJECT_BYTES: usize = 64;

/// Whether a window's scope and annotations are within the model's caps,
/// checked without allocating: crumb and annotation counts, unique
/// annotation ids, values the header can state, and unique targets whose
/// requests fit their bound. The header's own validation still checks every
/// label and icon.
pub(crate) fn admitted(window: &RowsWindow<'_>) -> bool {
    window.scope.len() <= MAX_BREADCRUMBS
        && window.annotations.len() <= MAX_ROWS_ANNOTATIONS
        && window
            .annotations
            .iter()
            .enumerate()
            .all(|(n, annotation)| {
                window.annotations[..n]
                    .iter()
                    .all(|earlier| earlier.id != annotation.id)
                    && annotation.values.len() as u64 <= MAX_ROWS_WINDOW
                    && annotation
                        .values
                        .iter()
                        .flatten()
                        .all(|value| *value <= MAX_EXACT_INTEGER)
                    && annotation.targets.len() <= MAX_ANNOTATION_TARGETS
                    && annotation.targets.iter().enumerate().all(|(m, target)| {
                        target.value <= MAX_EXACT_INTEGER
                            && annotation.targets[..m]
                                .iter()
                                .all(|earlier| earlier.value != target.value)
                            && target.page.breadcrumbs.len() <= MAX_BREADCRUMBS
                            && target.page.load.request.is_object()
                            && json_bytes(&target.page.load.request) <= MAX_REQUEST_BYTES
                    })
            })
}
/// What the scope and annotations request across a header's two builds:
/// each build copies them and validates its copy.
pub(crate) fn models(window: &RowsWindow<'_>) -> Result<usize, FundingError> {
    mul(
        sum([
            crumbs_clone(window.scope)?,
            annotations_copy(window.annotations)?,
            annotations_validation(window.annotations)?,
        ])?,
        2,
    )
}
/// The JSON the scope and annotations add to each header encoding, counted
/// from the window as it states them.
pub(crate) fn wire(window: &RowsWindow<'_>) -> Result<usize, FundingError> {
    add(json_bytes(&window.scope), json_bytes(&window.annotations))
}
/// Bytes serde_json writes for `value`, counted without allocating.
fn json_bytes(value: &impl serde::Serialize) -> usize {
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(bytes.len());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    serde_json::to_writer(&mut count, value).map_or(usize::MAX, |()| count.0)
}
fn optional(value: Option<&String>) -> usize {
    value.map_or(0, String::len)
}
/// The storage of one BTree node holding up to eleven `K`/`V` pairs, with
/// the twelve edges an internal node adds; every node is charged as internal.
fn btree_node<K, V>() -> Result<usize, FundingError> {
    let fields = sum([
        size_of::<usize>() + 4,
        mul(11, size_of::<K>())?,
        mul(11, size_of::<V>())?,
        mul(12, size_of::<usize>())?,
    ])?;
    add(round(fields, 8)?, 8)
}
/// A BTree of `k` entries: every node but the root holds at least five, so
/// it has at most `1 + (k - 1) / 5` nodes; insertion never frees one.
fn btree<K, V>(k: usize) -> Result<usize, FundingError> {
    if k == 0 {
        return Ok(0);
    }
    mul(1 + (k - 1) / 5, btree_node::<K, V>()?)
}
/// The hash table an insertion-built map of `k` entries holds: hashbrown's
/// smallest power-of-two bucket count with room for them.
fn buckets(k: usize) -> Result<usize, FundingError> {
    Ok(match k {
        0 => 0,
        1..4 => 4,
        4..8 => 8,
        _ => mul(k, 8)?.div_ceil(7).next_power_of_two(),
    })
}
/// A serde_json map of `k` entries built by insertion: the larger of a
/// BTreeMap's nodes, which insertion never frees, and an IndexMap's growth.
/// Its table doubles from four buckets to the smallest count with room for
/// `k`, and its entry vector follows the table's capacity, so all the
/// earlier tables and vectors together are at most the final pair again.
fn json_map(k: usize) -> Result<usize, FundingError> {
    let value = size_of::<serde_json::Value>();
    let b = buckets(k)?;
    let entries = mul(b, sum([size_of::<usize>(), size_of::<String>(), value])?)?;
    let table = sum([round(mul(b, size_of::<usize>())?, 16)?, b, 16])?;
    Ok(btree::<String, serde_json::Value>(k)?.max(mul(add(entries, table)?, 2)?))
}
/// What the header's rebuilt copy of `value` requests
/// (`document_support::rebuilt`): each array's exact vector, each map's
/// growth, and every key and String. A Number allocates only under
/// arbitrary precision, as the digits it writes.
fn json_rebuilt(value: &serde_json::Value) -> Result<usize, FundingError> {
    use serde_json::Value;
    match value {
        Value::Null | Value::Bool(_) => Ok(0),
        Value::Number(_) => Ok(json_bytes(value)),
        Value::String(text) => Ok(text.len()),
        Value::Array(items) => items
            .iter()
            .try_fold(mul(items.len(), size_of::<Value>())?, |total, item| {
                add(total, json_rebuilt(item)?)
            }),
        Value::Object(map) => map
            .iter()
            .try_fold(json_map(map.len())?, |total, (key, item)| {
                add(total, add(key.len(), json_rebuilt(item)?)?)
            }),
    }
}
/// A crumb slice's `to_vec()`: its exact vector and every crumb's Strings.
fn crumbs_clone(crumbs: &[Breadcrumb]) -> Result<usize, FundingError> {
    crumbs.iter().try_fold(
        mul(crumbs.len(), size_of::<Breadcrumb>())?,
        |total, crumb| {
            add(
                total,
                add(crumb.label.len(), optional(crumb.icon.as_ref()))?,
            )
        },
    )
}
/// A kept target's page as the header copies it, its request rebuilt
/// (`document_support::header_target`).
fn descriptor_copy(page: &PageDescriptor) -> Result<usize, FundingError> {
    sum([
        page.id.len(),
        page.title.len(),
        optional(page.icon.as_ref()),
        optional(page.kind.as_ref()),
        crumbs_clone(&page.breadcrumbs)?,
        page.load.function_id.len(),
        json_rebuilt(&page.load.request)?,
    ])
}
/// One header's annotations: the collected vector, and per annotation its
/// Strings, its kept values and its kept targets' copies.
fn annotations_copy(annotations: &[DocumentRowsAnnotation]) -> Result<usize, FundingError> {
    annotations.iter().try_fold(
        vector(annotations.len(), Layout::new::<DocumentRowsAnnotation>())?,
        |total, annotation| {
            let targets = annotation.targets.iter().try_fold(
                vector(
                    annotation.targets.len(),
                    Layout::new::<DocumentRowsAnnotationTarget>(),
                )?,
                |total, target| add(total, descriptor_copy(&target.page)?),
            )?;
            add(
                total,
                sum([
                    annotation.id.len(),
                    add(annotation.label.len(), optional(annotation.icon.as_ref()))?,
                    mul(annotation.values.len(), size_of::<Option<u64>>())?,
                    targets,
                ])?,
            )
        },
    )
}
/// One header validation's scratch: the id set, each annotation's target
/// set, and each target request's encoding, which `serde_json::to_vec`
/// starts at 128 bytes.
fn annotations_validation(annotations: &[DocumentRowsAnnotation]) -> Result<usize, FundingError> {
    annotations.iter().try_fold(
        btree::<&str, ()>(annotations.len())?,
        |total, annotation| {
            let requests = annotation.targets.iter().try_fold(0, |total, target| {
                add(
                    total,
                    bytes(json_bytes(&target.page.load.request).max(128))?,
                )
            })?;
            add(
                total,
                add(btree::<u64, ()>(annotation.targets.len())?, requests)?,
            )
        },
    )
}

#[cfg(all(test, target_os = "macos", target_pointer_width = "64"))]
#[path = "rows_annotation_funding_tests.rs"]
pub(crate) mod tests;
