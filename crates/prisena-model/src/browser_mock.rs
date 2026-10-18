//! The index of one document plugin's Browser Mock recording (development
//! only).
//!
//! The Worker crate's `record_browser_mock_payloads` test is the only writer:
//! it records a document plugin's real Worker replies under
//! `test-data/mock/documents/<plugin>/` and names them in `index.json`, one
//! [`BrowserMockDocumentIndexV1`]. The browser development realm is the only
//! reader: the production bundle carries neither the recordings nor a way to
//! fetch them.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use schemars::r#gen::SchemaGenerator;
use schemars::schema::{InstanceType, ObjectValidation, Schema, SchemaObject, StringValidation};
use serde::{Deserialize, Serialize};

use crate::document::{FUNCTION_ID_PATTERN, MAX_FUNCTION_ID_BYTES, MAX_ROWS_WINDOW};

/// `schemaVersion` of [`BrowserMockDocumentIndexV1`].
pub const BROWSER_MOCK_DOCUMENTS_SCHEMA_V1: &str = "prisena-browser-mock-documents-v1";
/// Entries of each recorded list and of the class map.
pub const MAX_RECORDED_OPERATIONS: usize = 256;
/// Characters of the one recorded Query statement.
pub const MAX_RECORDED_QUERY_CHARS: usize = 4_096;
/// A plugin directory or a file inside it: one path segment, never `..`.
pub const RECORDED_NAME_PATTERN: &str = "^(?!.*\\.\\.)[A-Za-z0-9][A-Za-z0-9._-]{0,127}$";
/// The tracked source a recording was made from, relative to the repository.
pub const RECORDED_SOURCE_PATTERN: &str =
    "^test-data(/(?!.*\\.\\.)[A-Za-z0-9][A-Za-z0-9._-]{0,127}){1,8}$";

crate::constant_schemas! {
    browser_mock_documents_schema = BROWSER_MOCK_DOCUMENTS_SCHEMA_V1;
}

/// What a recorded Function costs, as the real Worker's catalog states it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RecordedOperationClass {
    RetainedProjection,
    LiveRead,
}

/// The recorded JSON reply to one projected operation: a deferred page, an
/// Outline listing or a custom block's account.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordedOperation {
    #[schemars(regex = "FUNCTION_ID_PATTERN", length(max = "MAX_FUNCTION_ID_BYTES"))]
    pub function_id: String,
    #[schemars(schema_with = "crate::wire::json_object")]
    pub request: serde_json::Value,
    #[schemars(regex = "RECORDED_NAME_PATTERN")]
    pub file: String,
}

/// The recorded first window of one `rows` read, as its framed bytes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordedRows {
    #[schemars(regex = "FUNCTION_ID_PATTERN", length(max = "MAX_FUNCTION_ID_BYTES"))]
    pub function_id: String,
    #[schemars(schema_with = "crate::wire::json_object")]
    pub request: serde_json::Value,
    pub offset: u64,
    #[schemars(range(min = 1, max = "MAX_ROWS_WINDOW"))]
    pub limit: u64,
    #[schemars(regex = "RECORDED_NAME_PATTERN")]
    pub file: String,
}

/// One Run of the recorded statement, claimed as the WebView claims one
/// (ADR-0181 decision 2): its Results frame, the envelope the Host framed it
/// with, and its whole Run Evidence segment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordedQueryRun {
    /// The Results frame's bytes.
    #[schemars(regex = "RECORDED_NAME_PATTERN")]
    pub file: String,
    /// The result's envelope (`FormatJobResultEnvelope`) as JSON: its Run
    /// envelope states the Capture Outcome and the segment's geometry.
    #[schemars(regex = "RECORDED_NAME_PATTERN")]
    pub envelope: String,
    /// The Run Evidence segment's bytes, its chunks joined in order.
    #[schemars(regex = "RECORDED_NAME_PATTERN")]
    pub evidence: String,
}

/// A Run of a statement of its own that failed after its execution started:
/// no Results, and the partial Run Evidence it left (ADR-0180 decision 10,
/// ADR-0181 decision 3), claimed as the WebView claims an evidence-only
/// result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordedFailedQueryRun {
    /// The statement the recorder ran.
    #[schemars(
        regex = "crate::wire::NON_EMPTY_PATTERN",
        length(max = "MAX_RECORDED_QUERY_CHARS")
    )]
    pub sql: String,
    /// The Job's terminal `failed` event (`FormatJobEvent`) as JSON, as the
    /// Host builds it from the Job's terminal reading, stating
    /// `resultAvailable`; without the Worker's diagnostic timing.
    #[schemars(regex = "RECORDED_NAME_PATTERN")]
    pub event: String,
    /// The evidence-only result's envelope (`FormatJobResultEnvelope`) as
    /// JSON: no payload, and a Run envelope without Results coverage.
    #[schemars(regex = "RECORDED_NAME_PATTERN")]
    pub envelope: String,
    /// The Run Evidence segment's bytes, its chunks joined in order.
    #[schemars(regex = "RECORDED_NAME_PATTERN")]
    pub evidence: String,
}

/// A succeeded Run of a statement of its own, made under the Query settings
/// and Job policy its envelope states.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordedStatementRun {
    /// The statement the recorder ran.
    #[schemars(
        regex = "crate::wire::NON_EMPTY_PATTERN",
        length(max = "MAX_RECORDED_QUERY_CHARS")
    )]
    pub sql: String,
    /// The Results frame's bytes.
    #[schemars(regex = "RECORDED_NAME_PATTERN")]
    pub file: String,
    /// The result's envelope (`FormatJobResultEnvelope`) as JSON.
    #[schemars(regex = "RECORDED_NAME_PATTERN")]
    pub envelope: String,
    /// The Run Evidence segment's bytes, its chunks joined in order.
    #[schemars(regex = "RECORDED_NAME_PATTERN")]
    pub evidence: String,
}

/// The one Query statement the recorder ran against the recorded Session,
/// once with runtime metrics collected and once with them off (ADR-0180
/// decision 9), so the Browser Mock replays either Run Input as recorded;
/// and, where the recording holds them, a Run of each of two other
/// statements for the Capture Outcomes those two Runs cannot show, which
/// the Browser Mock replays for exactly their statements.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordedQuery {
    #[schemars(
        regex = "crate::wire::NON_EMPTY_PATTERN",
        length(max = "MAX_RECORDED_QUERY_CHARS")
    )]
    pub sql: String,
    /// The Run with runtime metrics collected, a newly opened file's default.
    pub collect: RecordedQueryRun,
    /// The same statement with metrics off: its plan phases alone.
    pub off: RecordedQueryRun,
    /// A Run that failed during its execution, its metrics kept up to the
    /// failure: Capture Outcome `partial`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial: Option<RecordedFailedQueryRun>,
    /// A Run whose metrics exceeded the smallest per-Run metrics budget the
    /// Settings allow, so none was kept: Capture Outcome `notKept`
    /// (`exceedsBudget`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_kept: Option<RecordedStatementRun>,
}

/// One document plugin's recording: its Open result, the replies of every
/// operation a bounded crawl met, the operation class of every recorded
/// Function and, for a plugin with Query, its recorded Runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserMockDocumentIndexV1 {
    #[schemars(schema_with = "browser_mock_documents_schema")]
    pub schema_version: String,
    #[schemars(regex = "RECORDED_NAME_PATTERN")]
    pub plugin_id: String,
    #[schemars(regex = "RECORDED_SOURCE_PATTERN")]
    pub source: String,
    /// The Open result's file.
    #[schemars(regex = "RECORDED_NAME_PATTERN")]
    pub open: String,
    /// Every recorded Function's operation class, by Function identity.
    #[schemars(schema_with = "recorded_classes")]
    pub classes: BTreeMap<String, RecordedOperationClass>,
    #[schemars(length(max = "MAX_RECORDED_OPERATIONS"))]
    pub projections: Vec<RecordedOperation>,
    #[schemars(length(max = "MAX_RECORDED_OPERATIONS"))]
    pub rows: Vec<RecordedRows>,
    /// `null` for a plugin without Query.
    #[schemars(default)]
    pub query: Option<RecordedQuery>,
}

/// A bounded map from Function identity to its recorded class.
fn recorded_classes(generator: &mut SchemaGenerator) -> Schema {
    let names = SchemaObject {
        instance_type: Some(InstanceType::String.into()),
        string: Some(Box::new(StringValidation {
            max_length: Some(MAX_FUNCTION_ID_BYTES as u32),
            min_length: None,
            pattern: Some(FUNCTION_ID_PATTERN.to_owned()),
        })),
        ..Default::default()
    };
    SchemaObject {
        instance_type: Some(InstanceType::Object.into()),
        object: Some(Box::new(ObjectValidation {
            max_properties: Some(MAX_RECORDED_OPERATIONS as u32),
            property_names: Some(Box::new(names.into())),
            additional_properties: Some(Box::new(
                generator.subschema_for::<RecordedOperationClass>(),
            )),
            ..Default::default()
        })),
        ..Default::default()
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every file an index names.
    fn named_files(index: &BrowserMockDocumentIndexV1) -> Vec<&str> {
        let mut files = vec![index.open.as_str()];
        files.extend(index.projections.iter().map(|entry| entry.file.as_str()));
        files.extend(index.rows.iter().map(|entry| entry.file.as_str()));
        if let Some(query) = &index.query {
            for run in [&query.collect, &query.off] {
                files.extend([&run.file, &run.envelope, &run.evidence].map(String::as_str));
            }
            if let Some(run) = &query.partial {
                files.extend([&run.event, &run.envelope, &run.evidence].map(String::as_str));
            }
            if let Some(run) = &query.not_kept {
                files.extend([&run.file, &run.envelope, &run.evidence].map(String::as_str));
            }
        }
        files
    }

    /// The recordings the Browser Mock replays are indexed by this type, with
    /// nothing it does not state.
    #[test]
    fn the_recorded_indexes_are_this_type() {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-data/mock/documents");
        let mut indexed = 0;
        for entry in std::fs::read_dir(&root).unwrap() {
            let directory = entry.unwrap().path();
            let text = std::fs::read_to_string(directory.join("index.json")).unwrap();
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            let index: BrowserMockDocumentIndexV1 = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(index.schema_version, BROWSER_MOCK_DOCUMENTS_SCHEMA_V1);
            assert_eq!(
                directory.file_name().and_then(|name| name.to_str()),
                Some(index.plugin_id.as_str())
            );
            assert_eq!(serde_json::to_value(&index).unwrap(), value);
            for file in named_files(&index) {
                assert!(
                    directory.join(file).is_file(),
                    "{directory:?} names {file}, which it does not hold"
                );
            }
            indexed += 1;
        }
        assert!(indexed > 0, "no Browser Mock recording under {root:?}");
    }
}
