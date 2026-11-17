//! A COW file slice's own rows (table-format alignment S6d2). Each slice page
//! offers the rows of its one selected base file, read into the Preview Tool.
//! Their rows header states the slice as its scope and annotates every row
//! with that base file, whose footer page each value opens. Both come from
//! the Session's frozen recipe and are paid from the Preview's original P
//! before they are built.
use super::*;
use crate::cow_capture::FrozenCowRecipe;
use prisena_model::document::{
    DocumentRowsAnnotation, DocumentRowsAnnotationTarget, MAX_ROWS_WINDOW,
};
use prisena_plugin_sdk::query_funding::{PlanningLease, QueryPlanningOwner};

const FUNCTION: &str = "hudi.preview";
const TITLE: &str = "Rows of this file slice";
const ACTION: &str = "Preview data";
const PREVIEW: &str = "preview";
const BASE_FILE: &str = "baseFile";
const BASE_FILE_LABEL: &str = "Base file";

/// A slice Preview: the recipe's selected base file `ordinal`, and the rows
/// its window offers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SliceRequest {
    pub(crate) ordinal: usize,
    pub(crate) rows: usize,
}

/// What a slice's rows header states beside its rows. The payment is the
/// last field, so the scope and annotations drop before it refunds.
pub(crate) struct SliceWindow {
    pub(crate) scope: Vec<Breadcrumb>,
    pub(crate) annotations: Vec<DocumentRowsAnnotation>,
    _payment: PlanningLease,
}

fn operation(ordinal: usize) -> OperationRef {
    OperationRef::with_request(FUNCTION, serde_json::json!({ "slice": ordinal }))
}
/// The slice page's rows, read on an explicit action into the Preview Tool.
pub(super) fn rows(ordinal: usize) -> Block {
    Block::Rows {
        title: Some(TITLE.into()),
        operation: operation(ordinal),
        columns_hint: None,
        tool: None,
        icon: Some(PREVIEW.into()),
        tone: None,
        provenance: None,
    }
}
/// The slice page's data action, offered from its subject bar.
pub(super) fn action(ordinal: usize) -> Value {
    Value::icon_link(ACTION, LinkTarget::rows(operation(ordinal)), PREVIEW)
}
/// One `{ "slice": n }` request map: the larger of a BTreeMap's one node and
/// an IndexMap's four-bucket table with its three reserved entries, and its
/// key.
fn request_bytes() -> usize {
    let entry = size_of::<String>() + size_of::<serde_json::Value>();
    let node = 16 + 11 * entry + 12 * size_of::<usize>();
    let table = 4 * size_of::<usize>() + 4 + 32;
    let ordered = 3 * (entry + size_of::<usize>()) + table;
    node.max(ordered) + "slice".len()
}
/// What one slice page's rows block and action add to the Open: the
/// action's slot, each operation's name and request, and their text.
pub(super) fn page_bytes() -> usize {
    size_of::<Value>()
        + 2 * (FUNCTION.len() + request_bytes())
        + TITLE.len()
        + ACTION.len()
        + 2 * PREVIEW.len()
}

/// The P a slice window adds to its Preview's binding: its scope's one
/// crumb, its one annotation with a value per offered row, and that
/// annotation's one target, the base file's footer page. A crumb label is
/// the slice's instant or a short ordinal label, within a label's bound.
pub(crate) fn window_bytes() -> usize {
    size_of::<Breadcrumb>()
        + MAX_LABEL_BYTES
        + FILE_SLICE.len()
        + size_of::<DocumentRowsAnnotation>()
        + BASE_FILE.len()
        + BASE_FILE_LABEL.len()
        + DATA_FILE.len()
        + MAX_ROWS_WINDOW as usize * size_of::<Option<u64>>()
        + size_of::<DocumentRowsAnnotationTarget>()
        + crate::footer::link_bytes()
}

/// The window for `request` over the recipe's slice, paid from `planning`
/// before anything is built.
pub(crate) fn window(
    recipe: &FrozenCowRecipe,
    request: SliceRequest,
    revision: &str,
    planning: &QueryPlanningOwner,
) -> Result<SliceWindow, AdapterFailure> {
    let selected = recipe
        .selection
        .selected()
        .get(request.ordinal)
        .ok_or_else(|| {
            AdapterFailure::new("hudiPreviewRefused", "slice-ordinal").with_static_developer_detail(
                "The requested Hudi file slice is outside the Session's captured COW recipe",
            )
        })?;
    if !(1..=MAX_ROWS_WINDOW as usize).contains(&request.rows) {
        return Err(AdapterFailure::new("hudiPreviewRefused", "slice-window"));
    }
    let payment = planning
        .reserve(window_bytes())
        .map_err(|_| AdapterFailure::new("hudiPreviewBudgetExceeded", "slice-window"))?;
    let file = selected.physical_ordinal;
    let target = crate::footer::descriptor(file, revision)?;
    Ok(SliceWindow {
        scope: vec![Breadcrumb::with_icon(
            super::evidence::slice_label(selected.instant.as_str(), request.ordinal),
            FILE_SLICE,
        )],
        annotations: vec![DocumentRowsAnnotation {
            id: BASE_FILE.into(),
            label: BASE_FILE_LABEL.into(),
            icon: Some(DATA_FILE.into()),
            values: vec![Some(file as u64); request.rows],
            targets: vec![DocumentRowsAnnotationTarget {
                value: file as u64,
                page: target,
            }],
        }],
        _payment: payment,
    })
}
