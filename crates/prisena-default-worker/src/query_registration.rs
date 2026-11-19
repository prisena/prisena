//! One admitted Query binding, programmatic registration and plan-derived names.
use std::collections::BTreeSet;
use std::sync::Arc;

use datafusion::catalog::TableProvider;
use datafusion::catalog::memory::MemorySchemaProvider;
use datafusion::common::TableReference;
use datafusion::common::tree_node::TreeNodeRecursion;
use datafusion::logical_expr::LogicalPlan;
use datafusion::prelude::SessionContext;
use prisena_format_plugin_contract::QueryTableLayoutV1;
use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::document::{
    MAX_QUERY_CATALOG_TABLES, MAX_QUERY_TABLES, QueryRelationV1, quote_query_relation,
    valid_query_identifier, valid_query_table_name,
};
use prisena_plugin_sdk::adapter::{MetadataTable, QueryBinding, QueryTableGuard, SchemaQueryTable};

use crate::query_engine::QueryFailure;

enum Providers {
    Data {
        provider: Arc<dyn TableProvider>,
        metadata: Vec<MetadataTable>,
    },
    Schemas(Vec<SchemaQueryTable>),
}

/// The single common facts/guard owner; every refusal and unwind requests stop.
pub(super) struct BoundQueryBinding {
    pub source_revision: String,
    pub revision_id: String,
    pub binding_profile_id: &'static str,
    // Providers retain original schemas and must retire before the guard can
    // return their payment. Drop still requests stop before either field drops.
    providers: Providers,
    pub guard: Arc<dyn QueryTableGuard>,
}

impl Drop for BoundQueryBinding {
    fn drop(&mut self) {
        self.guard.request_stop();
    }
}

impl BoundQueryBinding {
    pub fn admit(
        binding: QueryBinding,
        expected: QueryTableLayoutV1,
    ) -> Result<Self, AdapterFailure> {
        let (actual, bound) = match binding {
            QueryBinding::Data(table) => (
                QueryTableLayoutV1::DataWithMetadata,
                Self {
                    source_revision: table.source_revision,
                    revision_id: table.revision_id,
                    binding_profile_id: table.binding_profile_id,
                    guard: table.guard,
                    providers: Providers::Data {
                        provider: table.provider,
                        metadata: table.metadata,
                    },
                },
            ),
            QueryBinding::Schemas(catalog) => (
                QueryTableLayoutV1::SchemaQualified,
                Self {
                    source_revision: catalog.source_revision,
                    revision_id: catalog.revision_id,
                    binding_profile_id: catalog.binding_profile_id,
                    guard: catalog.guard,
                    providers: Providers::Schemas(catalog.tables),
                },
            ),
        };
        if actual != expected {
            return Err(AdapterFailure::new("queryTableLayoutMismatch", "query"));
        }
        match &bound.providers {
            Providers::Data { metadata, .. } => check_metadata_tables(metadata)?,
            Providers::Schemas(tables) => {
                if tables.len() > MAX_QUERY_CATALOG_TABLES {
                    return Err(AdapterFailure::new("queryCatalogInvalid", "query"));
                }
                let mut names = BTreeSet::new();
                for table in tables {
                    if !valid_query_identifier(&table.schema)
                        || !valid_query_identifier(&table.table)
                        || !names.insert((&table.schema, &table.table))
                    {
                        return Err(AdapterFailure::new("queryCatalogInvalid", "query"));
                    }
                }
            }
        }
        Ok(bound)
    }

    pub fn register(&self, context: &SessionContext) -> Result<RegisteredTables, QueryFailure> {
        let information_schema = context.state().config_options().catalog.information_schema;
        if information_schema != matches!(&self.providers, Providers::Data { .. }) {
            return Err(QueryFailure::Execution(
                "The Query context does not match its declared table layout".into(),
            ));
        }
        match &self.providers {
            Providers::Data { provider, metadata } => {
                register_legacy(context, Arc::clone(provider), metadata)
            }
            Providers::Schemas(tables) => {
                let state = context.state();
                let config = &state.config_options().catalog;
                let catalog = context.catalog(&config.default_catalog).ok_or_else(|| {
                    QueryFailure::Execution("The Query catalog is unavailable".into())
                })?;
                let mut schemas = BTreeSet::new();
                let mut registered = Vec::with_capacity(tables.len());
                for table in tables {
                    if schemas.insert(table.schema.as_str()) {
                        if let Some(existing) = catalog.schema(&table.schema) {
                            // Only the fresh context's known-empty default
                            // schema may be merged; no existing table is replaced.
                            if table.schema != config.default_schema
                                || !existing.table_names().is_empty()
                            {
                                return Err(QueryFailure::Execution(
                                    "The Query schema already exists".into(),
                                ));
                            }
                        } else if catalog
                            .register_schema(&table.schema, Arc::new(MemorySchemaProvider::new()))
                            .map_err(registration_failure)?
                            .is_some()
                        {
                            return Err(QueryFailure::Execution(
                                "The Query schema was replaced".into(),
                            ));
                        }
                    }
                    let relation = QueryRelationV1 {
                        schema: table.schema.clone(),
                        table: table.table.clone(),
                    };
                    registered.push(register_one(
                        context,
                        TableReference::partial(table.schema.clone(), table.table.clone()),
                        Arc::clone(&table.provider),
                        quote_query_relation(&relation),
                    )?);
                }
                Ok(RegisteredTables(registered))
            }
        }
    }
}

pub(super) fn check_metadata_tables(tables: &[MetadataTable]) -> Result<(), AdapterFailure> {
    let mut names = BTreeSet::new();
    if tables.len() <= MAX_QUERY_TABLES
        && tables
            .iter()
            .all(|table| valid_query_table_name(table.name) && names.insert(table.name))
    {
        Ok(())
    } else {
        Err(AdapterFailure::new("queryTableInvalid", "query"))
    }
}

pub(super) fn register_legacy(
    context: &SessionContext,
    provider: Arc<dyn TableProvider>,
    metadata: &[MetadataTable],
) -> Result<RegisteredTables, QueryFailure> {
    check_metadata_tables(metadata)
        .map_err(|_| QueryFailure::Execution("The Query table declaration is invalid".into()))?;
    std::iter::once(("data", provider))
        .chain(
            metadata
                .iter()
                .map(|table| (table.name, Arc::clone(&table.provider))),
        )
        .map(|(name, provider)| {
            register_one(
                context,
                TableReference::bare(name),
                provider,
                name.to_owned(),
            )
        })
        .collect::<Result<Vec<_>, _>>()
        .map(RegisteredTables)
}

fn registration_failure(error: datafusion::error::DataFusionError) -> QueryFailure {
    QueryFailure::Execution(format!("Could not register the Query table: {error}"))
}

struct RegisteredTable {
    key: (String, String, String),
    label: String,
}

pub(super) struct RegisteredTables(Vec<RegisteredTable>);

fn register_one(
    context: &SessionContext,
    reference: TableReference,
    provider: Arc<dyn TableProvider>,
    label: String,
) -> Result<RegisteredTable, QueryFailure> {
    if context
        .register_table(reference.clone(), provider)
        .map_err(registration_failure)?
        .is_some()
    {
        return Err(QueryFailure::Execution(
            "The Query table already exists".into(),
        ));
    }
    let state = context.state();
    let config = &state.config_options().catalog;
    let resolved = reference.resolve(&config.default_catalog, &config.default_schema);
    Ok(RegisteredTable {
        key: (
            resolved.catalog.to_string(),
            resolved.schema.to_string(),
            resolved.table.to_string(),
        ),
        label,
    })
}

impl RegisteredTables {
    pub fn labels(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|table| table.label.as_str())
    }

    /// Inspect the actual resolved logical plan, including scalar subqueries.
    /// Aliases/CTEs/self-joins never create additional registration identities.
    pub fn tables_read(&self, context: &SessionContext, plan: &LogicalPlan) -> Vec<String> {
        let state = context.state();
        let config = &state.config_options().catalog;
        let mut read = BTreeSet::new();
        let _ = plan.apply_with_subqueries(|node| {
            if let LogicalPlan::TableScan(scan) = node {
                let resolved = scan
                    .table_name
                    .clone()
                    .resolve(&config.default_catalog, &config.default_schema);
                if let Some(ordinal) = self.0.iter().position(|table| {
                    table.key.0 == resolved.catalog.as_ref()
                        && table.key.1 == resolved.schema.as_ref()
                        && table.key.2 == resolved.table.as_ref()
                }) {
                    // The retained read set is bounded by the admitted
                    // registrations, regardless of other engine TableScans.
                    read.insert(ordinal);
                }
            }
            Ok(TreeNodeRecursion::Continue)
        });
        self.0
            .iter()
            .enumerate()
            .filter(|(ordinal, _)| read.contains(ordinal))
            .map(|(_, table)| table.label.clone())
            .collect()
    }
}

#[cfg(test)]
#[path = "query_registration_value_drop_tests.rs"]
pub(super) mod value_drop_tests;
