//! Observe the decision-only Paimon fixture corpus through Prisena's production
//! Paimon Open/validated walk and a direct SQL oracle over its pinned provider.
//!
//! This is deliberately an example, not a product adapter. It prints one
//! deterministic JSON document (apart from writer-generated artifact names
//! already present in the tracked corpus) and fails if a fixture's logical
//! Arrow schema or rows differ from the predeclared typed oracle, or if a
//! selected Manifest Entry's complete retained native JSON cannot be rebuilt.

use std::collections::BTreeSet;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use datafusion::arrow::datatypes::DataType;
use datafusion::arrow::json::writer::{JsonArray, WriterBuilder};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::prelude::SessionContext;
use paimon::io::FileIO;
use paimon::spec::IndexManifest;
use paimon_datafusion::PaimonTableProvider;
use prisena_paimon::{PaimonSession, open_paimon_table};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
struct FixtureSpec {
    name: &'static str,
    sql: &'static str,
    expected_columns: &'static [ExpectedColumn],
    expected_rows_json: &'static str,
}

struct ExpectedColumn {
    name: &'static str,
    data_type: DataType,
    nullable: bool,
}

const FIXTURES: &[FixtureSpec] = &[
    FixtureSpec {
        name: "append_only",
        sql: "SELECT id, name FROM data ORDER BY id",
        expected_columns: &[
            ExpectedColumn {
                name: "id",
                data_type: DataType::Int32,
                nullable: true,
            },
            ExpectedColumn {
                name: "name",
                data_type: DataType::Utf8View,
                nullable: true,
            },
        ],
        expected_rows_json: r#"[[1,"a"],[2,"b"],[3,"c"],[4,"d"],[5,"e"]]"#,
    },
    FixtureSpec {
        name: "pk_mor",
        sql: "SELECT id, name FROM data ORDER BY id",
        expected_columns: &[
            ExpectedColumn {
                name: "id",
                data_type: DataType::Int32,
                nullable: false,
            },
            ExpectedColumn {
                name: "name",
                data_type: DataType::Utf8View,
                nullable: true,
            },
        ],
        expected_rows_json: r#"[[1,"a1"],[2,"b2"],[4,"d1"]]"#,
    },
    FixtureSpec {
        name: "pk_dv",
        sql: "SELECT id, name FROM data ORDER BY id",
        expected_columns: &[
            ExpectedColumn {
                name: "id",
                data_type: DataType::Int32,
                nullable: false,
            },
            ExpectedColumn {
                name: "name",
                data_type: DataType::Utf8View,
                nullable: true,
            },
        ],
        expected_rows_json: r#"[[1,"a1"],[2,"b2"],[4,"d1"]]"#,
    },
    FixtureSpec {
        name: "schema_evo",
        sql: "SELECT id, name, age FROM data ORDER BY id",
        expected_columns: &[
            ExpectedColumn {
                name: "id",
                data_type: DataType::Int32,
                nullable: true,
            },
            ExpectedColumn {
                name: "name",
                data_type: DataType::Utf8View,
                nullable: true,
            },
            ExpectedColumn {
                name: "age",
                data_type: DataType::Int32,
                nullable: true,
            },
        ],
        expected_rows_json: r#"[[1,"a",null],[2,"b",null],[3,"c",30]]"#,
    },
    FixtureSpec {
        name: "orc_append",
        sql: "SELECT id, name FROM data ORDER BY id",
        expected_columns: &[
            ExpectedColumn {
                name: "id",
                data_type: DataType::Int32,
                nullable: true,
            },
            ExpectedColumn {
                name: "name",
                data_type: DataType::Utf8View,
                nullable: true,
            },
        ],
        expected_rows_json: r#"[[1,"a"],[2,"b"],[3,"c"]]"#,
    },
    FixtureSpec {
        name: "partitioned_buckets",
        sql: "SELECT region, id, name FROM data ORDER BY region, id",
        expected_columns: &[
            ExpectedColumn {
                name: "region",
                data_type: DataType::Utf8View,
                nullable: false,
            },
            ExpectedColumn {
                name: "id",
                data_type: DataType::Int32,
                nullable: false,
            },
            ExpectedColumn {
                name: "name",
                data_type: DataType::Utf8View,
                nullable: true,
            },
        ],
        expected_rows_json: r#"[["east",1,"e1"],["east",2,"e2-new"],["east",3,"e3"],["east",4,"e4"],["east",5,"e5"],["east",6,"e6"],["west",2,"w2"],["west",3,"w3"],["west",4,"w4"],["west",5,"w5"],["west",6,"w6"],["west",7,"w7"]]"#,
    },
    FixtureSpec {
        name: "pk_changelog",
        sql: "SELECT id, name FROM data ORDER BY id",
        expected_columns: &[
            ExpectedColumn {
                name: "id",
                data_type: DataType::Int32,
                nullable: false,
            },
            ExpectedColumn {
                name: "name",
                data_type: DataType::Utf8View,
                nullable: true,
            },
        ],
        expected_rows_json: r#"[[1,"a1"],[2,"b2"]]"#,
    },
    FixtureSpec {
        name: "avro_append",
        sql: "SELECT id, name FROM data ORDER BY id",
        expected_columns: &[
            ExpectedColumn {
                name: "id",
                data_type: DataType::Int32,
                nullable: true,
            },
            ExpectedColumn {
                name: "name",
                data_type: DataType::Utf8View,
                nullable: true,
            },
        ],
        expected_rows_json: r#"[[1,"a"],[2,"b"],[3,"c"],[4,"d"]]"#,
    },
    FixtureSpec {
        name: "dynamic_pk",
        sql: "SELECT id, payload FROM data ORDER BY id",
        expected_columns: &[
            ExpectedColumn {
                name: "id",
                data_type: DataType::Int32,
                nullable: false,
            },
            ExpectedColumn {
                name: "payload",
                data_type: DataType::Utf8View,
                nullable: true,
            },
        ],
        expected_rows_json: r#"[[0,"d0"],[1,"d1"],[2,"d2"],[3,"d3"],[4,"d4"],[5,"d5"],[6,"d6"],[7,"d7"]]"#,
    },
];

fn main() -> Result<(), Box<dyn Error>> {
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    runtime.block_on(run())
}

async fn run() -> Result<(), Box<dyn Error>> {
    let fixture_root = std::env::var_os("PAIMON_FIXTURE_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/paimon")
        });
    let requested = std::env::args().skip(1).collect::<Vec<_>>();
    let selected = select_fixtures(&requested)?;

    let mut observations = Vec::with_capacity(selected.len());
    for (ordinal, fixture) in selected.into_iter().enumerate() {
        observations.push(observe_fixture(&fixture_root, fixture, ordinal as u64 + 1).await?);
    }

    let output = json!({
        "observationVersion": 1,
        "reader": {
            "paimonRust": "0.4.0",
            "revision": "403a2b2e9bfc4ea66cd7e633619f1460efd18bc8",
            "datafusion": "54.1.0"
        },
        "fixtures": observations
    });
    if std::env::var_os("PAIMON_OBSERVER_CHECK_ONLY").is_some() {
        println!(
            "validated {} Paimon fixtures",
            output["fixtures"]
                .as_array()
                .expect("fixture observations are an array")
                .len()
        );
    } else {
        println!("{}", serde_json::to_string_pretty(&output)?);
    }
    Ok(())
}

fn select_fixtures(requested: &[String]) -> Result<Vec<FixtureSpec>, Box<dyn Error>> {
    if requested.is_empty() {
        return Ok(FIXTURES.to_vec());
    }

    let mut seen = BTreeSet::new();
    let mut selected = Vec::with_capacity(requested.len());
    for name in requested {
        if !seen.insert(name.as_str()) {
            return Err(std::io::Error::other(format!(
                "fixture `{name}` was requested more than once"
            ))
            .into());
        }
        let fixture = FIXTURES
            .iter()
            .find(|fixture| fixture.name == name)
            .copied()
            .ok_or_else(|| std::io::Error::other(format!("unknown fixture `{name}`")))?;
        selected.push(fixture);
    }
    Ok(selected)
}

async fn observe_fixture(
    fixture_root: &Path,
    fixture: FixtureSpec,
    session_number: u64,
) -> Result<Value, Box<dyn Error>> {
    let path = fixture_root.join(fixture.name).canonicalize()?;
    let session = open_paimon_table(path.clone(), session_number)
        .await
        .map_err(std::io::Error::other)?;

    let mut overview = serde_json::to_value(session.overview())?;
    for dynamic in [
        "sessionId",
        "sourcePath",
        "sourceRevision",
        "fileSize",
        "modifiedAt",
        "snapshotJson",
        "schemaJson",
    ] {
        overview
            .as_object_mut()
            .expect("Paimon overview serializes as an object")
            .remove(dynamic);
    }

    let manifests = serde_json::to_value(session.manifests_page(0, 500))?;
    let mut manifest_entries = Vec::new();
    let mut complete_retained_native_entries = Vec::new();
    for manifest in manifests["items"]
        .as_array()
        .expect("manifest page items are an array")
    {
        let reference = manifest["reference"]
            .as_str()
            .expect("manifest carries an opaque reference");
        let page = serde_json::to_value(
            session
                .manifest_entries_page(reference, 0, 500)
                .map_err(std::io::Error::other)?,
        )?;
        for entry in page["items"]
            .as_array()
            .expect("manifest-entry page items are an array")
        {
            let retained_reference = entry["retainedValueReference"]
                .as_str()
                .ok_or_else(|| std::io::Error::other("manifest entry has no retained value"))?;
            let declared_bytes = entry["nativeEntryBytes"]
                .as_u64()
                .ok_or_else(|| std::io::Error::other("manifest entry has no native byte count"))?;
            complete_retained_native_entries.push(read_complete_retained_native_entry(
                &session,
                reference,
                entry["ordinal"].as_u64().ok_or_else(|| {
                    std::io::Error::other("manifest entry has no structural ordinal")
                })?,
                retained_reference,
                declared_bytes,
            )?);
        }
        manifest_entries.push(page);
    }

    // This intentionally exercises the already pinned provider directly. It
    // is not prisena-core's production Query/Run seam and therefore does not
    // validate live-source checks, process serialization, SQLOptions, or Run
    // evidence composition.
    let context = SessionContext::new();
    context.register_table(
        "data",
        Arc::new(PaimonTableProvider::try_new(
            session.queryable().map_err(std::io::Error::other)?.clone(),
        )?),
    )?;
    let batches = context.sql(fixture.sql).await?.collect().await?;
    assert_query_schema(fixture, &batches)?;
    let observed_arrow_schema = batches[0]
        .schema()
        .fields()
        .iter()
        .map(|field| {
            json!({
                "name": field.name(),
                "dataType": format!("{:?}", field.data_type()),
                "nullable": field.is_nullable()
            })
        })
        .collect::<Vec<_>>();
    let actual_rows = typed_json_rows(&batches)?;
    let expected_rows = serde_json::from_str::<Vec<Vec<Value>>>(fixture.expected_rows_json)?;
    if actual_rows != expected_rows {
        return Err(std::io::Error::other(format!(
            "{} logical rows differ: expected {expected_rows:?}, got {actual_rows:?}",
            fixture.name
        ))
        .into());
    }

    let snapshots = numbered_json_files(&path.join("snapshot"), "snapshot-")?;
    let index_manifests = index_manifest_observations(&path, &snapshots).await?;

    Ok(json!({
        "name": fixture.name,
        "snapshots": snapshots,
        "schemas": numbered_json_files(&path.join("schema"), "schema-")?,
        "indexManifests": index_manifests,
        "artifacts": artifact_inventory(&path)?,
        "selectedRevision": overview,
        "manifests": manifests,
        "manifestEntries": manifest_entries,
        "completeRetainedNativeEntries": complete_retained_native_entries,
        "queryOracle": {
            "sql": fixture.sql,
            "arrowSchema": observed_arrow_schema,
            "rows": actual_rows,
            "status": "matched"
        }
    }))
}

fn assert_query_schema(
    fixture: FixtureSpec,
    batches: &[RecordBatch],
) -> Result<(), Box<dyn Error>> {
    let first = batches
        .first()
        .ok_or_else(|| std::io::Error::other("query oracle returned no RecordBatch"))?;
    let schema = first.schema();
    for batch in &batches[1..] {
        if batch.schema() != schema {
            return Err(std::io::Error::other(format!(
                "{} query batches disagree on Arrow schema",
                fixture.name
            ))
            .into());
        }
    }
    if schema.fields().len() != fixture.expected_columns.len() {
        return Err(std::io::Error::other(format!(
            "{} expected {} query columns but observed {}",
            fixture.name,
            fixture.expected_columns.len(),
            schema.fields().len()
        ))
        .into());
    }
    for (field, expected) in schema.fields().iter().zip(fixture.expected_columns) {
        if field.name() != expected.name
            || field.data_type() != &expected.data_type
            || field.is_nullable() != expected.nullable
        {
            return Err(std::io::Error::other(format!(
                "{} query column `{}` drifted: expected {} {:?} nullable={}, observed {} {:?} nullable={}",
                fixture.name,
                expected.name,
                expected.name,
                expected.data_type,
                expected.nullable,
                field.name(),
                field.data_type(),
                field.is_nullable()
            ))
            .into());
        }
    }
    Ok(())
}

fn typed_json_rows(batches: &[RecordBatch]) -> Result<Vec<Vec<Value>>, Box<dyn Error>> {
    if batches.is_empty() {
        return Ok(Vec::new());
    }

    let fields = batches[0]
        .schema()
        .fields()
        .iter()
        .map(|field| field.name().clone())
        .collect::<Vec<_>>();
    let references = batches.iter().collect::<Vec<_>>();
    let mut encoded = Vec::new();
    {
        let mut writer = WriterBuilder::new()
            .with_explicit_nulls(true)
            .build::<_, JsonArray>(&mut encoded);
        writer.write_batches(&references)?;
        writer.finish()?;
    }

    serde_json::from_slice::<Vec<Value>>(&encoded)?
        .into_iter()
        .map(|row| {
            let object = row
                .as_object()
                .ok_or_else(|| std::io::Error::other("Arrow JSON row is not an object"))?;
            fields
                .iter()
                .map(|field| {
                    object.get(field).cloned().ok_or_else(|| {
                        std::io::Error::other(format!(
                            "Arrow JSON row omitted field `{field}` despite explicit nulls"
                        ))
                    })
                })
                .collect::<Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
        .collect()
}

fn read_complete_retained_native_entry(
    session: &PaimonSession,
    manifest_reference: &str,
    entry_ordinal: u64,
    retained_reference: &str,
    declared_bytes: u64,
) -> Result<Value, Box<dyn Error>> {
    let declared_bytes = usize::try_from(declared_bytes)
        .map_err(|_| std::io::Error::other("native entry byte count does not fit this platform"))?;
    let mut payload = Vec::with_capacity(declared_bytes);
    let mut total = None;
    let mut kind = None;

    loop {
        let requested_offset = payload.len();
        let window = serde_json::to_value(
            session
                .retained_value_window(retained_reference, requested_offset, 0)
                .map_err(std::io::Error::other)?,
        )?;
        if window["reference"].as_str() != Some(retained_reference) {
            return Err(std::io::Error::other("retained window changed its reference").into());
        }
        let observed_offset = usize::try_from(
            window["offset"]
                .as_u64()
                .ok_or_else(|| std::io::Error::other("retained window has no offset"))?,
        )?;
        if observed_offset != requested_offset {
            return Err(std::io::Error::other(format!(
                "retained window offset drifted: requested {requested_offset}, got {observed_offset}"
            ))
            .into());
        }
        let observed_total = usize::try_from(
            window["total"]
                .as_u64()
                .ok_or_else(|| std::io::Error::other("retained window has no total"))?,
        )?;
        if total
            .replace(observed_total)
            .is_some_and(|prior| prior != observed_total)
        {
            return Err(
                std::io::Error::other("retained window total changed between pages").into(),
            );
        }
        let observed_kind = window["kind"]
            .as_str()
            .ok_or_else(|| std::io::Error::other("retained window has no kind"))?;
        if kind
            .replace(observed_kind.to_owned())
            .is_some_and(|prior| prior != observed_kind)
        {
            return Err(std::io::Error::other("retained window kind changed between pages").into());
        }
        let chunk = base64::engine::general_purpose::STANDARD.decode(
            window["bytesBase64"]
                .as_str()
                .ok_or_else(|| std::io::Error::other("retained window has no payload"))?,
        )?;
        if payload.len().saturating_add(chunk.len()) > observed_total {
            return Err(
                std::io::Error::other("retained window exceeded its declared total").into(),
            );
        }
        payload.extend_from_slice(&chunk);
        if payload.len() == observed_total {
            break;
        }
        if chunk.is_empty() {
            return Err(std::io::Error::other("retained window stopped before its total").into());
        }
    }

    if payload.len() != declared_bytes {
        return Err(std::io::Error::other(format!(
            "manifest entry declared {declared_bytes} native bytes but retained {}",
            payload.len()
        ))
        .into());
    }
    let decoded = serde_json::from_slice::<Value>(&payload)?;
    if !decoded.is_object() {
        return Err(
            std::io::Error::other("complete retained Manifest Entry is not a JSON object").into(),
        );
    }

    Ok(json!({
        "manifest": manifest_reference,
        "entryOrdinal": entry_ordinal,
        "reference": retained_reference,
        "kind": kind.expect("one retained window was read"),
        "bytes": payload.len(),
        "json": decoded
    }))
}

/// Decision-only historical extension: unlike the selected-revision evidence
/// above, this reads Index Manifest paths directly from trusted fixture
/// Snapshot JSON. It does not pass through production containment, witness, or
/// retained-Open evidence ownership.
async fn index_manifest_observations(
    table: &Path,
    snapshots: &[Value],
) -> Result<Vec<Value>, Box<dyn Error>> {
    let names = snapshots
        .iter()
        .filter_map(|snapshot| snapshot["indexManifest"].as_str())
        .collect::<BTreeSet<_>>();
    if names.is_empty() {
        return Ok(Vec::new());
    }

    let table_text = table
        .to_str()
        .ok_or_else(|| std::io::Error::other("fixture table path is not valid UTF-8"))?;
    let file_io = FileIO::from_path(table_text)?.build()?;
    let mut observations = Vec::with_capacity(names.len());
    for name in names {
        let path = table.join("manifest").join(name);
        let path_text = path
            .to_str()
            .ok_or_else(|| std::io::Error::other("index manifest path is not valid UTF-8"))?;
        let entries = IndexManifest::read(&file_io, path_text).await?;
        observations.push(json!({
            "fileName": name,
            "entries": entries
        }));
    }
    Ok(observations)
}

fn numbered_json_files(directory: &Path, prefix: &str) -> Result<Vec<Value>, Box<dyn Error>> {
    let mut files = fs::read_dir(directory)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(prefix))
        })
        .collect::<Vec<_>>();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let mut value = serde_json::from_str::<Value>(&fs::read_to_string(&path)?)?;
            value
                .as_object_mut()
                .expect("snapshot and schema files are JSON objects")
                .insert(
                    "_fixtureFile".to_owned(),
                    Value::String(
                        path.file_name()
                            .expect("numbered file has a name")
                            .to_string_lossy()
                            .into_owned(),
                    ),
                );
            Ok(value)
        })
        .collect()
}

fn artifact_inventory(root: &Path) -> Result<Vec<Value>, Box<dyn Error>> {
    let mut pending = vec![root.to_path_buf()];
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            if file_type.is_dir() {
                pending.push(entry.path());
            } else if file_type.is_file() {
                let path = entry.path();
                files.push(json!({
                    "path": path.strip_prefix(root)?.to_string_lossy(),
                    "bytes": entry.metadata()?.len()
                }));
            }
        }
    }
    files.sort_by(|left, right| left["path"].as_str().cmp(&right["path"].as_str()));
    Ok(files)
}
