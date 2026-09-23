//! DataFusion belongs to the default Worker. The redirect host sees only the
//! engine-neutral catalog and Run envelope declared by the contract crate.

use std::sync::Arc;

use datafusion::catalog::TableProvider;
use datafusion::execution::context::SessionContext;
use datafusion::execution::disk_manager::{DiskManagerBuilder, DiskManagerMode};
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use datafusion::prelude::{SQLOptions, SessionConfig};
use prisena_format_plugin_contract::{QuerySettingValueV1, QuerySettingsSnapshotV1};
use prisena_query::{
    ExecutionCooperation, ExecutionRetentionLimits, ExecutionRunOutput,
    execute_datafusion_run_with_limits_and_cooperation,
};
use serde::Serialize;

const BYTES_PER_MEBIBYTE: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DataFusionSettings {
    pub memory_limit_mib: Option<u64>,
    pub disk_spill: bool,
    pub target_partitions: u64,
    pub batch_size: u64,
    pub parquet_pushdown_filters: bool,
    /// Internal execution bound; the public settings snapshot remains unchanged.
    pub enforce_batch_size_in_joins: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ObservedEngineOption {
    pub key: String,
    pub value: Option<String>,
    pub description: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DataFusionQueryOutput {
    pub execution: ExecutionRunOutput,
    pub observed_engine_options: Vec<ObservedEngineOption>,
}

impl DataFusionSettings {
    pub(crate) fn decode(snapshot: &QuerySettingsSnapshotV1) -> Result<Self, &'static str> {
        let mut memory_limit_mib = None;
        let mut disk_spill = None;
        let mut target_partitions = None;
        let mut batch_size = None;
        let mut parquet_pushdown_filters = None;
        for value in &snapshot.values {
            match value {
                QuerySettingValueV1::NullableInteger { key, value }
                    if key == "queryEngine.memoryLimitMib" =>
                {
                    memory_limit_mib = Some(value.map(|value| value as u64));
                }
                QuerySettingValueV1::Boolean { key, value } if key == "queryEngine.diskSpill" => {
                    disk_spill = Some(*value);
                }
                QuerySettingValueV1::Integer { key, value }
                    if key == "queryEngine.targetPartitions" =>
                {
                    target_partitions = Some(*value as u64);
                }
                QuerySettingValueV1::Integer { key, value } if key == "queryEngine.batchSize" => {
                    batch_size = Some(*value as u64);
                }
                QuerySettingValueV1::Boolean { key, value }
                    if key == "queryEngine.parquetPushdownFilters" =>
                {
                    parquet_pushdown_filters = Some(*value);
                }
                _ => return Err("unsupported-query-setting"),
            }
        }
        Ok(Self {
            memory_limit_mib: memory_limit_mib.ok_or("missing-memory-limit")?,
            disk_spill: disk_spill.ok_or("missing-disk-spill")?,
            target_partitions: target_partitions.ok_or("missing-target-partitions")?,
            batch_size: batch_size.ok_or("missing-batch-size")?,
            parquet_pushdown_filters: parquet_pushdown_filters.ok_or("missing-parquet-pushdown")?,
            enforce_batch_size_in_joins: false,
        })
    }
}

pub(crate) fn execute_query(
    provider: Arc<dyn TableProvider>,
    sql: &str,
    run_id: &str,
    settings: DataFusionSettings,
    retention: ExecutionRetentionLimits,
) -> Result<DataFusionQueryOutput, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("Could not create the Query runtime: {error}"))?;
    runtime.block_on(execute_query_async(
        provider, sql, run_id, settings, retention,
    ))
}

pub(crate) async fn execute_query_async(
    provider: Arc<dyn TableProvider>,
    sql: &str,
    run_id: &str,
    settings: DataFusionSettings,
    retention: ExecutionRetentionLimits,
) -> Result<DataFusionQueryOutput, String> {
    let context = build_context(settings)
        .map_err(|error| format!("Could not configure DataFusion: {error}"))?;
    context
        .register_table("data", provider)
        .map_err(|error| format!("Could not register the Session provider: {error}"))?;
    let options = SQLOptions::new()
        .with_allow_ddl(false)
        .with_allow_dml(false)
        .with_allow_statements(false);
    let dataframe = context
        .sql_with_options(sql, options)
        .await
        .map_err(|error| format!("Read-only Query planning failed: {error}"))?;
    let observed_engine_options = observe_engine_options(&context);
    let cooperation = if settings.enforce_batch_size_in_joins {
        ExecutionCooperation::CrossJoins
    } else {
        ExecutionCooperation::EngineDefault
    };
    let execution = execute_datafusion_run_with_limits_and_cooperation(
        &context,
        dataframe,
        run_id,
        retention,
        cooperation,
    )
    .await?;
    Ok(DataFusionQueryOutput {
        execution,
        observed_engine_options,
    })
}

fn build_context(settings: DataFusionSettings) -> datafusion::error::Result<SessionContext> {
    let mut config = SessionConfig::new()
        .with_batch_size(settings.batch_size as usize)
        .with_enforce_batch_size_in_joins(settings.enforce_batch_size_in_joins)
        .with_information_schema(true);
    if settings.target_partitions > 0 {
        config = config.with_target_partitions(settings.target_partitions as usize);
    }
    let options = config.options_mut();
    options.execution.parquet.pushdown_filters = settings.parquet_pushdown_filters;
    options.execution.parquet.reorder_filters = settings.parquet_pushdown_filters;
    options.execution.enable_recursive_ctes = false;

    let mut runtime = RuntimeEnvBuilder::new();
    if let Some(memory_limit_mib) = settings.memory_limit_mib {
        let bytes = usize::try_from(memory_limit_mib)
            .unwrap_or(usize::MAX)
            .saturating_mul(BYTES_PER_MEBIBYTE);
        runtime = runtime.with_memory_limit(bytes, 1.0);
    }
    if !settings.disk_spill {
        runtime = runtime.with_disk_manager_builder(
            DiskManagerBuilder::default().with_mode(DiskManagerMode::Disabled),
        );
    }
    Ok(SessionContext::new_with_config_rt(
        config,
        Arc::new(runtime.build()?),
    ))
}

fn observe_engine_options(context: &SessionContext) -> Vec<ObservedEngineOption> {
    let state = context.state();
    let mut options = state
        .config()
        .options()
        .entries()
        .into_iter()
        .map(|entry| ObservedEngineOption {
            key: entry.key,
            value: entry.value,
            description: entry.description.to_owned(),
        })
        .collect::<Vec<_>>();
    options.sort_by(|left, right| left.key.cmp(&right.key));
    options
}

#[cfg(test)]
mod tests {
    use super::*;
    use datafusion::arrow::array::UInt64Array;
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use datafusion::arrow::record_batch::RecordBatch;
    use datafusion::datasource::MemTable;
    use prisena_format_plugin_contract::{QueryProfileIdentityV1, Sha256Digest};

    fn settings() -> QuerySettingsSnapshotV1 {
        QuerySettingsSnapshotV1 {
            schema: QueryProfileIdentityV1 {
                profile_id: "settings.datafusion.lifecycle.v1".into(),
                sha256: Sha256Digest("1".repeat(64)),
            },
            values: vec![
                QuerySettingValueV1::NullableInteger {
                    key: "queryEngine.memoryLimitMib".into(),
                    value: None,
                },
                QuerySettingValueV1::Boolean {
                    key: "queryEngine.diskSpill".into(),
                    value: true,
                },
                QuerySettingValueV1::Integer {
                    key: "queryEngine.targetPartitions".into(),
                    value: 1,
                },
                QuerySettingValueV1::Integer {
                    key: "queryEngine.batchSize".into(),
                    value: 512,
                },
                QuerySettingValueV1::Boolean {
                    key: "queryEngine.parquetPushdownFilters".into(),
                    value: false,
                },
            ],
        }
    }

    #[test]
    fn executes_one_physical_plan_and_observes_the_complete_engine_configuration() {
        let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::UInt64, false)]));
        let batch = RecordBatch::try_new(
            Arc::clone(&schema),
            vec![Arc::new(UInt64Array::from(vec![1, 2, 3]))],
        )
        .unwrap();
        let provider = Arc::new(MemTable::try_new(schema, vec![vec![batch]]).unwrap());
        let output = execute_query(
            provider,
            "select sum(id) as total from data",
            "run-test",
            DataFusionSettings::decode(&settings()).unwrap(),
            ExecutionRetentionLimits {
                rows: 8,
                batch_summaries: 8,
                cell_characters: 32,
            },
        )
        .unwrap();
        assert_eq!(output.execution.total_rows, 1);
        assert_eq!(output.execution.rows[0][0], serde_json::json!("6"));
        assert!(output.observed_engine_options.len() > 100);
        assert!(
            output
                .observed_engine_options
                .iter()
                .all(|option| option.key.starts_with("datafusion."))
        );
    }

    #[test]
    fn read_only_admission_rejects_writes_in_the_worker() {
        let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::UInt64, false)]));
        let provider = Arc::new(MemTable::try_new(schema, vec![vec![]]).unwrap());
        let error = match execute_query(
            provider,
            "create table forbidden(x int)",
            "run-test",
            DataFusionSettings::decode(&settings()).unwrap(),
            ExecutionRetentionLimits::managed_defaults(8),
        ) {
            Ok(_) => panic!("write statement must be rejected"),
            Err(error) => error,
        };
        assert!(error.contains("Read-only Query planning failed"));
    }
}
