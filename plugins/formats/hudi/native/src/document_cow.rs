//! Retained held-member evidence with an explicit independently admitted row operation.
use super::*;
use crate::cow_capture::{self, CowScope};

const SIZE_NOTE_MAX: usize =
    "Observed native length ".len() + 20 + " bytes is outside exact numeric display range".len();
pub(super) fn observed_bytes(bytes: u64) -> Value {
    if bytes <= prisena_model::document::MAX_EXACT_INTEGER {
        Value::bytes(bytes)
    } else {
        Value::absent(format!(
            "Observed native length {bytes} bytes is outside exact numeric display range"
        ))
    }
}

pub(crate) fn working_quote() -> Result<u64, AdapterFailure> {
    let text = cow_capture::MAX_PATH_BYTES
        .checked_add(cow_capture::MAX_SELECTED * (32 + SIZE_NOTE_MAX))
        .and_then(|n| n.checked_add(16 * MAX_TEXT_BYTES))
        .ok_or_else(quote_failure)?;
    let shells = (size_of::<Page>()
        + size_of::<OutlineNode>()
        + 8 * size_of::<Block>()
        + 24 * size_of::<KeyValueRow>()
        + 4 * size_of::<TableColumn>())
    .checked_add(cow_capture::MAX_SELECTED * (4 * size_of::<Value>() + size_of::<Vec<Value>>()))
    .ok_or_else(quote_failure)?;
    // Each selected base file's footer link, made once.
    let links = cow_capture::MAX_SELECTED
        .checked_mul(crate::footer::link_bytes())
        .ok_or_else(quote_failure)?;
    text.checked_mul(24)
        .and_then(|n| n.checked_add(shells.checked_mul(4)?))
        .and_then(|n| n.checked_add(links))
        .and_then(|n| u64::try_from(n).ok())
        .ok_or_else(quote_failure)
}
/// `revision` is the Open's, which each base file's footer link echoes.
pub(crate) fn append(
    document: &mut InspectionDocumentV1,
    scope: &CowScope,
    revision: &str,
    mut check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    check()?;
    let recipe = match scope {
        CowScope::MetadataOnly { reason, .. } => {
            if let Some(overview) = document.pages.first_mut() {
                overview.blocks.push(properties_facts(
                    "COW recipe coverage",
                    vec![KeyValueRow::new(
                        "Frozen COW recipe",
                        Value::absent(*reason),
                    )],
                ));
            }
            return Ok(());
        }
        CowScope::Frozen(recipe) => recipe,
    };
    // Only a nonempty recipe has snapshot rows to read; an empty one refuses.
    let offers_rows = !recipe.selected_members.is_empty();
    if let Some(overview) = document.pages.first_mut() {
        for block in &mut overview.blocks {
            match block {
                Block::KeyValues { rows, .. } => {
                    for row in rows {
                        if row.label == "Evidence scope" {
                            set_evidence_scope(row, "Frozen COW base-member recipe", offers_rows);
                        }
                        if row.label == "Snapshot" {
                            row.value = Value::absent(
                                "Open retained the base-member recipe; row operations validate schema and physical values separately",
                            );
                        }
                    }
                }
                Block::Warnings { items, .. } => *items = vec![crate::COW_WARNING.into()],
                _ => {}
            }
        }
        overview.blocks.push(facts(
            "Frozen COW recipe",
            vec![KeyValueRow::new(
                "Captured recipe",
                link("cow-recipe".into(), "Frozen COW base members".into()),
            )],
            BlockProvenance::DecoderNative,
        ));
        if offers_rows {
            overview.blocks.push(snapshot_rows());
            overview.actions = vec![preview_action()];
        }
    }
    let mut rows = Vec::new();
    rows.try_reserve_exact(recipe.selection.selected().len())
        .map_err(|_| quote_failure())?;
    for selected in recipe.selection.selected() {
        check()?;
        let physical = &recipe.physical[selected.physical_ordinal];
        rows.push(vec![
            Value::text(&physical.relative),
            observed_bytes(physical.witness.length),
            Value::text(selected.instant.as_str()),
            crate::footer::link(selected.physical_ordinal, revision)?,
        ]);
    }
    let mut result = page(
        "cow-recipe".into(),
        "Frozen COW base members".into(),
        vec![
            properties_facts(
                "Recipe evidence",
                vec![
                    KeyValueRow::new(
                        "Completed requested instant",
                        recipe.selection.latest().map_or_else(
                            || Value::absent("No completed write in this captured empty recipe"),
                            Value::text,
                        ),
                    ),
                    KeyValueRow::new(
                        "Selected held base members",
                        Value::count(recipe.selected_members.len() as u64),
                    ),
                    KeyValueRow::new(
                        "Complete physical inventory entries",
                        Value::count(recipe.physical.len() as u64),
                    ),
                    KeyValueRow::new(
                        "Grouped write transitions",
                        Value::count(recipe.selection.transitions().len() as u64),
                    ),
                    KeyValueRow::new(
                        "Archive namespace",
                        Value::text(".hoodie/archived: observed empty and Required"),
                    ),
                    KeyValueRow::new(
                        "Schema and rows",
                        Value::absent(
                            "Open does not read rows; Preview and Query validate the latest schema and physical values per operation",
                        ),
                    ),
                ],
            ),
            Block::Table {
                title: Some("Selected base members".into()),
                columns: vec![
                    column("path", "Captured relative path", ValueKind::Text),
                    column("bytes", "Observed bytes", ValueKind::Bytes),
                    column("instant", "Completed requested instant", ValueKind::Text),
                    column("footer", "Footer", ValueKind::Link),
                ],
                rows,
                offset: Some(0),
                total: Some(recipe.selected_members.len() as u64),
                more: None,
                previous: None,
                tool: None,
                icon: Some(DATA_FILE.into()),
                tone: None,
                provenance: Some(BlockProvenance::DecoderNative),
            },
        ],
    );
    // The landing page holds the snapshot's rows; the recipe offers the same read.
    if offers_rows {
        result.actions = vec![preview_action()];
    }
    result.kind = Some("COW recipe".into());
    draw(&mut result, DATA_FILE);
    document.outline.push(OutlineNode {
        id: result.id.clone(),
        label: result.title.clone(),
        page_id: Some(result.id.clone()),
        icon: Some(DATA_FILE.into()),
        ..Default::default()
    });
    document.pages.push(result);
    check()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_native_lengths_preserve_exact_decimal_above_the_numeric_display_ceiling() {
        let max = prisena_model::document::MAX_EXACT_INTEGER;
        assert!(matches!(observed_bytes(max), Value::Bytes { value, .. } if value == max));
        for bytes in [max + 1, u64::MAX] {
            assert!(
                matches!(observed_bytes(bytes), Value::Absent { reason } if reason.contains(&bytes.to_string()) && reason.len() <= SIZE_NOTE_MAX)
            );
        }
    }
}
