//! Decision-only cost harness for the Paimon Deep Inspection Wayfinder map.
//!
//! This example measures the current production `PaimonSession` representation
//! and builds explicitly labelled JSON prototypes for evidence selected by
//! ADR-0060 through ADR-0062. It does not define a production ABI, implement a
//! decoder, or choose an Open/Run budget.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::Instant;

use base64::Engine as _;
use paimon::io::FileIO;
use paimon::spec::IndexManifest;
use prisena_paimon::{PaimonSession, open_paimon_table};
use serde::Serialize;
use serde_json::{Value, json};

const FIXTURES: &[&str] = &[
    "append_only",
    "pk_mor",
    "pk_dv",
    "orc_append",
    "schema_evo",
    "partitioned_buckets",
    "pk_changelog",
    "avro_append",
    "dynamic_pk",
];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct TimingStats {
    samples: usize,
    minimum_micros: f64,
    median_micros: f64,
    p95_micros: f64,
    maximum_micros: f64,
    mean_micros: f64,
    standard_deviation_micros: f64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Artifact {
    path: String,
    bytes: u64,
}

#[derive(Debug)]
struct NativeOccurrence {
    manifest_reference: String,
    role: String,
    ordinal: u64,
    kind: String,
    retained_reference: String,
    identity_key: String,
    identity: Value,
    total_buckets: i64,
    native: Value,
}

#[derive(Debug)]
struct IndexObservation {
    file_name: String,
    bytes: u64,
    entries: Vec<Value>,
}

struct CurrentRevisionPrototypeInput<'a> {
    overview: &'a Value,
    manifests: &'a Value,
    occurrences: &'a [NativeOccurrence],
    identity_references: &'a BTreeMap<String, String>,
    active: &'a BTreeSet<String>,
    partitions: &'a BTreeSet<String>,
    buckets: &'a BTreeSet<String>,
    index_entries: &'a [&'a Value],
    deletion_vectors: &'a [Value],
}

type NumberedJsonFile = (String, Value, u64);

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AvroEnvelope {
    path: String,
    file_bytes: u64,
    header_bytes: u64,
    metadata_entries: u64,
    blocks: u64,
    records: u64,
    stored_block_payload_bytes: u64,
    framing_and_sync_bytes: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct OrcEnvelope {
    path: String,
    file_bytes: u64,
    postscript_bytes: u64,
    footer_bytes: Option<u64>,
    metadata_bytes: Option<u64>,
    compression_kind: Option<u64>,
    compression_block_bytes: Option<u64>,
    version: Vec<u64>,
    magic: Option<String>,
}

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
    let warmups = env_usize("PAIMON_COST_WARMUPS", 3)?;
    let samples = env_usize("PAIMON_COST_SAMPLES", 25)?;
    if samples == 0 {
        return Err(std::io::Error::other("PAIMON_COST_SAMPLES must be positive").into());
    }

    let mut measurements = Vec::with_capacity(FIXTURES.len());
    let mut session_number = 1_u64;
    for fixture in FIXTURES {
        let table = fixture_root.join(fixture).canonicalize()?;
        for _ in 0..warmups {
            let session = open_paimon_table(table.clone(), session_number)
                .await
                .map_err(std::io::Error::other)?;
            black_box(session.retained_bytes());
            session_number += 1;
        }

        let mut elapsed = Vec::with_capacity(samples);
        for _ in 0..samples {
            let started = Instant::now();
            let session = open_paimon_table(table.clone(), session_number)
                .await
                .map_err(std::io::Error::other)?;
            black_box(session.retained_bytes());
            elapsed.push(started.elapsed().as_secs_f64() * 1_000_000.0);
            session_number += 1;
        }

        let session = open_paimon_table(table.clone(), session_number)
            .await
            .map_err(std::io::Error::other)?;
        session_number += 1;
        measurements.push(measure_fixture(fixture, &table, &session, timing_stats(elapsed)).await?);
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "measurementVersion": 1,
            "classification": "decisionOnlyCurrentMeasurementAndExplicitPrototypeModels",
            "reader": {
                "paimonRust": "0.4.0",
                "revision": "403a2b2e9bfc4ea66cd7e633619f1460efd18bc8",
                "datafusion": "54.1.0"
            },
            "method": {
                "cargoProfile": "releaseRequiredByReproductionCommand",
                "warmupsPerFixture": warmups,
                "samplesPerFixture": samples,
                "cacheState": "warmLocalOsCacheNotFlushed",
                "timer": "std::time::InstantAroundOpenPaimonTable",
                "currentAccount": "productionPaimonSessionDeterministicPolicyAccountingNotRss",
                "prototypeRepresentations": "serializedJsonOnlyNotProductionRustLayout"
            },
            "fixtures": measurements
        }))?
    );
    Ok(())
}

async fn measure_fixture(
    name: &str,
    table: &Path,
    session: &PaimonSession,
    timing: TimingStats,
) -> Result<Value, Box<dyn Error>> {
    let artifacts = artifact_inventory(table)?;
    let tree_bytes = artifacts.iter().map(|artifact| artifact.bytes).sum::<u64>();
    let snapshot_files = numbered_json_files(&table.join("snapshot"), "snapshot-")?;
    let schema_files = numbered_json_files(&table.join("schema"), "schema-")?;
    let snapshots = snapshot_files
        .iter()
        .map(|(_, value, _)| value.clone())
        .collect::<Vec<_>>();
    let schemas = schema_files
        .iter()
        .map(|(_, value, _)| value.clone())
        .collect::<Vec<_>>();
    let snapshot_raw_bytes = snapshot_files
        .iter()
        .map(|(_, _, bytes)| *bytes)
        .sum::<u64>();
    let schema_raw_bytes = schema_files.iter().map(|(_, _, bytes)| *bytes).sum::<u64>();
    let snapshot_projection_bytes = serde_json::to_vec(&snapshots)?.len();
    let schema_projection_bytes = serde_json::to_vec(&schemas)?.len();

    let overview = serde_json::to_value(session.overview())?;
    let selected_snapshot = overview["snapshotJson"]
        .as_str()
        .map(serde_json::from_str::<Value>)
        .transpose()?
        .unwrap_or(Value::Null);
    let selected_schema = overview["schemaJson"]
        .as_str()
        .map(serde_json::from_str::<Value>)
        .transpose()?
        .unwrap_or(Value::Null);
    let selected_index_manifest = selected_snapshot["indexManifest"].as_str();

    let manifests = serde_json::to_value(session.manifests_page(0, 500))?;
    let mut native_value_bytes = BTreeMap::<String, Vec<u8>>::new();
    let mut occurrences = Vec::<NativeOccurrence>::new();
    let mut entry_pages = Vec::<Value>::new();
    let mut max_entry_page_bytes = 0_usize;
    let mut manifest_artifacts = BTreeMap::<String, u64>::new();
    let mut semantic_manifest_artifacts = BTreeMap::<String, u64>::new();
    let mut semantic_manifest_occurrences = 0_u64;
    let mut changelog_manifest_occurrences = 0_u64;
    let mut changelog_entry_occurrences = 0_u64;

    for manifest in manifests["items"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("manifest page items are not an array"))?
    {
        let reference = required_str(manifest, "reference")?.to_owned();
        let role = required_str(manifest, "role")?.to_owned();
        let file_name = required_str(manifest, "fileName")?.to_owned();
        manifest_artifacts
            .entry(file_name)
            .or_insert(manifest["observedFileSize"].as_u64().unwrap_or(0));
        if role != "index" {
            semantic_manifest_occurrences += 1;
            semantic_manifest_artifacts
                .entry(required_str(manifest, "fileName")?.to_owned())
                .or_insert(manifest["observedFileSize"].as_u64().unwrap_or(0));
        }
        if role == "changelog" {
            changelog_manifest_occurrences += 1;
        }
        let page = serde_json::to_value(
            session
                .manifest_entries_page(&reference, 0, 500)
                .map_err(std::io::Error::other)?,
        )?;
        let page_bytes = serde_json::to_vec(&page)?.len();
        max_entry_page_bytes = max_entry_page_bytes.max(page_bytes);
        for item in page["items"]
            .as_array()
            .ok_or_else(|| std::io::Error::other("manifest entry items are not an array"))?
        {
            if role == "changelog" {
                changelog_entry_occurrences += 1;
            }
            let retained_reference = required_str(item, "retainedValueReference")?.to_owned();
            let retained = if let Some(retained) = native_value_bytes.get(&retained_reference) {
                retained.clone()
            } else {
                let retained = read_complete_retained_value(session, &retained_reference)?;
                native_value_bytes.insert(retained_reference.clone(), retained.clone());
                retained
            };
            let native = serde_json::from_slice::<Value>(&retained)?;
            let identity = native_identity(&native);
            let identity_key = serde_json::to_string(&identity)?;
            occurrences.push(NativeOccurrence {
                manifest_reference: reference.clone(),
                role: role.clone(),
                ordinal: item["ordinal"].as_u64().unwrap_or(0),
                kind: required_str(item, "kind")?.to_owned(),
                retained_reference,
                identity_key,
                identity,
                total_buckets: item["totalBuckets"].as_i64().unwrap_or(0),
                native,
            });
        }
        entry_pages.push(page);
    }

    let identity_keys = occurrences
        .iter()
        .map(|occurrence| occurrence.identity_key.clone())
        .collect::<BTreeSet<_>>();
    let identity_references = identity_keys
        .iter()
        .enumerate()
        .map(|(ordinal, key)| (key.clone(), format!("fi-{ordinal}")))
        .collect::<BTreeMap<_, _>>();
    let deletes = occurrences
        .iter()
        .filter(|occurrence| {
            matches!(occurrence.role.as_str(), "base" | "delta") && occurrence.kind == "delete"
        })
        .map(|occurrence| occurrence.identity_key.clone())
        .collect::<BTreeSet<_>>();
    let adds = occurrences
        .iter()
        .filter(|occurrence| {
            matches!(occurrence.role.as_str(), "base" | "delta") && occurrence.kind == "add"
        })
        .map(|occurrence| occurrence.identity_key.clone())
        .collect::<BTreeSet<_>>();
    let active = adds.difference(&deletes).cloned().collect::<BTreeSet<_>>();

    let active_occurrence = active
        .iter()
        .filter_map(|key| {
            occurrences
                .iter()
                .find(|occurrence| &occurrence.identity_key == key)
        })
        .collect::<Vec<_>>();
    let partition_keys = active_occurrence
        .iter()
        .map(|occurrence| serde_json::to_string(&occurrence.identity["partition"]))
        .collect::<Result<BTreeSet<_>, _>>()?;
    let bucket_coordinates = active_occurrence
        .iter()
        .map(|occurrence| {
            serde_json::to_string(&json!({
                "partition": occurrence.identity["partition"],
                "bucket": occurrence.identity["bucket"],
                "totalBuckets": occurrence.total_buckets
            }))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;

    let index_observations = index_manifest_observations(table, &snapshots).await?;
    let selected_indexes = index_observations
        .iter()
        .filter(|observation| Some(observation.file_name.as_str()) == selected_index_manifest)
        .collect::<Vec<_>>();
    let all_index_entries = index_observations
        .iter()
        .flat_map(|observation| observation.entries.iter())
        .collect::<Vec<_>>();
    let selected_index_entries = selected_indexes
        .iter()
        .flat_map(|observation| observation.entries.iter())
        .collect::<Vec<_>>();
    let all_dv = deletion_vector_declarations(&all_index_entries);
    let selected_dv = deletion_vector_declarations(&selected_index_entries);
    let all_dv_entries = index_entries_of_type(&all_index_entries, "DELETION_VECTORS");
    let all_hash = index_entries_of_type(&all_index_entries, "HASH");
    let selected_hash = index_entries_of_type(&selected_index_entries, "HASH");
    let (dv_payload_files, dv_payload_bytes) = index_payload_stats(table, &all_dv_entries)?;
    let (hash_payload_files, hash_payload_source_bytes) = index_payload_stats(table, &all_hash)?;

    let state_prototype = current_revision_account_prototype(CurrentRevisionPrototypeInput {
        overview: &overview,
        manifests: &manifests,
        occurrences: &occurrences,
        identity_references: &identity_references,
        active: &active,
        partitions: &partition_keys,
        buckets: &bucket_coordinates,
        index_entries: &selected_index_entries,
        deletion_vectors: &selected_dv,
    });
    let state_prototype_bytes = serde_json::to_vec(&state_prototype)?.len();
    let history_prototype = json!({
        "representation": "prototypeOnlyNotProductionLayout",
        "snapshots": snapshots,
        "schemas": schemas,
    });
    let history_prototype_bytes = serde_json::to_vec(&history_prototype)?.len();
    let query_scan_prototype = query_scan_account_prototype(
        &occurrences,
        &identity_references,
        &active,
        &bucket_coordinates,
    );
    let query_scan_prototype_bytes = serde_json::to_vec(&query_scan_prototype)?.len();
    let query_manifest_slots = occurrences
        .iter()
        .filter(|entry| matches!(entry.role.as_str(), "base" | "delta"))
        .map(|entry| entry.manifest_reference.as_str())
        .collect::<BTreeSet<_>>()
        .len();

    let avro_envelopes = artifacts
        .iter()
        .filter(|artifact| artifact.path.ends_with(".avro"))
        .map(|artifact| parse_avro_envelope(table, artifact))
        .collect::<Result<Vec<_>, _>>()?;
    let orc_envelopes = artifacts
        .iter()
        .filter(|artifact| artifact.path.ends_with(".orc"))
        .map(|artifact| parse_orc_envelope(table, artifact))
        .collect::<Result<Vec<_>, _>>()?;
    let avro_prototype_bytes = serde_json::to_vec(&json!({
        "representation": "prototypeOcfEnvelopeNotProductionArena",
        "files": avro_envelopes,
    }))?
    .len();
    let orc_prototype_bytes = serde_json::to_vec(&json!({
        "representation": "prototypeOrcTailEnvelopeNotDecodedStripeArena",
        "files": orc_envelopes,
    }))?
    .len();
    let avro_file_bytes = avro_envelopes
        .iter()
        .map(|value| value.file_bytes)
        .sum::<u64>();
    let avro_header_bytes = avro_envelopes
        .iter()
        .map(|value| value.header_bytes)
        .sum::<u64>();
    let avro_stored_payload_bytes = avro_envelopes
        .iter()
        .map(|value| value.stored_block_payload_bytes)
        .sum::<u64>();
    let avro_framing_bytes = avro_envelopes
        .iter()
        .map(|value| value.framing_and_sync_bytes)
        .sum::<u64>();
    let orc_file_bytes = orc_envelopes
        .iter()
        .map(|value| value.file_bytes)
        .sum::<u64>();
    let orc_postscript_bytes = orc_envelopes
        .iter()
        .map(|value| value.postscript_bytes)
        .sum::<u64>();
    let orc_footer_bytes = orc_envelopes
        .iter()
        .filter_map(|value| value.footer_bytes)
        .sum::<u64>();
    let orc_metadata_bytes = orc_envelopes
        .iter()
        .filter_map(|value| value.metadata_bytes)
        .sum::<u64>();

    let hash_payload = hash_payload_prototype(table, &all_hash)?;
    let hash_payload_bytes = serde_json::to_vec(&hash_payload)?.len();
    let dv_detail = json!({
        "representation": "prototypeDeclaredDvDetailSlotsNotDecodedPositions",
        "declarations": all_dv.iter().map(|declaration| json!({
            "dataFileName": declaration["f0"],
            "offset": declaration["f1"],
            "length": declaration["f2"],
            "declaredCardinality": declaration["_CARDINALITY"],
            "decodedPositions": {"producerReporting": "notReported"}
        })).collect::<Vec<_>>()
    });
    let dv_detail_bytes = serde_json::to_vec(&dv_detail)?.len();

    let overview_projection_bytes = serde_json::to_vec(session.overview())?.len();
    let manifest_page_bytes = serde_json::to_vec(&manifests)?.len();
    let entry_pages_bytes = entry_pages
        .iter()
        .map(|page| serde_json::to_vec(page).map(|bytes| bytes.len()))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .sum::<usize>();
    let retained_window_projection_bytes = native_value_bytes
        .keys()
        .map(|reference| {
            serde_json::to_vec(
                &session
                    .retained_value_window(reference, 0, 0)
                    .map_err(std::io::Error::other)?,
            )
            .map(|bytes| bytes.len())
            .map_err(Into::into)
        })
        .collect::<Result<Vec<usize>, Box<dyn Error>>>()?;

    let selected_manifest_artifact_bytes = semantic_manifest_artifacts.values().sum::<u64>();
    let history_manifest_union = artifacts
        .iter()
        .filter(|artifact| artifact.path.starts_with("manifest/"))
        .map(|artifact| artifact.bytes)
        .sum::<u64>();
    let complete_native_unique_bytes = native_value_bytes.values().map(Vec::len).sum::<usize>();
    let complete_native_occurrence_bytes = occurrences
        .iter()
        .map(|occurrence| native_value_bytes[&occurrence.retained_reference].len())
        .sum::<usize>();

    let changelog_payloads = artifacts
        .iter()
        .filter(|artifact| {
            Path::new(&artifact.path)
                .file_name()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value.starts_with("changelog-"))
        })
        .collect::<Vec<_>>();
    let index_payloads = artifacts
        .iter()
        .filter(|artifact| artifact.path.starts_with("index/"))
        .collect::<Vec<_>>();
    let positive_relative_path_bytes = modeled_positive_path_bytes(
        table,
        &artifacts,
        &selected_snapshot,
        &selected_schema,
        &manifest_artifacts,
        &active_occurrence,
        &selected_index_entries,
    )?;
    let snapshot_id = selected_snapshot["id"].as_i64().unwrap_or(0);
    let negative_next_snapshot_path = format!("snapshot/snapshot-{}", snapshot_id + 1);
    let modeled_positive_objects = session.witnessed_subjects().saturating_add(1);
    let modeled_negative_objects = 1_u64;

    Ok(json!({
        "name": name,
        "tree": {
            "files": artifacts.len(),
            "bytes": tree_bytes
        },
        "captureTiming": timing,
        "currentProduction": {
            "retainedAccount": {
                "retainedBytes": session.retained_bytes(),
                "metadataSourceReadBytes": session.metadata_source_read_bytes(),
                "witnessedSubjects": session.witnessed_subjects(),
                "providerPaths": session.provider_paths(),
                "opaqueHandles": session.opaque_handles(),
                "accountingKind": "deterministicPolicyAccountingNotRss"
            },
            "serializedProjection": {
                "overviewBytes": overview_projection_bytes,
                "manifestPageBytes": manifest_page_bytes,
                "allEntryPagesBytes": entry_pages_bytes,
                "largestEntryPageBytes": max_entry_page_bytes,
                "allFirstRetainedValueWindowsBytes": retained_window_projection_bytes.iter().sum::<usize>(),
                "largestFirstRetainedValueWindowBytes": retained_window_projection_bytes.iter().copied().max().unwrap_or(0),
                "sumOfIndependentPagesBytes": overview_projection_bytes + manifest_page_bytes + entry_pages_bytes,
                "note": "sumOfIndependentPages is diagnostic; these responses are not one production IPC payload"
            }
        },
        "measuredEvidencePopulation": {
            "snapshotHistory": {
                "count": snapshot_files.len(),
                "rawFileBytes": snapshot_raw_bytes,
                "serializedJsonArrayBytes": snapshot_projection_bytes
            },
            "schemaHistory": {
                "count": schema_files.len(),
                "rawFileBytes": schema_raw_bytes,
                "serializedJsonArrayBytes": schema_projection_bytes
            },
            "historyMetadataUnion": {
                "rootJsonBytes": snapshot_raw_bytes + schema_raw_bytes,
                "allManifestDirectoryBytes": history_manifest_union,
                "rootPlusManifestDirectoryBytes": snapshot_raw_bytes + schema_raw_bytes + history_manifest_union
            },
            "selectedRevision": {
                "currentRouteManifestItemsIncludingIndex": manifests["total"],
                "manifestOccurrences": semantic_manifest_occurrences,
                "manifestArtifacts": semantic_manifest_artifacts.len(),
                "manifestArtifactBytes": selected_manifest_artifact_bytes,
                "manifestEntryOccurrences": occurrences.len(),
                "dataFileIdentities": identity_keys.len(),
                "activeDataFileIdentities": active.len(),
                "partitionIdentities": partition_keys.len(),
                "bucketCoordinates": bucket_coordinates.len(),
                "indexManifestArtifacts": selected_indexes.len(),
                "indexManifestArtifactBytes": selected_indexes.iter().map(|value| value.bytes).sum::<u64>(),
                "indexEntryOccurrences": selected_index_entries.len(),
                "deletionVectorDeclarations": selected_dv.len(),
                "hashEntryOccurrences": selected_hash.len(),
                "changelogManifestOccurrences": changelog_manifest_occurrences,
                "changelogEntryOccurrences": changelog_entry_occurrences
            },
            "allTrackedHistory": {
                "indexManifestArtifacts": index_observations.len(),
                "indexManifestArtifactBytes": index_observations.iter().map(|value| value.bytes).sum::<u64>(),
                "indexEntryOccurrences": all_index_entries.len(),
                "deletionVectorDeclarations": all_dv.len(),
                "declaredDvCardinality": all_dv.iter().filter_map(|value| value["_CARDINALITY"].as_u64()).sum::<u64>(),
                "deletionVectorPayloadFiles": dv_payload_files,
                "deletionVectorPayloadBytes": dv_payload_bytes,
                "hashEntryOccurrences": all_hash.len(),
                "hashPayloadFiles": hash_payload_files,
                "hashPayloadBytes": hash_payload_source_bytes,
                "indexPayloadFiles": index_payloads.len(),
                "indexPayloadBytes": index_payloads.iter().map(|value| value.bytes).sum::<u64>(),
                "changelogPayloadFiles": changelog_payloads.len(),
                "changelogPayloadBytes": changelog_payloads.iter().map(|value| value.bytes).sum::<u64>()
            },
            "completeNativeValues": {
                "occurrenceReferences": occurrences.len(),
                "uniqueRetainedValues": native_value_bytes.len(),
                "uniqueRetainedBytes": complete_native_unique_bytes,
                "occurrenceBytesWithoutInterning": complete_native_occurrence_bytes,
                "bytesAvoidedByCurrentInterning": complete_native_occurrence_bytes.saturating_sub(complete_native_unique_bytes)
            },
            "providerInventory": {
                "paths": session.provider_paths(),
                "allWitnessedSubjects": session.witnessed_subjects()
            }
        },
        "prototypeRepresentations": {
            "currentRevisionAccount": {
                "serializedBytes": state_prototype_bytes,
                "classification": "actualFixtureEvidenceInPrototypeJsonNotProductionRustLayout"
            },
            "snapshotSchemaHistory": {
                "serializedBytes": history_prototype_bytes,
                "classification": "rootJsonOnlyPrototypeDoesNotDecodeEveryHistoricalManifestGraph"
            },
            "queryScanAccount": {
                "serializedBytes": query_scan_prototype_bytes,
                "scanInstances": 1,
                "manifestDecisionSlots": query_manifest_slots,
                "entryDecisionSlots": occurrences.iter().filter(|entry| matches!(entry.role.as_str(), "base" | "delta")).count(),
                "splitDecisionSlots": bucket_coordinates.len(),
                "plannedFileLinkSlots": active.len(),
                "classification": "shapeAndPopulationModelOnlyNoSamePassProducerEvidence"
            },
            "orcRetainedStructure": {
                "files": orc_envelopes.len(),
                "fileBytes": orc_file_bytes,
                "postscriptBytes": orc_postscript_bytes,
                "declaredFooterBytes": orc_footer_bytes,
                "declaredMetadataBytes": orc_metadata_bytes,
                "serializedEnvelopeBytes": orc_prototype_bytes,
                "classification": "tailEnvelopeMeasurementOnlyStripesStreamsAndIndexesRequirePerElementFormula"
            },
            "avroRetainedStructure": {
                "files": avro_envelopes.len(),
                "fileBytes": avro_file_bytes,
                "headerBytes": avro_header_bytes,
                "blocks": avro_envelopes.iter().map(|value| value.blocks).sum::<u64>(),
                "records": avro_envelopes.iter().map(|value| value.records).sum::<u64>(),
                "storedBlockPayloadBytes": avro_stored_payload_bytes,
                "framingAndSyncBytes": avro_framing_bytes,
                "serializedEnvelopeBytes": avro_prototype_bytes,
                "classification": "decisionOnlyOcfFramingParserAndPrototypeJsonNotProductionArena"
            },
            "deletionVectorDetail": {
                "serializedBytes": dv_detail_bytes,
                "declarations": all_dv.len(),
                "classification": "declaredRangeSlotsOnlyPositionsNotDecoded"
            },
            "dynamicHashDetail": {
                "serializedBytes": hash_payload_bytes,
                "entries": all_hash.len(),
                "decodedI32Slots": hash_payload["values"].as_array().map_or(0, Vec::len),
                "classification": "decisionOnlyBigEndianI32PrototypeNotProductDecoder"
            }
        },
        "guardedRemoteModel": {
            "classification": "sourceDerivedModelNotInjectedRemoteMeasurement",
            "positiveObjectRevisions": modeled_positive_objects,
            "negativeAbsenceObservations": modeled_negative_objects,
            "positiveRelativePathBytesLowerBound": positive_relative_path_bytes,
            "negativeRelativePathBytes": negative_next_snapshot_path.len(),
            "initialObservationHeadAttempts": modeled_positive_objects + modeled_negative_objects,
            "freezeRevalidationHeadAttempts": modeled_positive_objects + modeled_negative_objects,
            "minimumHeadAttemptsWithoutRetry": 2 * (modeled_positive_objects + modeled_negative_objects),
            "note": "adds LATEST and next-snapshot absence to the local witnessed union; GET/range/cache counts require injected transport and are intentionally not synthesized"
        }
    }))
}

fn current_revision_account_prototype(input: CurrentRevisionPrototypeInput<'_>) -> Value {
    let CurrentRevisionPrototypeInput {
        overview,
        manifests,
        occurrences,
        identity_references,
        active,
        partitions,
        buckets,
        index_entries,
        deletion_vectors,
    } = input;
    let manifest_artifacts = manifests["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|manifest| manifest["role"].as_str() != Some("index"))
        .map(|manifest| {
            json!({
                "manifestOccurrenceReference": manifest["reference"],
                "role": manifest["role"],
                "artifactName": manifest["fileName"],
                "entryCount": manifest["entryCount"]
            })
        })
        .collect::<Vec<_>>();
    let entries = occurrences
        .iter()
        .map(|occurrence| {
            let membership = if occurrence.role == "changelog" {
                "changelog"
            } else if active.contains(&occurrence.identity_key) {
                "active"
            } else {
                "inactive"
            };
            json!({
                "manifestOccurrenceReference": occurrence.manifest_reference,
                "sourceOrdinal": occurrence.ordinal,
                "role": occurrence.role,
                "kind": occurrence.kind,
                "dataFileIdentityReference": identity_references[&occurrence.identity_key],
                "retainedValueReference": occurrence.retained_reference,
                "membership": membership
            })
        })
        .collect::<Vec<_>>();
    let identities = identity_references
        .iter()
        .map(|(key, reference)| {
            json!({
                "reference": reference,
                "identity": serde_json::from_str::<Value>(key).expect("identity key is JSON"),
                "membership": if active.contains(key) { "active" } else { "inactive" }
            })
        })
        .collect::<Vec<_>>();
    json!({
        "representation": "prototypeOnlyNotProductionLayout",
        "targetRevision": {
            "branch": overview["branch"],
            "snapshotId": overview["snapshotId"],
            "schemaId": overview["schemaId"]
        },
        "manifestLedger": manifest_artifacts,
        "entryOccurrences": entries,
        "dataFileIdentities": identities,
        "partitions": partitions.iter().enumerate().map(|(ordinal, value)| json!({
            "reference": format!("partition-{ordinal}"),
            "binaryRow": serde_json::from_str::<Value>(value).expect("partition key is JSON")
        })).collect::<Vec<_>>(),
        "bucketCoordinates": buckets.iter().enumerate().map(|(ordinal, value)| json!({
            "reference": format!("bucket-{ordinal}"),
            "coordinate": serde_json::from_str::<Value>(value).expect("bucket key is JSON")
        })).collect::<Vec<_>>(),
        "indexEntries": index_entries,
        "deletionVectorDeclarations": deletion_vectors,
        "providerInventoryCrossCheck": {
            "status": "matched",
            "identityCount": active.len()
        },
        "provenance": {
            "decoder": "paimon-rust 0.4.0@403a2b2",
            "projection": "measurement-prototype-v1"
        }
    })
}

fn query_scan_account_prototype(
    occurrences: &[NativeOccurrence],
    identity_references: &BTreeMap<String, String>,
    active: &BTreeSet<String>,
    buckets: &BTreeSet<String>,
) -> Value {
    let ordinary = occurrences
        .iter()
        .filter(|occurrence| matches!(occurrence.role.as_str(), "base" | "delta"))
        .collect::<Vec<_>>();
    let ordinary_manifests = ordinary
        .iter()
        .map(|entry| entry.manifest_reference.as_str())
        .collect::<BTreeSet<_>>();
    json!({
        "representation": "prototypeOnlyNoSamePassProducerEvidence",
        "schemaVersion": 1,
        "scanInstances": [{
            "scanReference": "scan-0",
            "targetBindingReference": "target-binding-0",
            "pushedInput": {
                "projection": {"producerReporting": "notReported"},
                "predicate": {"producerReporting": "notReported"},
                "limit": {"applicability": "notApplicable", "producerReporting": "notReported"}
            },
            "metadataPlanning": {
                "trace": {"producerReporting": "notReported"},
                "manifestDecisionSlots": ordinary_manifests.iter().map(|reference| json!({
                    "manifestOccurrenceReference": reference,
                    "stage": "prototypeSlotNoOutcome"
                })).collect::<Vec<_>>(),
                "entryDecisionSlots": ordinary.iter().map(|entry| json!({
                    "manifestOccurrenceReference": entry.manifest_reference,
                    "entryOrdinal": entry.ordinal,
                    "dataFileIdentityReference": identity_references[&entry.identity_key],
                    "stage": "prototypeSlotNoOutcome"
                })).collect::<Vec<_>>(),
                "splitDecisionSlots": buckets.iter().enumerate().map(|(ordinal, _)| json!({
                    "splitReference": format!("split-{ordinal}"),
                    "stage": "prototypeSlotNoOutcome"
                })).collect::<Vec<_>>(),
                "plannedFileLinkSlots": active.iter().map(|key| json!({
                    "dataFileIdentityReference": identity_references[key]
                })).collect::<Vec<_>>()
            },
            "observedReads": {"producerReporting": "notReported"},
            "runtimePruning": {"producerReporting": "notReported"},
            "inventoryValidation": [
                {"boundary": "beforePlanning", "prototypeResult": "matched"},
                {"boundary": "afterPhysicalPlanning", "prototypeResult": "matched"},
                {"boundary": "afterExecution", "prototypeResult": "matched"}
            ]
        }]
    })
}

fn modeled_positive_path_bytes(
    table: &Path,
    artifacts: &[Artifact],
    snapshot: &Value,
    schema: &Value,
    manifest_artifacts: &BTreeMap<String, u64>,
    active: &[&NativeOccurrence],
    selected_index_entries: &[&Value],
) -> Result<usize, Box<dyn Error>> {
    let mut paths = BTreeSet::<String>::new();
    paths.insert("snapshot/LATEST".to_owned());
    if let Some(id) = snapshot["id"].as_i64() {
        paths.insert(format!("snapshot/snapshot-{id}"));
    }
    if let Some(id) = schema["id"].as_i64() {
        paths.insert(format!("schema/schema-{id}"));
    }
    for field in [
        "baseManifestList",
        "deltaManifestList",
        "changelogManifestList",
    ] {
        if let Some(name) = snapshot[field].as_str() {
            paths.insert(format!("manifest/{name}"));
        }
    }
    if let Some(name) = snapshot["indexManifest"].as_str() {
        paths.insert(format!("manifest/{name}"));
    }
    paths.extend(
        manifest_artifacts
            .keys()
            .map(|name| format!("manifest/{name}")),
    );
    for occurrence in active {
        if let Some(schema_id) = occurrence.native["_FILE"]["_SCHEMA_ID"].as_i64() {
            paths.insert(format!("schema/schema-{schema_id}"));
        }
        if let Some(file_name) = occurrence.native["_FILE"]["_FILE_NAME"].as_str()
            && let Some(path) = find_artifact_by_name(artifacts, file_name)
        {
            paths.insert(path.to_owned());
        }
        for extra in occurrence.native["_FILE"]["_EXTRA_FILES"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if let Some(path) = find_artifact_by_name(artifacts, extra) {
                paths.insert(path.to_owned());
            }
        }
    }
    for entry in selected_index_entries {
        if entry["_KIND"].as_i64() != Some(0) {
            continue;
        }
        if let Some(file_name) = entry["_FILE_NAME"].as_str()
            && let Some(path) = find_artifact_by_name(artifacts, file_name)
        {
            paths.insert(path.to_owned());
        }
    }
    let expected = paths.len();
    let _ = table;
    if expected == 0 {
        return Err(std::io::Error::other("modeled remote closure is empty").into());
    }
    Ok(paths.iter().map(String::len).sum())
}

fn find_artifact_by_name<'a>(artifacts: &'a [Artifact], name: &str) -> Option<&'a str> {
    artifacts.iter().find_map(|artifact| {
        (Path::new(&artifact.path)
            .file_name()
            .and_then(|value| value.to_str())
            == Some(name))
        .then_some(artifact.path.as_str())
    })
}

fn native_identity(native: &Value) -> Value {
    let file = &native["_FILE"];
    json!({
        "partition": native["_PARTITION"],
        "bucket": native["_BUCKET"],
        "level": file["_LEVEL"],
        "fileName": file["_FILE_NAME"],
        "extraFiles": file["_EXTRA_FILES"],
        "embeddedIndex": file["_EMBEDDED_FILE_INDEX"],
        "externalPath": file["_EXTERNAL_PATH"]
    })
}

fn read_complete_retained_value(
    session: &PaimonSession,
    reference: &str,
) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut payload = Vec::new();
    loop {
        let window = serde_json::to_value(
            session
                .retained_value_window(reference, payload.len(), 0)
                .map_err(std::io::Error::other)?,
        )?;
        let total = usize::try_from(
            window["total"]
                .as_u64()
                .ok_or_else(|| std::io::Error::other("retained window has no total"))?,
        )?;
        let chunk = base64::engine::general_purpose::STANDARD.decode(
            window["bytesBase64"]
                .as_str()
                .ok_or_else(|| std::io::Error::other("retained window has no payload"))?,
        )?;
        payload.extend_from_slice(&chunk);
        if payload.len() == total {
            return Ok(payload);
        }
        if payload.len() > total || chunk.is_empty() {
            return Err(std::io::Error::other("invalid retained value window sequence").into());
        }
    }
}

async fn index_manifest_observations(
    table: &Path,
    snapshots: &[Value],
) -> Result<Vec<IndexObservation>, Box<dyn Error>> {
    let names = snapshots
        .iter()
        .filter_map(|snapshot| snapshot["indexManifest"].as_str())
        .collect::<BTreeSet<_>>();
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let table_text = table
        .to_str()
        .ok_or_else(|| std::io::Error::other("fixture path is not UTF-8"))?;
    let file_io = FileIO::from_path(table_text)?.build()?;
    let mut result = Vec::with_capacity(names.len());
    for name in names {
        let path = table.join("manifest").join(name);
        let path_text = path
            .to_str()
            .ok_or_else(|| std::io::Error::other("index manifest path is not UTF-8"))?;
        let entries = IndexManifest::read(&file_io, path_text)
            .await?
            .into_iter()
            .map(serde_json::to_value)
            .collect::<Result<Vec<_>, _>>()?;
        result.push(IndexObservation {
            file_name: name.to_owned(),
            bytes: path.metadata()?.len(),
            entries,
        });
    }
    Ok(result)
}

fn deletion_vector_declarations(entries: &[&Value]) -> Vec<Value> {
    entries
        .iter()
        .filter(|entry| entry["_INDEX_TYPE"].as_str() == Some("DELETION_VECTORS"))
        .flat_map(|entry| {
            entry["_DELETIONS_VECTORS_RANGES"]
                .as_array()
                .into_iter()
                .flatten()
                .cloned()
        })
        .collect()
}

fn index_entries_of_type<'a>(entries: &'a [&Value], name: &str) -> Vec<&'a Value> {
    entries
        .iter()
        .copied()
        .filter(|entry| entry["_INDEX_TYPE"].as_str() == Some(name))
        .collect()
}

fn index_payload_stats(table: &Path, entries: &[&Value]) -> Result<(usize, u64), Box<dyn Error>> {
    let names = entries
        .iter()
        .filter_map(|entry| entry["_FILE_NAME"].as_str())
        .collect::<BTreeSet<_>>();
    let bytes = names.iter().try_fold(0_u64, |total, name| {
        let observed = table.join("index").join(name).metadata()?.len();
        total
            .checked_add(observed)
            .ok_or_else(|| std::io::Error::other("index payload byte accounting overflowed"))
    })?;
    Ok((names.len(), bytes))
}

fn hash_payload_prototype(table: &Path, entries: &[&Value]) -> Result<Value, Box<dyn Error>> {
    let mut values = Vec::<Value>::new();
    for (entry_ordinal, entry) in entries.iter().enumerate() {
        let Some(file_name) = entry["_FILE_NAME"].as_str() else {
            continue;
        };
        let bytes = fs::read(table.join("index").join(file_name))?;
        if bytes.len() % 4 != 0 {
            return Err(std::io::Error::other(format!(
                "HASH fixture `{file_name}` is not four-byte aligned"
            ))
            .into());
        }
        for (ordinal, chunk) in bytes.chunks_exact(4).enumerate() {
            values.push(json!({
                "indexEntryOrdinal": entry_ordinal,
                "valueOrdinal": ordinal,
                "signedBigEndianI32": i32::from_be_bytes(chunk.try_into().expect("four-byte chunk"))
            }));
        }
    }
    Ok(json!({
        "representation": "prototypeBigEndianI32SlotsNotProductDecoder",
        "values": values
    }))
}

fn numbered_json_files(
    directory: &Path,
    prefix: &str,
) -> Result<Vec<NumberedJsonFile>, Box<dyn Error>> {
    let mut paths = fs::read_dir(directory)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(prefix))
        })
        .collect::<Vec<_>>();
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let raw = fs::read(&path)?;
            let value = serde_json::from_slice::<Value>(&raw)?;
            Ok((
                path.file_name()
                    .expect("numbered JSON path has a name")
                    .to_string_lossy()
                    .into_owned(),
                value,
                u64::try_from(raw.len())?,
            ))
        })
        .collect()
}

fn artifact_inventory(root: &Path) -> Result<Vec<Artifact>, Box<dyn Error>> {
    let mut pending = vec![root.to_path_buf()];
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            if file_type.is_dir() {
                pending.push(entry.path());
            } else if file_type.is_file() {
                files.push(Artifact {
                    path: entry
                        .path()
                        .strip_prefix(root)?
                        .to_string_lossy()
                        .into_owned(),
                    bytes: entry.metadata()?.len(),
                });
            }
        }
    }
    files.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(files)
}

fn parse_avro_envelope(root: &Path, artifact: &Artifact) -> Result<AvroEnvelope, Box<dyn Error>> {
    let bytes = fs::read(root.join(&artifact.path))?;
    if bytes.len() < 20 || &bytes[..4] != b"Obj\x01" {
        return Err(
            std::io::Error::other(format!("{} is not an Avro OCF file", artifact.path)).into(),
        );
    }
    let mut cursor = 4_usize;
    let mut metadata_entries = 0_u64;
    loop {
        let count = read_avro_long(&bytes, &mut cursor)?;
        if count == 0 {
            break;
        }
        let entries = count.unsigned_abs();
        if count < 0 {
            let _block_bytes = read_avro_long(&bytes, &mut cursor)?;
        }
        for _ in 0..entries {
            skip_avro_bytes(&bytes, &mut cursor)?;
            skip_avro_bytes(&bytes, &mut cursor)?;
            metadata_entries += 1;
        }
    }
    cursor = cursor
        .checked_add(16)
        .ok_or_else(|| std::io::Error::other("Avro header offset overflow"))?;
    if cursor > bytes.len() {
        return Err(std::io::Error::other("Avro sync marker exceeds file").into());
    }
    let header_bytes = cursor;
    let mut blocks = 0_u64;
    let mut records = 0_u64;
    let mut payload_bytes = 0_u64;
    while cursor < bytes.len() {
        let count = read_avro_long(&bytes, &mut cursor)?;
        let stored = read_avro_long(&bytes, &mut cursor)?;
        if count < 0 || stored < 0 {
            return Err(std::io::Error::other("Avro block has a negative count or size").into());
        }
        let stored = usize::try_from(stored)?;
        cursor = cursor
            .checked_add(stored)
            .and_then(|value| value.checked_add(16))
            .ok_or_else(|| std::io::Error::other("Avro block offset overflow"))?;
        if cursor > bytes.len() {
            return Err(std::io::Error::other("Avro block exceeds file").into());
        }
        blocks += 1;
        records = records.saturating_add(u64::try_from(count)?);
        payload_bytes = payload_bytes.saturating_add(u64::try_from(stored)?);
    }
    Ok(AvroEnvelope {
        path: artifact.path.clone(),
        file_bytes: artifact.bytes,
        header_bytes: u64::try_from(header_bytes)?,
        metadata_entries,
        blocks,
        records,
        stored_block_payload_bytes: payload_bytes,
        framing_and_sync_bytes: artifact
            .bytes
            .saturating_sub(u64::try_from(header_bytes)?)
            .saturating_sub(payload_bytes),
    })
}

fn read_avro_long(bytes: &[u8], cursor: &mut usize) -> Result<i64, Box<dyn Error>> {
    let mut encoded = 0_u64;
    let mut shift = 0_u32;
    loop {
        let byte = *bytes
            .get(*cursor)
            .ok_or_else(|| std::io::Error::other("truncated Avro long"))?;
        *cursor += 1;
        encoded |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            let decoded = ((encoded >> 1) as i64) ^ (-((encoded & 1) as i64));
            return Ok(decoded);
        }
        shift += 7;
        if shift >= 64 {
            return Err(std::io::Error::other("Avro long exceeds 64 bits").into());
        }
    }
}

fn skip_avro_bytes(bytes: &[u8], cursor: &mut usize) -> Result<(), Box<dyn Error>> {
    let length = read_avro_long(bytes, cursor)?;
    if length < 0 {
        return Err(std::io::Error::other("negative Avro byte-string length").into());
    }
    *cursor = cursor
        .checked_add(usize::try_from(length)?)
        .ok_or_else(|| std::io::Error::other("Avro byte-string offset overflow"))?;
    if *cursor > bytes.len() {
        return Err(std::io::Error::other("Avro byte string exceeds file").into());
    }
    Ok(())
}

fn parse_orc_envelope(root: &Path, artifact: &Artifact) -> Result<OrcEnvelope, Box<dyn Error>> {
    let bytes = fs::read(root.join(&artifact.path))?;
    let postscript_length = usize::from(
        *bytes
            .last()
            .ok_or_else(|| std::io::Error::other("empty ORC file"))?,
    );
    let postscript_start = bytes
        .len()
        .checked_sub(postscript_length + 1)
        .ok_or_else(|| std::io::Error::other("invalid ORC postscript length"))?;
    let postscript = &bytes[postscript_start..bytes.len() - 1];
    let fields = protobuf_fields(postscript)?;
    let version = fields
        .get(&4)
        .and_then(|values| values.first())
        .and_then(|value| value.as_bytes())
        .map(parse_packed_varints)
        .transpose()?
        .unwrap_or_default();
    Ok(OrcEnvelope {
        path: artifact.path.clone(),
        file_bytes: artifact.bytes,
        postscript_bytes: u64::try_from(postscript_length + 1)?,
        footer_bytes: first_varint(&fields, 1),
        metadata_bytes: first_varint(&fields, 5),
        compression_kind: first_varint(&fields, 2),
        compression_block_bytes: first_varint(&fields, 3),
        version,
        magic: fields
            .get(&8000)
            .and_then(|values| values.first())
            .and_then(|value| value.as_bytes())
            .map(|value| String::from_utf8_lossy(value).into_owned()),
    })
}

#[derive(Debug)]
enum ProtobufValue {
    Varint(u64),
    Bytes(Vec<u8>),
}

impl ProtobufValue {
    fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(value) => Some(value),
            Self::Varint(_) => None,
        }
    }
}

fn protobuf_fields(bytes: &[u8]) -> Result<BTreeMap<u64, Vec<ProtobufValue>>, Box<dyn Error>> {
    let mut cursor = 0_usize;
    let mut result = BTreeMap::<u64, Vec<ProtobufValue>>::new();
    while cursor < bytes.len() {
        let tag = read_varint(bytes, &mut cursor)?;
        let field = tag >> 3;
        let wire = tag & 7;
        let value = match wire {
            0 => ProtobufValue::Varint(read_varint(bytes, &mut cursor)?),
            1 => {
                let start = cursor;
                cursor = cursor.saturating_add(8);
                ProtobufValue::Bytes(
                    bytes
                        .get(start..cursor)
                        .ok_or_else(|| std::io::Error::other("truncated fixed64 protobuf field"))?
                        .to_vec(),
                )
            }
            2 => {
                let length = usize::try_from(read_varint(bytes, &mut cursor)?)?;
                let end = cursor
                    .checked_add(length)
                    .ok_or_else(|| std::io::Error::other("protobuf length overflow"))?;
                let value = bytes
                    .get(cursor..end)
                    .ok_or_else(|| std::io::Error::other("truncated protobuf bytes"))?
                    .to_vec();
                cursor = end;
                ProtobufValue::Bytes(value)
            }
            5 => {
                let start = cursor;
                cursor = cursor.saturating_add(4);
                ProtobufValue::Bytes(
                    bytes
                        .get(start..cursor)
                        .ok_or_else(|| std::io::Error::other("truncated fixed32 protobuf field"))?
                        .to_vec(),
                )
            }
            _ => return Err(std::io::Error::other("unsupported protobuf wire type").into()),
        };
        result.entry(field).or_default().push(value);
    }
    Ok(result)
}

fn first_varint(fields: &BTreeMap<u64, Vec<ProtobufValue>>, field: u64) -> Option<u64> {
    fields
        .get(&field)
        .and_then(|values| values.first())
        .and_then(|value| match value {
            ProtobufValue::Varint(value) => Some(*value),
            ProtobufValue::Bytes(_) => None,
        })
}

fn parse_packed_varints(bytes: &[u8]) -> Result<Vec<u64>, Box<dyn Error>> {
    let mut cursor = 0;
    let mut values = Vec::new();
    while cursor < bytes.len() {
        values.push(read_varint(bytes, &mut cursor)?);
    }
    Ok(values)
}

fn read_varint(bytes: &[u8], cursor: &mut usize) -> Result<u64, Box<dyn Error>> {
    let mut result = 0_u64;
    let mut shift = 0_u32;
    loop {
        let byte = *bytes
            .get(*cursor)
            .ok_or_else(|| std::io::Error::other("truncated varint"))?;
        *cursor += 1;
        result |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(result);
        }
        shift += 7;
        if shift >= 64 {
            return Err(std::io::Error::other("varint exceeds 64 bits").into());
        }
    }
}

fn required_str<'a>(value: &'a Value, field: &str) -> Result<&'a str, Box<dyn Error>> {
    value[field]
        .as_str()
        .ok_or_else(|| std::io::Error::other(format!("missing string field `{field}`")).into())
}

fn env_usize(name: &str, default: usize) -> Result<usize, Box<dyn Error>> {
    std::env::var(name)
        .map(|value| value.parse::<usize>().map_err(Into::into))
        .unwrap_or(Ok(default))
}

fn timing_stats(mut samples: Vec<f64>) -> TimingStats {
    samples.sort_by(f64::total_cmp);
    let count = samples.len();
    let mean = samples.iter().sum::<f64>() / count as f64;
    let variance = samples
        .iter()
        .map(|sample| {
            let delta = sample - mean;
            delta * delta
        })
        .sum::<f64>()
        / count as f64;
    TimingStats {
        samples: count,
        minimum_micros: samples[0],
        median_micros: percentile(&samples, 0.50),
        p95_micros: percentile(&samples, 0.95),
        maximum_micros: samples[count - 1],
        mean_micros: mean,
        standard_deviation_micros: variance.sqrt(),
    }
}

fn percentile(samples: &[f64], percentile: f64) -> f64 {
    let index = ((samples.len() - 1) as f64 * percentile).ceil() as usize;
    samples[index]
}
