//! Pure eligibility for a finite held-data source inventory. This is not an
//! official Snapshot, physical reader, schema conversion or row admission.
use crate::{DeltaInspection, DeltaRowUnadmitted};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeltaSourceCandidateRefusal {
    Protocol,
    Format,
    Schema,
    ColumnMapping,
    Configuration,
    Partitions,
    DeletionVector,
    RowTracking,
    Clustering,
    ChangeData,
    DomainMetadata,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeltaSourceCandidate {
    /// Only a source-closure candidate. No data payload has been admitted.
    FlatScalarStringPartitionNoDvV1,
    /// Original DV descriptors may be inventoried, not read or admitted here.
    FlatScalarStringPartitionDvV1,
    Unsupported(DeltaSourceCandidateRefusal),
}

/// Inspect already admitted metadata without allocating, reading a member or
/// manufacturing a row capability. The caller's current interruption survives.
pub fn classify_no_dv_source_candidate<E>(
    inspection: &DeltaInspection,
    check: impl FnMut() -> Result<(), E>,
) -> Result<DeltaSourceCandidate, E> {
    classify_source_candidate(inspection, check, false)
}
/// Pure local DV descriptor eligibility. No payload/decoder/mask/row or source
/// authority follows; native must retain the original immutable covered input.
pub fn classify_local_dv_source_candidate<E>(
    inspection: &DeltaInspection,
    check: impl FnMut() -> Result<(), E>,
) -> Result<DeltaSourceCandidate, E> {
    classify_source_candidate(inspection, check, true)
}
fn classify_source_candidate<E>(
    inspection: &DeltaInspection,
    mut check: impl FnMut() -> Result<(), E>,
    allow_dv: bool,
) -> Result<DeltaSourceCandidate, E> {
    use DeltaSourceCandidate::Unsupported;
    use DeltaSourceCandidateRefusal as R;
    check()?;
    let protocol = &inspection.protocol;
    let legacy = protocol.min_reader_version == 1
        && protocol.min_writer_version == 2
        && protocol.reader_features.is_empty()
        && protocol.writer_features.is_empty();
    let v2 = protocol.min_reader_version == 3
        && protocol.min_writer_version == 7
        && protocol.reader_features.len() == 1
        && protocol.reader_features[0] == "v2Checkpoint"
        && protocol.writer_features.iter().any(|v| v == "v2Checkpoint")
        && protocol
            .writer_features
            .iter()
            .all(|v| matches!(v.as_str(), "v2Checkpoint" | "domainMetadata"));
    let dv = allow_dv
        && protocol.min_reader_version == 3
        && protocol.min_writer_version == 7
        && protocol
            .reader_features
            .iter()
            .any(|v| v == "deletionVectors")
        && protocol
            .writer_features
            .iter()
            .any(|v| v == "deletionVectors")
        && protocol
            .reader_features
            .iter()
            .all(|v| matches!(v.as_str(), "deletionVectors" | "v2Checkpoint"))
        && protocol.writer_features.iter().all(|v| {
            matches!(
                v.as_str(),
                "deletionVectors" | "v2Checkpoint" | "domainMetadata"
            )
        })
        && protocol.reader_features.iter().any(|v| v == "v2Checkpoint")
            == protocol.writer_features.iter().any(|v| v == "v2Checkpoint");
    if !legacy && !v2 && !dv {
        return Ok(Unsupported(R::Protocol));
    }
    let metadata = &inspection.metadata;
    if metadata.format_provider != "parquet" || !metadata.format_options.is_empty() {
        return Ok(Unsupported(R::Format));
    }
    let nodes = &metadata.schema.nodes;
    if nodes.len() < 2 || nodes[0].parent.is_some() || nodes[0].data_type != "struct" {
        return Ok(Unsupported(R::Schema));
    }
    for node in nodes.iter().skip(1) {
        check()?;
        if node.mapping_id.is_some() || node.physical_name.is_some() {
            return Ok(Unsupported(R::ColumnMapping));
        }
        if node.parent != Some(0)
            || !matches!(
                node.data_type.as_str(),
                "boolean" | "integer" | "long" | "string" | "binary"
            )
        {
            return Ok(Unsupported(R::Schema));
        }
    }
    let Some(fields) = metadata
        .schema
        .json
        .get("fields")
        .and_then(|v| v.as_array())
    else {
        return Ok(Unsupported(R::Schema));
    };
    for field in fields {
        check()?;
        if field
            .get("metadata")
            .is_some_and(|v| !v.as_object().is_some_and(|v| v.is_empty()))
        {
            return Ok(Unsupported(R::Schema));
        }
    }
    if !neutral_configuration(&metadata.configuration, &mut check, dv)? {
        return Ok(Unsupported(R::Configuration));
    }
    if let Some(base) = &inspection.recipe.base {
        // These are ORIGINAL base capture values, not default/current substitutes.
        // Configuration may change across a tail, but neither side may require
        // mapping, CDF or interpretations outside the selected NoDV/DV family.
        if base.state.format_provider != "parquet" || !base.state.format_options.is_empty() {
            return Ok(Unsupported(R::Format));
        }
        if !neutral_configuration(&base.state.configuration, &mut check, dv)? {
            return Ok(Unsupported(R::Configuration));
        }
    }
    for name in &metadata.partition_columns {
        check()?;
        if !nodes
            .iter()
            .any(|node| node.parent == Some(0) && node.name == *name && node.data_type == "string")
        {
            return Ok(Unsupported(R::Partitions));
        }
    }
    if inspection
        .rows_unadmitted
        .iter()
        .any(|reason| matches!(reason, DeltaRowUnadmitted::ChangeData))
    {
        return Ok(Unsupported(R::ChangeData));
    }
    for domain in &inspection.domains {
        check()?;
        if domain.domain.starts_with("delta.") {
            return Ok(Unsupported(R::DomainMetadata));
        }
    }
    for add in &inspection.active_files {
        check()?;
        if !dv && (add.deletion_vector.is_some() || add.identity.deletion_vector.is_some()) {
            return Ok(Unsupported(R::DeletionVector));
        }
        if add.base_row_id.is_some() || add.default_row_commit_version.is_some() {
            return Ok(Unsupported(R::RowTracking));
        }
        if add.clustering_provider.is_some() {
            return Ok(Unsupported(R::Clustering));
        }
        if add.partition_values.len() != metadata.partition_columns.len()
            || add
                .partition_values
                .keys()
                .any(|key| !metadata.partition_columns.contains(key))
        {
            return Ok(Unsupported(R::Partitions));
        }
    }
    check()?;
    Ok(if dv {
        DeltaSourceCandidate::FlatScalarStringPartitionDvV1
    } else {
        DeltaSourceCandidate::FlatScalarStringPartitionNoDvV1
    })
}

fn neutral_configuration<E>(
    values: &std::collections::BTreeMap<String, Option<String>>,
    check: &mut impl FnMut() -> Result<(), E>,
    dv: bool,
) -> Result<bool, E> {
    for (key, value) in values {
        check()?;
        let value = value.as_deref();
        let supported = match key.as_str() {
            "delta.appendOnly" => matches!(value, Some("true" | "false")),
            "delta.enableChangeDataFeed" => value == Some("false"),
            "delta.enableDeletionVectors" => value == Some("false") || dv && value == Some("true"),
            "delta.columnMapping.mode" => value == Some("none"),
            "delta.checkpointPolicy" => matches!(value, Some("classic" | "v2")),
            "delta.checkpoint.writeStatsAsStruct" | "delta.checkpoint.writeStatsAsJson" => {
                matches!(value, Some("true" | "false"))
            }
            "delta.checkpointInterval" => {
                value.is_some_and(|value| value.parse::<i64>().is_ok_and(|value| value > 0))
            }
            _ => !key.starts_with("delta.") && value.is_some(),
        };
        if !supported {
            return Ok(false);
        }
    }
    Ok(true)
}
