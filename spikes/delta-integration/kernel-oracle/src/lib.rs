//! Compile evidence for using official Delta Kernel as a protocol/scan oracle.
//!
//! This crate intentionally has no DataFusion dependency and exports no
//! `TableProvider`: execution integration remains Prisena/delta-rs-owned.

use delta_kernel::actions::{Metadata, Protocol};
use delta_kernel::scan::ScanBuilder;
use delta_kernel::snapshot::SnapshotRef;
use delta_kernel::table_configuration::TableConfiguration;
use delta_kernel::{DeltaResult, Engine};
use serde_json::Value;
use url::Url;

/// Compile against the semantic obligations a connector must preserve:
/// logical/physical schemas, row transforms, DVs and file selection are scan
/// output, not facts a generic Parquet directory listing can reconstruct.
pub fn inspect_scan_contract(snapshot: SnapshotRef, engine: &dyn Engine) -> DeltaResult<usize> {
    let scan = ScanBuilder::new(snapshot).build()?;
    let _logical_schema = scan.logical_schema();
    let _physical_schema = scan.physical_schema();
    let _physical_predicate = scan.physical_predicate();

    let mut batches = 0;
    for metadata in scan.scan_metadata(engine)? {
        let metadata = metadata?;
        let _file_transforms = &metadata.scan_file_transforms;
        batches += 1;
    }
    Ok(batches)
}

/// Independently validate a retained protocol/metadata pair with the current
/// official Delta Kernel and return its logical/physical top-level fields.
/// This is deliberately configuration-only: the published kernel package has
/// no public default Engine, so the spike does not invent a replay engine.
pub fn validate_configuration(
    protocol_action: Value,
    metadata_action: Value,
    table_root: Url,
    version: u64,
) -> Result<(Vec<String>, Vec<String>), Box<dyn std::error::Error>> {
    let protocol: Protocol = serde_json::from_value(protocol_action)?;
    let metadata: Metadata = serde_json::from_value(metadata_action)?;
    let configuration = TableConfiguration::try_new(metadata, protocol, table_root, version)?;
    let logical = configuration
        .logical_schema()
        .fields()
        .map(|field| field.name().to_owned())
        .collect();
    let physical = configuration
        .physical_schema()
        .fields()
        .map(|field| field.name().to_owned())
        .collect();
    Ok((logical, physical))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::Value;
    use url::Url;

    use super::validate_configuration;

    #[test]
    fn official_kernel_is_the_exact_oracle_version() {
        assert_eq!(env!("CARGO_PKG_NAME"), "prisena-delta-kernel-oracle-spike");
        // The exact dependency version is also frozen and checked in Cargo.lock.
        assert!(include_str!("../Cargo.toml").contains("=0.27.1"));
    }

    #[test]
    fn official_kernel_independently_resolves_logical_and_physical_mapping() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../test-data/delta/table_with_column_mapping");
        let log =
            std::fs::read_to_string(root.join("_delta_log/00000000000000000000.json")).unwrap();
        let actions: Vec<Value> = log
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let protocol = actions
            .iter()
            .find_map(|action| action.get("protocol").cloned())
            .unwrap();
        let metadata = actions
            .iter()
            .find_map(|action| action.get("metaData").cloned())
            .unwrap();
        let table_root = Url::from_directory_path(root.canonicalize().unwrap()).unwrap();
        let (logical, physical) =
            validate_configuration(protocol, metadata, table_root, 0).unwrap();
        assert_eq!(logical, ["Company Very Short", "Super Name"]);
        assert_eq!(
            physical,
            [
                "col-173b4db9-b5ad-427f-9e75-516aae37fbbb",
                "col-3877fd94-0973-4941-ac6b-646849a1ff65",
            ]
        );
    }
}
