//! Independent compatibility observations over trusted archived Paimon metadata.
//!
//! The existing legacy checked OCF path is exercised here, not Complete record
//! admission, resource accounting, Paimon normalization or application authority.

#[cfg(test)]
mod tests {
    use arrow_array::{Array, Int32Array};
    use prisena_ocf::{OcfOpenBudget, OcfReadBudget, inspect, read_batches};
    use std::{fs, io::Cursor, path::PathBuf};

    fn manifest_paths() -> Vec<PathBuf> {
        let inventory: serde_json::Value =
            serde_json::from_str(include_str!("../../fixtures/inventory.json")).unwrap();
        inventory["files"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|record| {
                let path = record["path"].as_str().unwrap();
                path.contains("/manifest/").then(|| {
                    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("../fixtures")
                        .join(path)
                })
            })
            .collect()
    }

    fn open_budget() -> OcfOpenBudget {
        OcfOpenBudget {
            max_source_bytes: 64 * 1024,
            max_header_bytes: 32 * 1024,
            max_retained_bytes: 1024 * 1024,
            max_metadata_entries: 16,
            max_schema_nodes: 512,
            max_schema_depth: 32,
            max_string_bytes: 32 * 1024,
            max_blocks: 16,
            max_stored_block_bytes: 64 * 1024,
            max_records_per_block: 256,
            max_total_records: 256,
        }
    }

    fn read_budget() -> OcfReadBudget {
        OcfReadBudget {
            max_source_bytes: 64 * 1024,
            max_stored_block_bytes: 64 * 1024,
            max_decoded_block_bytes: 256 * 1024,
            max_records_per_block: 256,
            max_collection_items: 4096,
            max_value_bytes: 64 * 1024,
            max_decode_values: 64 * 1024,
            max_batch_bytes: 2 * 1024 * 1024,
            max_expanded_schema_bytes: 256 * 1024,
            max_rows: 256,
            batch_size: 64,
        }
    }

    #[test]
    fn archived_paimon_manifests_cross_the_current_checked_ocf_arrow_cohort() {
        let paths = manifest_paths();
        assert_eq!(paths.len(), 50);
        let mut total_records = 0;
        let mut zstd_files = 0;
        for path in &paths {
            let bytes = fs::read(path).unwrap();
            let mut source = Cursor::new(&bytes);
            let capture = inspect(&mut source, bytes.len() as u64, &open_budget(), &mut || {
                Ok(())
            })
            .unwrap_or_else(|error| panic!("{} framing: {error}", path.display()));
            if capture.compression == "zstandard" {
                zstd_files += 1;
            }
            let rows = read_batches(source, &capture, read_budget(), None, || Ok(()))
                .unwrap_or_else(|error| panic!("{} reader: {error}", path.display()))
                .map(|batch| {
                    let batch = batch.unwrap_or_else(|error| {
                        panic!("{} decode: {error}", path.display());
                    });
                    let versions = batch
                        .column_by_name("_VERSION")
                        .expect("Paimon manifest version field")
                        .as_any()
                        .downcast_ref::<Int32Array>()
                        .expect("Paimon version is INT");
                    let expected = if path
                        .file_name()
                        .unwrap()
                        .as_encoded_bytes()
                        .starts_with(b"index-")
                    {
                        1
                    } else {
                        2
                    };
                    assert_eq!(versions.null_count(), 0, "{}", path.display());
                    assert!(versions.values().iter().all(|value| *value == expected));
                    batch.num_rows() as u64
                })
                .sum::<u64>();
            assert_eq!(rows, capture.total_rows, "{}", path.display());
            total_records += rows;
        }
        assert_eq!(zstd_files, 50);
        assert_eq!(total_records, 79);
        println!(
            "{} OCF metadata files, {zstd_files} Zstandard, {total_records} decoded records; no Paimon semantic/admission claim",
            paths.len()
        );
    }

    #[test]
    fn a_smaller_full_scan_row_budget_refuses_before_record_production() {
        for path in manifest_paths() {
            let bytes = fs::read(&path).unwrap();
            let mut source = Cursor::new(&bytes);
            let capture = inspect(&mut source, bytes.len() as u64, &open_budget(), &mut || {
                Ok(())
            })
            .unwrap();
            if capture.total_rows == 0 {
                continue;
            }
            let budget = OcfReadBudget {
                max_rows: capture.total_rows as usize - 1,
                ..read_budget()
            };
            let result = read_batches(source, &capture, budget, None, || Ok(()));
            assert!(matches!(result, Err(error) if error.contains("admitted total record budget")));
            return;
        }
        panic!("fixture must contain a nonempty manifest");
    }
}
