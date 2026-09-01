use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use arrow_array::{Array, Int64Array, StringArray};
use datafusion::prelude::SessionContext;
use prisena_iceberg::{IcebergLocalOpen, IcebergTable};
use serde::Deserialize;

const OBSERVER_IMPLEMENTATION: &str = "Apache Iceberg Java";
const OBSERVER_VERSION: &str = "1.6.1";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Oracle {
    observer_implementation: String,
    observer_version: String,
    cases: Vec<OracleCase>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OracleCase {
    name: String,
    format_version: u8,
    table_root: String,
    metadata_json: String,
    metadata_sha256: String,
    table_uuid: String,
    snapshot_id: String,
    schema_id: i32,
    planned_data_files: u64,
    planned_delete_files: u64,
    planned_position_deletes: u64,
    planned_equality_deletes: u64,
    rows: Vec<OracleRow>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OracleRow {
    id: String,
    region: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output_root = env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("usage: prisena-iceberg-independent-observer-gate <observer-output-root>")?;
    let oracle_path = output_root.join("oracle.json");
    let oracle: Oracle = serde_json::from_slice(&fs::read(&oracle_path)?)?;

    if oracle.observer_implementation != OBSERVER_IMPLEMENTATION
        || oracle.observer_version != OBSERVER_VERSION
    {
        return Err(format!(
            "unexpected independent observer {} {}; expected {OBSERVER_IMPLEMENTATION} {OBSERVER_VERSION}",
            oracle.observer_implementation, oracle.observer_version
        )
        .into());
    }
    if oracle.cases.len() != 2 {
        return Err(format!(
            "expected exactly one v1 and one v2 case, got {}",
            oracle.cases.len()
        )
        .into());
    }

    let mut observed_versions = Vec::new();
    for case in &oracle.cases {
        verify_case(&output_root, case).await?;
        observed_versions.push(case.format_version);
    }
    observed_versions.sort_unstable();
    if observed_versions != [1, 2] {
        return Err(format!(
            "observer cases must cover Iceberg v1 and v2, got {observed_versions:?}"
        )
        .into());
    }

    println!(
        "independent Iceberg observer gate passed: {} {} / v1+v2 / exact Snapshot+schema / position+equality deletes",
        oracle.observer_implementation, oracle.observer_version
    );
    Ok(())
}

async fn verify_case(
    output_root: &Path,
    case: &OracleCase,
) -> Result<(), Box<dyn std::error::Error>> {
    let table_root = confined_join(output_root, &case.table_root)?;
    let metadata_json = confined_join(output_root, &case.metadata_json)?;
    let snapshot_id = case.snapshot_id.parse::<i64>()?;
    let table = IcebergTable::open_local(IcebergLocalOpen::new(
        &table_root,
        &metadata_json,
        snapshot_id,
    ))?;
    let overview = table.overview();

    assert_equal(
        &format!("{} table UUID", case.name),
        &case.table_uuid,
        &overview.bound_snapshot.table_uuid,
    )?;
    assert_equal(
        &format!("{} Snapshot ID", case.name),
        &case.snapshot_id,
        &overview.bound_snapshot.snapshot_id,
    )?;
    if case.schema_id != overview.bound_snapshot.schema_id {
        return Err(format!(
            "{} schema ID differs: Java={} Prisena={}",
            case.name, case.schema_id, overview.bound_snapshot.schema_id
        )
        .into());
    }
    assert_equal(
        &format!("{} metadata SHA-256", case.name),
        &case.metadata_sha256,
        &overview.bound_snapshot.metadata_sha256,
    )?;

    let query = table.query_provider().await?;
    let inventory = query.inventory();
    if inventory.planned_data_paths != case.planned_data_files
        || inventory.planned_delete_paths != case.planned_delete_files
        || inventory.planned_delete_associations != case.planned_delete_files
    {
        return Err(format!(
            "{} planned inventory differs: Java data/delete={}/{} Prisena data/delete/associations={}/{}/{}",
            case.name,
            case.planned_data_files,
            case.planned_delete_files,
            inventory.planned_data_paths,
            inventory.planned_delete_paths,
            inventory.planned_delete_associations
        )
        .into());
    }

    if case.format_version == 1 {
        if case.planned_delete_files != 0
            || case.planned_position_deletes != 0
            || case.planned_equality_deletes != 0
        {
            return Err("the v1 observer case unexpectedly contains delete files".into());
        }
    } else if case.planned_delete_files != 2
        || case.planned_position_deletes != 1
        || case.planned_equality_deletes != 1
    {
        return Err(format!(
            "the v2 observer must plan one position and one equality delete, got total/position/equality={}/{}/{}",
            case.planned_delete_files,
            case.planned_position_deletes,
            case.planned_equality_deletes
        )
        .into());
    }

    let context = SessionContext::new();
    context.register_table("data", query.table_provider())?;
    let batches = context
        .sql("SELECT id, region FROM data ORDER BY id")
        .await?
        .collect()
        .await?;
    let mut prisena_rows = Vec::new();
    for batch in batches {
        let ids = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .ok_or("Prisena query returned a non-Int64 id column")?;
        let regions = batch
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .ok_or("Prisena query returned a non-Utf8 region column")?;
        for row in 0..batch.num_rows() {
            if ids.is_null(row) || regions.is_null(row) {
                return Err("independent observer fixture columns are required".into());
            }
            prisena_rows.push(OracleRow {
                id: ids.value(row).to_string(),
                region: regions.value(row).to_owned(),
            });
        }
    }
    if prisena_rows != case.rows {
        return Err(format!(
            "{} delete-correct rows differ: Java={:?} Prisena={prisena_rows:?}",
            case.name, case.rows
        )
        .into());
    }
    query.validate_after_query().await?;
    Ok(())
}

fn confined_join(root: &Path, relative: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let relative = Path::new(relative);
    if relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err(format!("oracle path is not a confined relative path: {relative:?}").into());
    }
    Ok(root.join(relative))
}

fn assert_equal(
    label: &str,
    expected: &str,
    actual: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    if expected != actual {
        return Err(format!("{label} differs: Java={expected} Prisena={actual}").into());
    }
    Ok(())
}
