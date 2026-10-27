//! Borrowed metadata-to-capture handoff. This chooses no filesystem path and
//! supplies no official Snapshot/Manifest, source authority or row count.
use super::{CurrentSnapshotDeclaration, IcebergInspection};
use serde_json::Value;
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotChoice {
    Current,
    /// An exact retained ID; never a filename/directory-order latest heuristic.
    Id(i64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotRecipe<'a> {
    /// The JSON did not declare a current snapshot. This is not an empty table.
    NotDeclared,
    /// Preserve explicit null and -1 separately; neither supplies row evidence.
    DeclaredNone(CurrentSnapshotDeclaration),
    /// Borrowed declared reference only. Capturing/normalizing the file is later.
    ManifestList {
        snapshot_id: i64,
        parent_snapshot_id: Option<i64>,
        declared_schema_id: Option<i64>,
        declared_sequence_number: Option<i64>,
        location: &'a str,
    },
    /// Retain the legacy form as a distinct representation, not a fabricated
    /// manifest-list file or synthetic parent ManifestFile. The official core
    /// currently refuses this form; the caller must state that restriction.
    LegacyManifestArray {
        snapshot_id: i64,
        locations: &'a [Value],
    },
}

#[derive(Debug, Eq, PartialEq)]
pub enum SnapshotRecipeError<E> {
    Interrupted(E),
    UnknownSnapshot,
    InvalidReference(&'static str),
}
impl<E: fmt::Display> fmt::Display for SnapshotRecipeError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(error) => fmt::Display::fmt(error, f),
            Self::UnknownSnapshot => {
                f.write_str("Selected snapshot is absent from captured metadata")
            }
            Self::InvalidReference(reason) => f.write_str(reason),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for SnapshotRecipeError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Interrupted(error) => Some(error),
            _ => None,
        }
    }
}

/// Inspect only the existing admitted immutable tree. No reparsing, owned
/// collection/String, official constructor, source read or authority is added.
/// Snapshot IDs remain exact i64, including values outside JavaScript's safe
/// integer domain. The original interruption is returned without formatting.
pub fn select_snapshot_recipe<E>(
    inspection: &IcebergInspection,
    choice: SnapshotChoice,
    mut checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<SnapshotRecipe<'_>, SnapshotRecipeError<E>> {
    checkpoint().map_err(SnapshotRecipeError::Interrupted)?;
    let id = match choice {
        SnapshotChoice::Id(id) => id,
        SnapshotChoice::Current => match inspection.current_snapshot_declaration() {
            CurrentSnapshotDeclaration::NotDeclared => return Ok(SnapshotRecipe::NotDeclared),
            declaration @ (CurrentSnapshotDeclaration::ExplicitNull
            | CurrentSnapshotDeclaration::ExplicitNone) => {
                return Ok(SnapshotRecipe::DeclaredNone(declaration));
            }
            CurrentSnapshotDeclaration::Selected(id) => id,
        },
    };
    for snapshot in inspection.array("snapshots") {
        checkpoint().map_err(SnapshotRecipeError::Interrupted)?;
        if snapshot.get("snapshot-id").and_then(Value::as_i64) != Some(id) {
            continue;
        }
        let list = snapshot.get("manifest-list");
        let manifests = snapshot.get("manifests");
        // Match official SnapshotV1's ambiguity refusal. No precedence rule is
        // invented for metadata-only input that the declaration leaf retained.
        if list.is_some() && manifests.is_some() {
            return Err(SnapshotRecipeError::InvalidReference(
                "Snapshot declares both manifest-list and manifests",
            ));
        }
        if let Some(list) = list {
            let location = list.as_str().filter(|value| !value.is_empty()).ok_or(
                SnapshotRecipeError::InvalidReference(
                    "Snapshot manifest-list is empty or not a string",
                ),
            )?;
            return Ok(SnapshotRecipe::ManifestList {
                snapshot_id: id,
                parent_snapshot_id: snapshot.get("parent-snapshot-id").and_then(Value::as_i64),
                declared_schema_id: snapshot.get("schema-id").and_then(Value::as_i64),
                declared_sequence_number: snapshot.get("sequence-number").and_then(Value::as_i64),
                location,
            });
        }
        if inspection.format_version() == 1 {
            let locations = manifests.and_then(Value::as_array).ok_or(
                SnapshotRecipeError::InvalidReference("V1 snapshot has no manifest source"),
            )?;
            for location in locations {
                checkpoint().map_err(SnapshotRecipeError::Interrupted)?;
                if !location.as_str().is_some_and(|value| !value.is_empty()) {
                    return Err(SnapshotRecipeError::InvalidReference(
                        "V1 manifest location is empty or not a string",
                    ));
                }
            }
            return Ok(SnapshotRecipe::LegacyManifestArray {
                snapshot_id: id,
                locations,
            });
        }
        return Err(SnapshotRecipeError::InvalidReference(
            "Snapshot has no manifest list",
        ));
    }
    Err(SnapshotRecipeError::UnknownSnapshot)
}

#[cfg(test)]
mod tests;
