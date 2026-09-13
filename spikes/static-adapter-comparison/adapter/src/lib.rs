//! Real local Paimon implementation. No core or Tauri dependency.
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use comparison_contract::{AdapterFailure, Factory, Reply, Session};
use datafusion::execution::disk_manager::{DiskManagerBuilder, DiskManagerMode};
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use datafusion::prelude::{SQLOptions, SessionConfig, SessionContext};
use prisena_model::quick_look::QuickLookRequest;
use prisena_paimon::{PaimonSession, open_paimon_table_with_policy};
use serde::Deserialize;
use serde_json::{Value, json};

pub struct PaimonFactory;
impl Factory for PaimonFactory {
    fn format(&self) -> &'static str {
        "paimon"
    }
    fn open(&self, source: PathBuf) -> Reply<'_, Arc<dyn Session>> {
        Box::pin(async move {
            let policy = prisena_model::OpenBudgetPolicy::default();
            let session = tokio::time::timeout(
                Duration::from_secs(30),
                open_paimon_table_with_policy(source, 1, &policy),
            )
            .await
            .map_err(|_| AdapterFailure::discard_session("prototype Open timed out"))??;
            if !session.external_data_files().is_empty() {
                return Err("comparison supports only local Parquet-backed Paimon fixtures; external ORC/Avro child composition remains in production core".into());
            }
            Ok(Arc::new(PaimonAdapter {
                session,
                next_run: AtomicU64::new(1),
            }) as Arc<dyn Session>)
        })
    }
}

struct PaimonAdapter {
    session: PaimonSession,
    next_run: AtomicU64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    sql: String,
}

impl Session for PaimonAdapter {
    fn dispatch<'a>(&'a self, operation: &'a str, arguments: Value) -> Reply<'a, Value> {
        Box::pin(async move {
            let value = match operation {
                "overview" => {
                    serde_json::from_value::<Empty>(arguments).map_err(|e| e.to_string())?;
                    serde_json::to_value(self.session.overview()).map_err(|e| e.to_string())?
                }
                "currentRevision" => {
                    serde_json::from_value::<Empty>(arguments).map_err(|e| e.to_string())?;
                    serde_json::to_value(self.session.current_revision_root())
                        .map_err(|e| e.to_string())?
                }
                "quickLook" => {
                    let request: QuickLookRequest =
                        serde_json::from_value(arguments).map_err(|e| e.to_string())?;
                    serde_json::to_value(self.session.quick_look_account(&request)?)
                        .map_err(|e| e.to_string())?
                }
                "query" => {
                    let query: Query =
                        serde_json::from_value(arguments).map_err(|e| e.to_string())?;
                    if query.sql.len() > 16 * 1024 {
                        return Err("SQL exceeds 16 KiB".into());
                    }
                    self.query(query.sql).await?
                }
                _ => return Err("unsupported Paimon operation".into()),
            };
            if serde_json::to_vec(&value).map_err(|e| e.to_string())?.len() > 8 * 1024 * 1024 {
                return Err("prototype result exceeds 8 MiB".into());
            }
            Ok(value)
        })
    }
}

impl PaimonAdapter {
    async fn query(&self, sql: String) -> comparison_contract::Result<Value> {
        // Match production's local pinned-provider guards on both sides of
        // execution. Never return a completed Run after its source changed.
        self.session.ensure_snapshot_present()?;
        self.session.ensure_live_sources_unchanged()?;
        let pinned = self.session.queryable()?.clone();
        let runtime = RuntimeEnvBuilder::new()
            .with_memory_limit(256 * 1024 * 1024, 1.0)
            .with_disk_manager_builder(
                DiskManagerBuilder::default().with_mode(DiskManagerMode::Disabled),
            )
            .build_arc()
            .map_err(|e| e.to_string())?;
        let context = SessionContext::new_with_config_rt(
            SessionConfig::new()
                .with_target_partitions(1)
                .with_batch_size(1024),
            runtime,
        );
        let provider =
            paimon_datafusion::PaimonTableProvider::try_new(pinned).map_err(|e| e.to_string())?;
        context
            .register_table("data", Arc::new(provider))
            .map_err(|e| e.to_string())?;
        let options = SQLOptions::new()
            .with_allow_ddl(false)
            .with_allow_dml(false)
            .with_allow_statements(false);
        let dataframe = context
            .sql_with_options(&sql, options)
            .await
            .map_err(|e| e.to_string())?;
        if dataframe.schema().fields().len() > 64 {
            return Err("query exceeds 64 output columns".into());
        }
        let run_id = format!(
            "comparison-run-{}",
            self.next_run.fetch_add(1, Ordering::Relaxed)
        );
        let output = tokio::time::timeout(
            Duration::from_secs(30),
            prisena_query::execute_datafusion_run(&context, dataframe, &run_id, 32),
        )
        .await
        .map_err(|_| AdapterFailure::discard_session("prototype Query timed out"))??;
        self.session.ensure_snapshot_present()?;
        self.session.ensure_live_sources_unchanged()?;
        Ok(json!({
            "runId":run_id, "planEvidence":output.plan_evidence, "columns":output.columns,
            "rows":output.rows, "totalRows":output.total_rows, "totalBatches":output.total_batches,
            "batches":output.batches
        }))
    }
}
