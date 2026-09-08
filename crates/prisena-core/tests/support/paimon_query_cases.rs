//! Logical expectations from the reference Java Paimon/Spark fixture writer.
//! Shared by the injected HTTP and external Silo acceptance lanes; never a
//! runtime dependency. See docs/research/paimon-snapshot-correctness-verification.md
//! and test-data/paimon/SHOWCASE.md for the non-empty DV derivation.

use serde_json::{Value, json};

pub struct PaimonQueryFixture {
    pub name: &'static str,
    pub cases: Vec<PaimonQueryCase>,
    preview_rows: Vec<Value>,
}

impl PaimonQueryFixture {
    pub fn layout_previews(&self, partitions: &Value, buckets: &Value) -> Vec<(Value, Vec<Value>)> {
        assert_eq!(self.name, "partitioned_buckets");
        let mut cases = Vec::new();
        for partition in partitions["items"].as_array().unwrap() {
            let reference = &partition["partitionReference"];
            let region = &partition["typedValues"]["values"][0]["value"];
            let rows: Vec<_> = self
                .preview_rows
                .iter()
                .filter(|row| row[0] == *region)
                .cloned()
                .collect();
            assert_eq!(rows.len(), 6);
            cases.push((
                json!({ "kind": "partition", "partitionReference": reference }),
                rows.clone(),
            ));
            for bucket in buckets["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|bucket| bucket["partitionReference"] == *reference)
            {
                let bucket_id = bucket["bucketId"].as_i64().unwrap();
                assert_eq!(bucket["fileWrittenTotalBuckets"], 2);
                let rows = rows
                    .iter()
                    .filter(|row| row[1].as_str().unwrap().parse::<i64>().unwrap() % 2 == bucket_id)
                    .cloned()
                    .collect();
                cases.push((json!({ "kind": "bucket", "bucketReference": bucket["bucketCoordinateReference"] }), rows));
            }
        }
        assert_eq!(cases.len(), 6);
        cases
    }

    pub fn assert_preview(&self, preview: &Value) {
        let mut rows = preview["rows"].as_array().expect("Preview rows").clone();
        let mut expected = self.preview_rows.clone();
        rows.sort_by_key(Value::to_string);
        expected.sort_by_key(Value::to_string);
        assert_eq!(rows, expected, "{} logical Preview", self.name);
        assert_eq!(preview["total"], expected.len());
        assert_eq!(preview["totalIsExact"], true);
        assert_eq!(preview["evidenceOrigin"], "native");
        assert_eq!(preview["remoteReadSummary"]["operation"], "liveRead");
        assert_eq!(preview["remoteReadSummary"]["outcome"], "succeeded");
        assert!(preview.get("runId").is_none());
        assert!(preview.get("planEvidence").is_none());
    }
}

pub struct PaimonQueryCase {
    pub label: &'static str,
    pub sql: &'static str,
    pub preview_rows: usize,
    expected_rows: Vec<Value>,
}

impl PaimonQueryCase {
    fn new(label: &'static str, sql: &'static str, rows: Value) -> Self {
        Self {
            label,
            sql,
            preview_rows: 500,
            expected_rows: rows.as_array().expect("fixture rows are an array").clone(),
        }
    }

    pub fn assert_run(&self, run: &Value, overview: &Value) {
        assert_eq!(run["status"], "completed", "{}", self.label);
        assert_eq!(
            run["totalRows"],
            self.expected_rows.len(),
            "{} must fully drain even when retained rows are bounded",
            self.label
        );
        let retained = self.expected_rows.len().min(self.preview_rows);
        assert_eq!(
            run["rows"],
            json!(&self.expected_rows[..retained]),
            "{} logical values",
            self.label
        );
        assert_eq!(run["targetBinding"]["targetKind"], "paimonTable");
        assert_eq!(run["targetBinding"]["sourceAccess"]["kind"], "remote");
        for field in ["sourceRevision", "branch", "snapshotId", "schemaId"] {
            assert!(!overview[field].is_null(), "missing bound {field}");
            assert_eq!(run["targetBinding"][field], overview[field], "{field}");
        }
        assert_eq!(run["remoteReadSummary"]["operation"], "query");
        assert_eq!(run["remoteReadSummary"]["outcome"], "succeeded");
    }
}

pub const REJECTED_SQL: [&str; 4] = [
    "INSERT INTO data (id, name) VALUES (99, 'forbidden')",
    "DELETE FROM data WHERE id = 1",
    "UPDATE data SET name = 'forbidden' WHERE id = 1",
    "CREATE TABLE forbidden (id INT)",
];

pub fn paimon_query_fixtures() -> Vec<PaimonQueryFixture> {
    [
        (
            "append_only",
            json!([["1", "a"], ["2", "b"], ["3", "c"], ["4", "d"], ["5", "e"]]),
            "15",
        ),
        (
            "pk_mor",
            json!([["1", "a1"], ["2", "b2"], ["4", "d1"]]),
            "7",
        ),
        ("pk_dv", json!([["1", "a1"], ["2", "b2"], ["4", "d1"]]), "7"),
        (
            "showcase_pk_dv",
            json!([["1", "a1"], ["2", "b2"], ["3", "c1"]]),
            "6",
        ),
        (
            "schema_evo",
            json!([["1", "a"], ["2", "b"], ["3", "c"]]),
            "6",
        ),
        (
            "orc_append",
            json!([["1", "a"], ["2", "b"], ["3", "c"]]),
            "6",
        ),
        (
            "partitioned_buckets",
            json!([
                ["east", "1", "e1"],
                ["east", "2", "e2-new"],
                ["east", "3", "e3"],
                ["east", "4", "e4"],
                ["east", "5", "e5"],
                ["east", "6", "e6"],
                ["west", "2", "w2"],
                ["west", "3", "w3"],
                ["west", "4", "w4"],
                ["west", "5", "w5"],
                ["west", "6", "w6"],
                ["west", "7", "w7"]
            ]),
            "48",
        ),
    ]
    .into_iter()
    .map(|(name, rows, sum)| {
        let row_count = rows.as_array().unwrap().len().to_string();
        let preview_rows = if name == "schema_evo" {
            json!([["1", "a", null], ["2", "b", null], ["3", "c", "30"]])
        } else {
            rows.clone()
        };
        let row_sql = if name == "partitioned_buckets" {
            "SELECT region, id, name FROM data ORDER BY region, id"
        } else {
            "SELECT id, name FROM data ORDER BY id"
        };
        let mut bounded = PaimonQueryCase::new(
            "bounded output with complete execution",
            row_sql,
            rows.clone(),
        );
        bounded.preview_rows = 2;
        let mut cases = vec![
            PaimonQueryCase::new("logical rows", row_sql, rows),
            bounded,
            PaimonQueryCase::new(
                "local aggregate over logical rows",
                "SELECT COUNT(*) AS row_count, SUM(id) AS id_sum FROM data",
                json!([[row_count, sum]]),
            ),
        ];
        if matches!(name, "pk_mor" | "pk_dv" | "showcase_pk_dv") {
            cases.push(PaimonQueryCase::new(
                "non-key filter cannot resurrect an overwritten row",
                "SELECT id, name FROM data WHERE name = 'b1' ORDER BY id",
                json!([]),
            ));
            cases.push(PaimonQueryCase::new(
                "non-key filter sees the merged value",
                "SELECT id, name FROM data WHERE name = 'b2' ORDER BY id",
                json!([["2", "b2"]]),
            ));
        }
        if matches!(name, "pk_mor" | "pk_dv") {
            cases.push(PaimonQueryCase::new(
                "key filter cannot resurrect a deleted row",
                "SELECT id, name FROM data WHERE id = 3",
                json!([]),
            ));
        }
        if name == "schema_evo" {
            cases.push(PaimonQueryCase::new(
                "old files project the added column as null",
                "SELECT id, name, age FROM data ORDER BY id",
                json!([["1", "a", null], ["2", "b", null], ["3", "c", "30"]]),
            ));
            cases.push(PaimonQueryCase::new(
                "predicate spans old and new file schemas",
                "SELECT id FROM data WHERE age IS NULL ORDER BY id",
                json!([["1"], ["2"]]),
            ));
        }
        PaimonQueryFixture {
            name,
            cases,
            preview_rows: preview_rows.as_array().unwrap().clone(),
        }
    })
    .collect()
}
