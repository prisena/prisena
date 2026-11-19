//! Read-only admission and the public explanations owned by the Query planner.

use std::fmt::{self, Write as _};

use datafusion::common::{DataFusionError, TableReference};
use datafusion::dataframe::DataFrame;
use datafusion::execution::SessionState;
use datafusion::prelude::{SQLOptions, SessionContext};
use prisena_format_plugin_contract::{
    MAX_OPERATION_DIAGNOSTIC_BYTES, OperationDiagnosticV1, OperationFailureStage,
    QueryPlanningCategory,
};

use crate::query_registration::RegisteredTables;

pub(super) async fn plan_read_only_query(
    context: &SessionContext,
    registered: &RegisteredTables,
    sql: &str,
) -> Result<DataFrame, Option<OperationDiagnosticV1>> {
    // Use the same plan, admission and execution sequence as sql_with_options
    // so that the read-only verdict itself owns the public category.
    let plan = {
        let state = context.state();
        state.create_logical_plan(sql).await.map_err(|error| {
            if matches!(planning_error_leaf(&error), Some(DataFusionError::Plan(_))) {
                unknown_table_diagnostic(&state, registered, sql)
            } else {
                public_planning_diagnostic(&error)
            }
        })?
    };
    let options = SQLOptions::new()
        .with_allow_ddl(false)
        .with_allow_dml(false)
        .with_allow_statements(false);
    if options.verify_plan(&plan).is_err() {
        return Err(OperationDiagnosticV1::public_planning_message(
            QueryPlanningCategory::ReadOnlyRequired,
            "Prisena accepts only read-only queries.",
        ));
    }
    context
        .execute_logical_plan(plan)
        .await
        .map_err(|error| public_planning_diagnostic(&error))
}

fn unknown_table_diagnostic(
    state: &SessionState,
    registered: &RegisteredTables,
    sql: &str,
) -> Option<OperationDiagnosticV1> {
    // Resolve only on a failed plan. The engine's resolver handles the actual
    // dialect, qualification, CTE scope and identifier normalization.
    let statement = state
        .sql_to_statement(sql, &state.config_options().sql_parser.dialect)
        .ok()?;
    let missing = state
        .resolve_table_references(&statement)
        .ok()?
        .into_iter()
        .filter(|reference| {
            !state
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
    let message = match planning_error_leaf(error)? {
        DataFusionError::SQL(source, _) => source.to_string(),
        DataFusionError::SchemaError(source, _) => source.to_string(),
        _ => return None,
    };
    OperationDiagnosticV1::public_message(OperationFailureStage::Planning, &message)
}

fn planning_error_leaf(error: &DataFusionError) -> Option<&DataFusionError> {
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
