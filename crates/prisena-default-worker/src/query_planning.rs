//! Read-only admission and the public explanations owned by the Query planner.

use std::collections::BTreeSet;
use std::fmt::{self, Write as _};
use std::ops::ControlFlow;

use datafusion::common::tree_node::TreeNodeRecursion;
use datafusion::common::{DataFusionError, TableReference};
use datafusion::dataframe::DataFrame;
use datafusion::execution::SessionState;
use datafusion::logical_expr::{LogicalPlan, ShowKind};
use datafusion::prelude::{SQLOptions, SessionContext};
use datafusion::sql::sqlparser::ast::{TableFactor, Visit, Visitor};
use datafusion::sql::{parser::Statement, planner::object_name_to_table_reference};
use prisena_format_plugin_contract::{
    MAX_DEVELOPER_DETAIL_BYTES, MAX_OPERATION_DIAGNOSTIC_BYTES, OperationDiagnosticV1,
    OperationFailureStage, QueryPlanningCategory,
};
use prisena_format_worker_runtime::UnclassifiedDetailScope;

use crate::query_engine::QueryFailure;
use crate::query_registration::RegisteredTables;

pub(super) async fn plan_read_only_query(
    context: &SessionContext,
    registered: &RegisteredTables,
    sql: &str,
    developer_detail: Option<UnclassifiedDetailScope<'_>>,
) -> Result<DataFrame, QueryFailure> {
    // Use the same plan, admission and execution sequence as sql_with_options
    // so that the read-only verdict itself owns the public category.
    let plan = {
        let state = context.state();
        state.create_logical_plan(sql).await.map_err(|error| {
            let classified = if matches!(engine_error_leaf(&error), Some(DataFusionError::Plan(_)))
            {
                unknown_table_diagnostic(&state, registered, sql)
            } else {
                None
            };
            planning_failure(&error, classified, developer_detail)
        })?
    };
    // DataFusion 56 plans SHOW statements and answers them from its virtual
    // information schema even while that schema is off; 55.1 failed them at
    // planning. Keep failing them the same way, so a Query cannot list the
    // session's catalog, functions or settings. DESCRIBE stays accepted.
    if shows_session_state(&plan) {
        let error = DataFusionError::Plan("SHOW statements are not supported".to_string());
        return Err(planning_failure(&error, None, developer_detail));
    }
    let options = SQLOptions::new()
        .with_allow_ddl(false)
        .with_allow_dml(false)
        .with_allow_statements(false);
    if options.verify_plan(&plan).is_err() {
        return Err(QueryFailure::Planning(
            OperationDiagnosticV1::public_planning_message(
                QueryPlanningCategory::ReadOnlyRequired,
                "Prisena accepts only read-only queries.",
            ),
        ));
    }
    context
        .execute_logical_plan(plan)
        .await
        .map_err(|error| planning_failure(&error, None, developer_detail))
}

/// Whether any node of the plan, an EXPLAIN's included, is a SHOW other than
/// DESCRIBE.
fn shows_session_state(plan: &LogicalPlan) -> bool {
    let mut found = false;
    let _ = plan.apply_with_subqueries(|node| {
        if let LogicalPlan::Show(show) = node
            && !matches!(show.kind, ShowKind::Describe { .. })
        {
            found = true;
            return Ok(TreeNodeRecursion::Stop);
        }
        Ok(TreeNodeRecursion::Continue)
    });
    found
}

fn planning_failure(
    error: &DataFusionError,
    classified: Option<OperationDiagnosticV1>,
    developer_detail: Option<UnclassifiedDetailScope<'_>>,
) -> QueryFailure {
    let public = classified.or_else(|| public_planning_diagnostic(error));
    if public.is_none()
        && let Some(scope) = developer_detail
        && let Some(DataFusionError::Plan(cause)) = engine_error_leaf(error)
        && let Some(detail) = scope.format_message(format_args!("{}", engine_error_message(cause)))
    {
        return QueryFailure::UnclassifiedPlanning(detail);
    }
    QueryFailure::Planning(public)
}

pub(super) fn engine_error_message(message: &str) -> &str {
    let separator = DataFusionError::BACK_TRACE_SEP;
    let prefix_end = message.floor_char_boundary(MAX_DEVELOPER_DETAIL_BYTES + separator.len());
    message[..prefix_end]
        .split_once(separator)
        .map_or(message, |(reason, _)| reason)
}

fn unknown_table_diagnostic(
    state: &SessionState,
    registered: &RegisteredTables,
    sql: &str,
) -> Option<OperationDiagnosticV1> {
    // Resolve only on a failed plan. The engine's resolver handles the actual
    // dialect, qualification, CTE scope and identifier normalization.
    let parser = &state.config_options().sql_parser;
    let statement = state.sql_to_statement(sql, &parser.dialect).ok()?;
    let mut inner = &statement;
    while let Statement::Explain(explain) = inner {
        inner = &explain.statement;
    }
    let Statement::Statement(ast) = inner else {
        return None;
    };
    let mut submitted = SubmittedTables {
        normalize: parser.enable_ident_normalization,
        tables: BTreeSet::new(),
        functions: BTreeSet::new(),
    };
    if ast.visit(&mut submitted).is_break() || submitted.tables.is_empty() {
        return None;
    }
    let missing = state
        .resolve_table_references(&statement)
        .ok()?
        .into_iter()
        .filter(|reference| {
            // The resolver also reports synthetic SHOW relations and table
            // functions. A name used in both roles is ambiguous here.
            submitted.tables.contains(reference)
                && !submitted.functions.contains(reference)
                && !state
                    .schema_for_ref(reference.clone())
                    .is_ok_and(|schema| schema.table_exist(reference.table()))
        })
        .min_by(|left, right| table_parts(left).cmp(&table_parts(right)))?;

    let mut text = BoundedMessage {
        message: "Unknown table ".to_owned(),
        limit: MAX_OPERATION_DIAGNOSTIC_BYTES / 2,
    };
    // Leave room for available tables even when the submitted name is long.
    let name_truncated = text.write_name(&missing).is_err();
    text.limit = MAX_OPERATION_DIAGNOSTIC_BYTES;
    let tables_truncated = text.write_tables(registered).is_err();
    let mut diagnostic = OperationDiagnosticV1::public_planning_message(
        QueryPlanningCategory::UnknownTable,
        &text.message,
    )?;
    diagnostic.truncated |= name_truncated || tables_truncated;
    Some(diagnostic)
}

struct SubmittedTables {
    normalize: bool,
    tables: BTreeSet<TableReference>,
    functions: BTreeSet<TableReference>,
}

impl Visitor for SubmittedTables {
    type Break = ();

    fn pre_visit_table_factor(&mut self, factor: &TableFactor) -> ControlFlow<()> {
        if let TableFactor::Table { name, args, .. } = factor {
            let Ok(reference) = object_name_to_table_reference(name.clone(), self.normalize) else {
                return ControlFlow::Break(());
            };
            if args.is_some() {
                self.functions.insert(reference);
            } else {
                self.tables.insert(reference);
            }
        }
        ControlFlow::Continue(())
    }
}

fn table_parts(reference: &TableReference) -> [Option<&str>; 3] {
    [
        reference.catalog(),
        reference.schema(),
        Some(reference.table()),
    ]
}

struct BoundedMessage {
    message: String,
    limit: usize,
}

impl fmt::Write for BoundedMessage {
    fn write_str(&mut self, part: &str) -> fmt::Result {
        let end = part.floor_char_boundary(self.limit - self.message.len());
        self.message.push_str(&part[..end]);
        if end == part.len() {
            Ok(())
        } else {
            Err(fmt::Error)
        }
    }
}

impl BoundedMessage {
    fn write_name(&mut self, reference: &TableReference) -> fmt::Result {
        for (index, part) in table_parts(reference).into_iter().flatten().enumerate() {
            if index != 0 {
                self.write_char('.')?;
            }
            // Debug quoting escapes control characters in submitted identifiers.
            write!(self, "{part:?}")?;
        }
        Ok(())
    }

    fn write_tables(&mut self, registered: &RegisteredTables) -> fmt::Result {
        self.write_str(". Tables in this Session: ")?;
        let mut names = registered.labels();
        self.write_str(names.next().unwrap_or("(none)"))?;
        for label in names {
            write!(self, ", {label}")?;
        }
        Ok(())
    }
}

/// Only parser/schema leaves describe SQL and schema already visible to the
/// caller. Other kinds can supply a first-party category, never their prose.
pub(super) fn public_planning_diagnostic(error: &DataFusionError) -> Option<OperationDiagnosticV1> {
    let message = match engine_error_leaf(error)? {
        DataFusionError::SQL(source, _) => source.to_string(),
        DataFusionError::SchemaError(source, _) => source.to_string(),
        _ => return None,
    };
    OperationDiagnosticV1::public_message(OperationFailureStage::Planning, &message)
}

pub(super) fn engine_error_leaf(error: &DataFusionError) -> Option<&DataFusionError> {
    let mut error = error;
    for _ in 0..16 {
        error = match error {
            DataFusionError::Context(_, source) | DataFusionError::Diagnostic(_, source) => source,
            DataFusionError::Shared(source) => source,
            DataFusionError::Collection(sources) if sources.len() == 1 => &sources[0],
            leaf => return Some(leaf),
        };
    }
    None
}
