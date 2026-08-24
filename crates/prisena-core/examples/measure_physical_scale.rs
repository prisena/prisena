//! Measure format-native physical populations with the production leaf parsers.

use std::path::{Path, PathBuf};

use prisena_avro::{LocalAvroInput, stage_avro_open};
use prisena_capture::{CaptureLimits, CaptureRuntime};
use prisena_model::OpenBudgetPolicy;
use prisena_orc::{LocalOrcInput, OrcOpenPolicy, stage_orc_open};

fn files_below(root: &Path, extension: &str) -> Result<Vec<PathBuf>, String> {
    fn visit(path: &Path, extension: &str, output: &mut Vec<PathBuf>) -> Result<(), String> {
        for entry in std::fs::read_dir(path).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            if path.is_dir() {
                visit(&path, extension, output)?;
            } else if path.extension().and_then(|value| value.to_str()) == Some(extension) {
                output.push(path);
            }
        }
        Ok(())
    }
    let mut output = Vec::new();
    visit(root, extension, &mut output)?;
    output.sort();
    Ok(output)
}

fn runtime(policy: &OpenBudgetPolicy, id: &str) -> Result<CaptureRuntime, String> {
    CaptureRuntime::new(
        id,
        CaptureLimits {
            retained_bytes: policy.common.session_retained_bytes,
            accounted_high_water_bytes: policy.common.attempt_accounted_high_water_bytes,
            metadata_source_read_bytes: policy.common.metadata_source_read_bytes,
            witnessed_subjects: policy.common.witnessed_subjects,
            provider_paths: policy.common.provider_paths,
            opaque_handles: policy.common.opaque_handles,
            deadline_millis: policy.common.deadline_millis,
            max_blocking_tasks: policy.common.max_blocking_tasks,
            max_open_subjects: policy.common.max_open_subjects,
        },
    )
    .map_err(|error| error.to_string())
}

#[tokio::main]
async fn main() -> Result<(), String> {
    let roots = std::env::args()
        .skip(1)
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    if roots.is_empty() {
        return Err("usage: measure_physical_scale TABLE_DIR...".to_owned());
    }
    let policy = OpenBudgetPolicy::default();
    for root in roots {
        let label = root
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("table");
        let orc_files = files_below(&root, "orc")?;
        let avro_files = files_below(&root, "avro")?;
        let mut orc_records = 0_u64;
        let mut orc_retained = 0_u64;
        for (ordinal, path) in orc_files.iter().enumerate() {
            let staged = stage_orc_open(
                LocalOrcInput::new(
                    tokio::fs::File::open(path)
                        .await
                        .map_err(|error| error.to_string())?,
                ),
                &format!("measure-orc-{ordinal}"),
                OrcOpenPolicy::from_budget(&policy.orc)?,
                &runtime(&policy, &format!("measure-orc-{ordinal}"))?,
            )
            .await?;
            orc_records = orc_records
                .checked_add(
                    u64::try_from(staged.subject.overview().normalized_records)
                        .map_err(|_| "ORC population overflow")?,
                )
                .ok_or("ORC population overflow")?;
            orc_retained = orc_retained
                .checked_add(staged.subject.retained_bytes())
                .ok_or("ORC retained overflow")?;
            if std::env::var_os("PAIMON_MEASURE_FILES").is_some() {
                eprintln!(
                    "FILE\t{}\tnormalizedRecords={}\ttypes={}\tstripes={}\tcolumns={}\tstreams={}\tstatistics={}\trowIndexCoverage={}\tbloomCoverage={}\tretainedBytes={}",
                    path.display(),
                    staged.subject.overview().normalized_records,
                    staged.subject.overview().type_count,
                    staged.subject.overview().stripe_count,
                    staged.subject.structure().columns.len(),
                    staged.subject.overview().stream_count,
                    staged.subject.overview().statistic_records,
                    staged.subject.overview().row_index_coverage_records,
                    staged.subject.overview().bloom_coverage_records,
                    staged.subject.retained_bytes(),
                );
                eprintln!(
                    "STRIPE_ROWS\t{}\t{}",
                    path.display(),
                    staged
                        .subject
                        .structure()
                        .stripes
                        .iter()
                        .map(|stripe| stripe.rows.to_string())
                        .collect::<Vec<_>>()
                        .join(","),
                );
            }
        }
        let mut avro_blocks = 0_u64;
        let mut avro_retained = 0_u64;
        for (ordinal, path) in avro_files.iter().enumerate() {
            let staged = stage_avro_open(
                LocalAvroInput::new(
                    tokio::fs::File::open(path)
                        .await
                        .map_err(|error| error.to_string())?,
                ),
                &format!("measure-avro-{ordinal}"),
                &policy.avro,
                &runtime(&policy, &format!("measure-avro-{ordinal}"))?,
            )
            .await?;
            avro_blocks = avro_blocks
                .checked_add(
                    u64::try_from(staged.subject.overview().block_count)
                        .map_err(|_| "Avro population overflow")?,
                )
                .ok_or("Avro population overflow")?;
            avro_retained = avro_retained
                .checked_add(staged.subject.retained_bytes())
                .ok_or("Avro retained overflow")?;
        }
        println!(
            "{label}\torcFiles={}\torcNormalizedRecords={orc_records}\torcRetainedBytes={orc_retained}\tavroFiles={}\tavroBlocks={avro_blocks}\tavroRetainedBytes={avro_retained}",
            orc_files.len(),
            avro_files.len(),
        );
    }
    Ok(())
}
