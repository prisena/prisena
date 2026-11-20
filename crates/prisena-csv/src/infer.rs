//! Bounded column type inference over validated `csv-standard-v1` records.
//!
//! The inference sees every data record the Open scan validates (so the Open
//! budget's record and byte bounds are its bounds too) and classifies each
//! column by the strictest type that parses every non-empty value:
//!
//! - `Boolean` when every value is `true` or `false` in any ASCII case;
//! - `Int64` when every value is an optional `-` and 1–19 digits that fit;
//! - `Float64` when every value is a plain decimal (`-12.5`, `1e3`);
//! - `Utf8` otherwise, and for a column with no non-empty value at all.
//!
//! These are subsets of what the Arrow CSV reader parses for the same types,
//! so a typed read of the same revision never fails on a value the inference
//! accepted. An empty field is a missing value: a column with one is
//! `nullable`, and a typed reader returns SQL NULL for it. Each column keeps
//! its first non-empty value, cut to [`MAX_SAMPLE_CHARS`] characters, as its
//! sample.

use arrow_schema::{DataType, Field, Schema, SchemaRef};
use std::sync::Arc;

use crate::{
    CsvDialect, CsvOpenBudget, CsvOverview, csv_bom, detect_csv_dialect, inspect_csv_reader_with,
    read_header,
};

/// Characters of a column's retained sample value.
pub const MAX_SAMPLE_CHARS: usize = 96;

/// What the inference concluded about one column.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InferredColumn {
    pub name: String,
    pub data_type: DataType,
    pub nullable: bool,
    /// Non-empty values seen.
    pub values: u64,
    /// Empty fields seen.
    pub empty_values: u64,
    /// The first non-empty value, possibly cut.
    pub sample: Option<String>,
    /// Whether the sample was cut to [`MAX_SAMPLE_CHARS`].
    pub sample_truncated: bool,
}

#[derive(Clone, Debug)]
struct ColumnState {
    boolean: bool,
    integer: bool,
    float: bool,
    values: u64,
    empty_values: u64,
    sample: Option<(String, bool)>,
}

impl ColumnState {
    fn new() -> Self {
        Self {
            boolean: true,
            integer: true,
            float: true,
            values: 0,
            empty_values: 0,
            sample: None,
        }
    }

    fn observe(&mut self, value: &str) {
        if value.is_empty() {
            self.empty_values = self.empty_values.saturating_add(1);
            return;
        }
        self.values = self.values.saturating_add(1);
        if self.sample.is_none() {
            let truncated = value.chars().count() > MAX_SAMPLE_CHARS;
            let sample = value.chars().take(MAX_SAMPLE_CHARS).collect::<String>();
            self.sample = Some((sample, truncated));
        }
        if self.boolean && !is_boolean(value) {
            self.boolean = false;
        }
        if self.integer && !is_integer(value) {
            self.integer = false;
        }
        if self.float && !is_float(value) {
            self.float = false;
        }
    }

    fn data_type(&self) -> DataType {
        if self.values == 0 {
            DataType::Utf8
        } else if self.boolean {
            DataType::Boolean
        } else if self.integer {
            DataType::Int64
        } else if self.float {
            DataType::Float64
        } else {
            DataType::Utf8
        }
    }
}

fn is_boolean(value: &str) -> bool {
    value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("false")
}

fn is_integer(value: &str) -> bool {
    let digits = value.strip_prefix('-').unwrap_or(value);
    !digits.is_empty()
        && digits.len() <= 19
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && value.parse::<i64>().is_ok()
}

/// `-?\d+(\.\d+)?([eE][-+]?\d+)?` with a finite value.
fn is_float(value: &str) -> bool {
    fn digits(input: &[u8]) -> usize {
        input
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count()
    }
    let bytes = value.as_bytes();
    let mut index = usize::from(bytes.first() == Some(&b'-'));
    let whole = digits(&bytes[index..]);
    if whole == 0 {
        return false;
    }
    index += whole;
    if bytes.get(index) == Some(&b'.') {
        let fraction = digits(&bytes[index + 1..]);
        if fraction == 0 {
            return false;
        }
        index += 1 + fraction;
    }
    if matches!(bytes.get(index), Some(b'e' | b'E')) {
        index += 1;
        if matches!(bytes.get(index), Some(b'+' | b'-')) {
            index += 1;
        }
        let exponent = digits(&bytes[index..]);
        if exponent == 0 {
            return false;
        }
        index += exponent;
    }
    index == bytes.len() && value.parse::<f64>().is_ok_and(f64::is_finite)
}

/// Accumulates one pass over a CSV's data records.
#[derive(Clone, Debug)]
pub struct CsvTypeInference {
    names: Vec<String>,
    columns: Vec<ColumnState>,
    records: u64,
}

impl CsvTypeInference {
    /// One inference per validated Header.
    pub fn new(names: &[String]) -> Self {
        Self {
            names: names.to_vec(),
            columns: vec![ColumnState::new(); names.len()],
            records: 0,
        }
    }

    /// Observe one validated data record; a width the Header does not have
    /// is ignored because the scan has already refused it.
    pub fn observe<'a>(&mut self, record: impl IntoIterator<Item = &'a str>) {
        self.records = self.records.saturating_add(1);
        for (column, value) in self.columns.iter_mut().zip(record) {
            column.observe(value);
        }
    }

    /// Records observed.
    pub fn records(&self) -> u64 {
        self.records
    }

    pub fn finish(self) -> Vec<InferredColumn> {
        self.names
            .into_iter()
            .zip(self.columns)
            .map(|(name, state)| {
                let (sample, sample_truncated) = match &state.sample {
                    Some((sample, truncated)) => (Some(sample.clone()), *truncated),
                    None => (None, false),
                };
                InferredColumn {
                    data_type: state.data_type(),
                    nullable: state.empty_values > 0,
                    values: state.values,
                    empty_values: state.empty_values,
                    sample,
                    sample_truncated,
                    name,
                }
            })
            .collect()
    }
}

/// The Arrow schema of inferred columns, in Header order.
pub fn inferred_schema(columns: &[InferredColumn]) -> SchemaRef {
    Arc::new(Schema::new(
        columns
            .iter()
            .map(|column| Field::new(&column.name, column.data_type.clone(), column.nullable))
            .collect::<Vec<_>>(),
    ))
}

pub struct InferredCsv {
    pub dialect: CsvDialect,
    pub overview: CsvOverview,
    pub columns: Vec<InferredColumn>,
}

#[derive(Debug)]
pub enum InferenceFailure<E> {
    Contract(CsvViolation),
    Interrupted(E),
}

/// The violated rule and an approved, source-free explanation when available.
#[derive(Debug)]
pub struct CsvViolation {
    pub rule: &'static str,
    pub explanation: Option<&'static str>,
}

impl CsvViolation {
    fn from_message(message: &str) -> Self {
        let lower = message.to_ascii_lowercase();
        let rule = if lower.contains("header") {
            "header"
        } else if lower.contains("utf-8") || lower.contains("bom") {
            "encoding"
        } else if lower.contains("record ending") || lower.contains("bare cr") {
            "record-ending"
        } else if lower.contains("quoted field") {
            "quoting"
        } else if lower.contains("policy") {
            "open-budget"
        } else {
            "record"
        };
        // Parser details can include source positions or data. Classify the
        // message without carrying any of that text across the leaf boundary.
        let explanation = match message {
            "csv-standard-v1 requires unique Header names" => {
                Some("csv-standard-v1 requires unique Header names")
            }
            "csv-standard-v1 requires a non-empty Header and names" => {
                Some("csv-standard-v1 requires a non-empty Header and names")
            }
            "CSV source ends inside a quoted field" => {
                Some("CSV source ends inside a quoted field")
            }
            "csv-standard-v1 accepts UTF-8 only" => Some("csv-standard-v1 accepts UTF-8 only"),
            "CSV record count exceeds Open policy" => Some("CSV record count exceeds Open policy"),
            "CSV field exceeds Open byte policy" => Some("CSV field exceeds Open byte policy"),
            _ if message.starts_with("CSV Header is malformed: ") => {
                Some("The CSV Header could not be parsed")
            }
            _ if message.starts_with("CSV record is malformed: ") => {
                Some("A CSV record could not be parsed")
            }
            _ => None,
        };
        Self { rule, explanation }
    }
}

/// Validate a captured CSV source and infer all columns in the same scan.
/// The caller's checkpoint can interrupt validation every 4,096 records.
pub fn inspect_with_inference<E>(
    bytes: &[u8],
    preferred: Option<u8>,
    budget: &CsvOpenBudget,
    mut checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<InferredCsv, InferenceFailure<E>> {
    let (offset, bom) = csv_bom(bytes.get(..4).unwrap_or(bytes))
        .map_err(|message| InferenceFailure::Contract(CsvViolation::from_message(&message)))?;
    let body = &bytes[offset as usize..];
    let dialect = detect_csv_dialect(body, preferred);
    // The Header names the inference's columns. The validating scan below
    // reports a malformed Header with the original parser error.
    let header = read_header(body, dialect).unwrap_or_default();
    let mut inference = CsvTypeInference::new(&header);
    let mut interruption = None;
    let staged =
        inspect_csv_reader_with(body, bytes.len() as u64, bom, budget, dialect, |record| {
            if inference.records() % 4_096 == 4_095
                && let Err(failure) = checkpoint()
            {
                interruption = Some(failure);
                return Err("CSV validation interrupted".into());
            }
            inference.observe(record.iter());
            Ok(())
        })
        .map_err(|message| {
            interruption.map_or_else(
                || InferenceFailure::Contract(CsvViolation::from_message(&message)),
                InferenceFailure::Interrupted,
            )
        })?;
    Ok(InferredCsv {
        dialect,
        overview: staged.subject.overview().clone(),
        columns: inference.finish(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_scan_keeps_checkpoint_failure_and_bounds_parser_details() {
        let mut input = b"id\n".to_vec();
        input.extend_from_slice(&b"1\n".repeat(4_096));
        let policy = CsvOpenBudget::default();
        let inferred = inspect_with_inference(&input, None, &policy, || Ok::<_, ()>(()))
            .unwrap_or_else(|failure| panic!("expected valid CSV, got {failure:?}"));
        assert_eq!(inferred.overview.row_count, 4_096);
        assert_eq!(inferred.columns[0].data_type, DataType::Int64);
        assert!(matches!(
            inspect_with_inference(&input, None, &policy, || Err("cancel")),
            Err(InferenceFailure::Interrupted("cancel"))
        ));
        assert!(matches!(
            inspect_with_inference(b"\xff\xfeid\n", None, &policy, || Ok::<_, ()>(())),
            Err(InferenceFailure::Contract(CsvViolation {
                rule: "encoding",
                explanation: Some("csv-standard-v1 accepts UTF-8 only"),
            }))
        ));
        let violation = CsvViolation::from_message("CSV record is malformed: secret text");
        assert_eq!(violation.rule, "record");
        assert_eq!(
            violation.explanation,
            Some("A CSV record could not be parsed")
        );
        let cause = arrow_schema::ArrowError::ParseError("field data".into());
        assert_eq!(
            crate::row_decode_detail(&cause),
            "A CSV record could not be parsed"
        );
    }

    fn infer(rows: &[&[&str]]) -> Vec<InferredColumn> {
        let names = (0..rows[0].len())
            .map(|index| format!("c{index}"))
            .collect::<Vec<_>>();
        let mut inference = CsvTypeInference::new(&names);
        for row in rows {
            inference.observe(row.iter().copied());
        }
        assert_eq!(inference.records(), rows.len() as u64);
        inference.finish()
    }

    #[test]
    fn classifies_each_column_by_the_strictest_type_that_parses_every_value() {
        let columns = infer(&[
            &["1", "1.5", "true", "x", "", "-7"],
            &["2", "2", "FALSE", "y", "", "9223372036854775807"],
            &["", "3e2", "True", "", "", "-9223372036854775808"],
        ]);
        let types = columns
            .iter()
            .map(|column| column.data_type.clone())
            .collect::<Vec<_>>();
        assert_eq!(
            types,
            [
                DataType::Int64,
                DataType::Float64,
                DataType::Boolean,
                DataType::Utf8,
                DataType::Utf8,
                DataType::Int64
            ]
        );
        let nullable = columns
            .iter()
            .map(|column| column.nullable)
            .collect::<Vec<_>>();
        assert_eq!(nullable, [true, false, false, true, true, false]);
        assert_eq!(columns[0].sample.as_deref(), Some("1"));
        assert_eq!(columns[4].sample, None);
        assert_eq!(columns[0].empty_values, 1);
    }

    #[test]
    fn values_outside_the_arrow_subset_fall_back_to_text() {
        for value in [
            "+1",
            " 1",
            "1.",
            ".5",
            "1e",
            "0x10",
            "NaN",
            "inf",
            "9223372036854775808",
            "yes",
        ] {
            let columns = infer(&[&[value]]);
            assert!(
                matches!(columns[0].data_type, DataType::Utf8 | DataType::Float64),
                "{value}"
            );
            if !value.starts_with('9') {
                assert_eq!(columns[0].data_type, DataType::Utf8, "{value}");
            }
        }
        // An integer too wide for Int64 is still a finite decimal.
        assert_eq!(
            infer(&[&["9223372036854775808"]])[0].data_type,
            DataType::Float64
        );
    }

    #[test]
    fn samples_are_bounded_and_the_schema_follows_the_header() {
        let long = "é".repeat(MAX_SAMPLE_CHARS + 5);
        let columns = infer(&[&[long.as_str(), "1"]]);
        assert_eq!(
            columns[0].sample.as_ref().unwrap().chars().count(),
            MAX_SAMPLE_CHARS
        );
        assert!(columns[0].sample_truncated);
        let schema = inferred_schema(&columns);
        assert_eq!(schema.field(0).name(), "c0");
        assert_eq!(schema.field(1).data_type(), &DataType::Int64);
        assert!(!schema.field(1).is_nullable());
    }
}
