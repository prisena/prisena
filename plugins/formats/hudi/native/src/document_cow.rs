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
    // The recipe's picture: a bar, its label and icon for each base file,
    // and the block it moves the page's others for (D26).
    let bars = cow_capture::MAX_SELECTED
        .checked_mul(size_of::<KeyValueRow>() + 32)
        .and_then(|n| n.checked_add(4 * size_of::<Block>() + 64))
        .ok_or_else(quote_failure)?;
    text.checked_mul(24)
        .and_then(|n| n.checked_add(shells.checked_mul(4)?))
        .and_then(|n| n.checked_add(links))
        .and_then(|n| n.checked_add(bars))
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
    // A metadata-only scope's reason is the landing page's Rows card (D19).
    let CowScope::Frozen(recipe) = scope else {
        return Ok(());
    };
    // Only a nonempty recipe has snapshot rows to read; an empty one refuses.
    let offers_rows = !recipe.selected_members.is_empty();
    if let Some(overview) = document.pages.first_mut() {
        for block in &mut overview.blocks {
            if let Block::KeyValues { rows, .. } = block {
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
    // The recipe's figures open its page (D26).
    let held = recipe
        .selection
        .selected()
        .iter()
        .filter_map(|selected| recipe.physical.get(selected.physical_ordinal))
        .map(|physical| physical.witness.length)
        .fold(0u64, u64::saturating_add);
    // The base files it lists, by their observed bytes, numbered as the
    // landing page's bars number their groups (D26).
    let mut bars = Vec::new();
    bars.try_reserve_exact(recipe.selection.selected().len())
        .map_err(|_| quote_failure())?;
    for (group, selected) in recipe.selection.selected().iter().enumerate() {
        check()?;
        let length = recipe
            .physical
            .get(selected.physical_ordinal)
            .map_or(0, |physical| physical.witness.length);
        bars.push(
            KeyValueRow::new(format!("Group #{group}"), observed_bytes(length))
                .with_icon(DATA_FILE),
        );
    }
    let picture = (!bars.is_empty()).then(|| Block::KeyValues {
        title: Some("Base-file bytes per base file".into()),
        layout: Some(if bars.len() <= 16 {
            KeyValuesLayout::Bars
        } else {
            KeyValuesLayout::Series
        }),
        rows: bars,
        tool: None,
        icon: Some(DATA_FILE.into()),
        tone: None,
        provenance: None,
    });
    let mut result = page(
        "cow-recipe".into(),
        "Frozen COW base members".into(),
        vec![
            page_figures(
                "COW recipe",
                DATA_FILE,
                vec![
                    KeyValueRow::new(
                        "Base files",
                        Value::count(recipe.selected_members.len() as u64),
                    )
                    .with_icon(DATA_FILE)
                    .with_detail("Held for the snapshot"),
                    KeyValueRow::new("Base-file bytes", observed_bytes(held))
                        .with_icon(DATA_FILE)
                        .with_detail("Observed at capture"),
                    KeyValueRow::new(
                        "Write transitions",
                        Value::count(recipe.selection.transitions().len() as u64),
                    )
                    .with_icon(COMMIT)
                    .with_detail("Grouped by instant"),
                ],
            ),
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
    if let Some(picture) = picture {
        result.blocks.try_reserve(1).map_err(|_| quote_failure())?;
        result.blocks.insert(1, picture);
    }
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
