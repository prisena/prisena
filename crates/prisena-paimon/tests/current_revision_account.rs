use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use paimon::io::FileIO;
use paimon::spec::{FileKind, Manifest, ManifestEntry, ManifestList};
use prisena_paimon::{
    PaimonAccountPageKind, PaimonAccountPageParent, PaimonAccountPageRequest, open_paimon_table,
    open_remote_paimon_table_with_policy,
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/paimon")
        .join(name)
}

#[tokio::test]
async fn current_revision_root_and_manifest_occurrences_are_session_scoped() {
    let first = open_paimon_table(fixture("append_only"), 1)
        .await
        .expect("append_only should open");
    let second = open_paimon_table(fixture("append_only"), 2)
        .await
        .expect("the same Revision should open independently");

    let root = serde_json::to_value(first.current_revision_root())
        .expect("Current Revision root should serialize");
    assert_eq!(root["accountSchemaVersion"], 2);
    assert_eq!(root["origin"]["kind"], "native");
    assert_eq!(root["targetRevision"]["branch"], "main");
    assert_eq!(root["targetRevision"]["snapshotId"], "2");
    assert_eq!(root["targetRevision"]["schemaId"], "0");
    assert_eq!(
        root["sections"]["manifestLedger"]["provenance"]["kind"],
        "decoderNative"
    );
    assert_eq!(
        root["sections"]["providerInventory"]["provenance"]["kind"],
        "providerDerived"
    );
    let snapshot_raw = &root["targetRevision"]["snapshotValue"];
    let schema_raw = &root["targetRevision"]["schemaValue"];
    assert!(
        snapshot_raw["retainedValueReference"]
            .as_str()
            .is_some_and(|reference| reference.starts_with("paimon-retained-value-"))
    );
    assert!(schema_raw["retainedValueReference"].is_string());
    assert!(
        snapshot_raw["totalBytes"]
            .as_u64()
            .is_some_and(|bytes| bytes > 0)
    );
    assert!(
        snapshot_raw["previewUtf8"]
            .as_str()
            .is_some_and(|value| value.contains("\"id\""))
    );
    let overview = serde_json::to_value(first.overview()).expect("Overview serializes");
    assert!(overview.get("snapshotJson").is_none());
    assert!(overview.get("schemaJson").is_none());
    let snapshot_window = serde_json::to_value(
        first
            .retained_value_window(
                snapshot_raw["retainedValueReference"].as_str().unwrap(),
                0,
                128,
            )
            .expect("selected Snapshot raw window should project"),
    )
    .expect("Snapshot window serializes");
    assert_eq!(snapshot_window["kind"], "snapshotJson");
    assert_eq!(root["sections"]["manifestLedger"]["status"], "available");
    assert_eq!(root["sections"]["activeFiles"]["status"], "available");
    assert!(
        root["policyVersion"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );
    assert!(root["capabilities"].is_array());
    assert_eq!(root["capabilities"].as_array().map(Vec::len), Some(110));
    assert!(root["capabilities"].as_array().is_some_and(|capabilities| {
        capabilities.iter().all(|capability| {
            capability["family"].is_string()
                && capability["surface"].is_string()
                && capability["support"].is_string()
                && capability["basis"].is_string()
                && capability["dependencyRevision"].is_string()
                && ((capability["support"] == "implemented" && capability["reason"].is_null())
                    || (capability["support"] == "notImplemented"
                        && capability["reason"].is_string()))
        })
    }));
    assert!(
        root["capabilities"]
            .as_array()
            .is_some_and(|capabilities| capabilities
                .iter()
                .any(|capability| capability["family"] == "orcData"
                    && capability["surface"] == "retainedStructure"
                    && capability["reason"] == "decoderAndFixtureMissing"))
    );
    assert!(root["causalLimits"].is_array());
    assert!(
        root.to_string()
            .contains("physicalRecordsAreNotLogicalRows")
    );
    assert_eq!(root["providerInventory"]["status"], "agrees");
    for capability in &first.current_revision_root().capabilities {
        prisena_model::CapabilityDisposition {
            support: capability.support,
            basis: capability.basis,
            reason: capability.reason,
        }
        .validate()
        .expect("every capability cell should be a legal support/basis/reason combination");
    }

    let request = PaimonAccountPageRequest {
        kind: PaimonAccountPageKind::ManifestOccurrences,
        parent: None,
        offset: 0,
        limit: 100,
    };
    let first_page = first
        .current_account_page(request.clone())
        .expect("retained occurrence page should project");
    let second_page = second
        .current_account_page(request)
        .expect("the equal Revision should project independently");
    let first_json = serde_json::to_value(&first_page).expect("page should serialize");
    let second_json = serde_json::to_value(&second_page).expect("page should serialize");

    assert_eq!(first_json["kind"], "manifestOccurrences");
    assert!(first_json["parent"].is_null());
    assert_eq!(first_json["status"], "available");
    assert_eq!(first_json["offset"], 0);
    assert_eq!(first_json["limit"], 100);
    assert!(first_json["total"].as_u64().is_some_and(|total| total > 0));
    assert_eq!(first_json["coverage"]["status"], "complete");
    let first_reference = first_json["items"][0]["manifestOccurrenceReference"]
        .as_str()
        .expect("occurrence should carry its opaque reference");
    let second_reference = second_json["items"][0]["manifestOccurrenceReference"]
        .as_str()
        .expect("second occurrence should carry its opaque reference");
    assert!(first_reference.starts_with("paimon-manifest-occurrence-"));
    assert!(first_json["items"][0]["declaringManifestList"].is_string());
    assert!(
        first_json["items"][0]["retainedValueReference"]
            .as_str()
            .is_some_and(|reference| reference.starts_with("paimon-retained-value-"))
    );
    assert_ne!(first_reference, second_reference);
    assert!(
        !first_json
            .to_string()
            .contains(first.overview().source_path.as_str())
    );
}

#[tokio::test]
async fn phase_one_capability_matrix_matches_every_accepted_family_surface_cell() {
    const I_P: &str = "implemented/pinnedDependency";
    const N_P_SNA: &str = "notImplemented/pinnedDependency/surfaceNotApplicable";
    const N_P_WHOLE: &str = "notImplemented/pinnedDependency/wholeTableQueryOnly";
    const N_P_CUT: &str = "notImplemented/pinnedDependency/productCut";
    const N_P_MISSING: &str = "notImplemented/pinnedDependency/decoderAndFixtureMissing";
    const N_O_MISSING: &str = "notImplemented/prisenaOwnedPinnedFormat/decoderAndFixtureMissing";
    const N_DISABLED: &str = "notImplemented/dependencyFeatureDisabled/dependencyFeatureDisabled";
    const N_NEWER: &str = "notImplemented/newerUpstreamVocabulary/newerUpstreamVocabulary";
    const N_UNCLASSIFIED: &str = "notImplemented/pinnedDependency/unclassifiedExtraFile";
    const SURFACES: [&str; 5] = [
        "semantic",
        "retainedStructure",
        "liveDetail",
        "physicalPreview",
        "artifactQuery",
    ];
    const EXPECTED: [(&str, [&str; 5]); 22] = [
        ("activeParquetData", [I_P, I_P, I_P, I_P, N_P_WHOLE]),
        (
            "orcData",
            [I_P, N_O_MISSING, N_O_MISSING, N_O_MISSING, N_P_WHOLE],
        ),
        (
            "avroData",
            [I_P, N_O_MISSING, N_O_MISSING, N_O_MISSING, N_P_WHOLE],
        ),
        (
            "parquetChangelog",
            [I_P, N_P_CUT, N_P_CUT, N_P_CUT, N_P_WHOLE],
        ),
        (
            "orcChangelog",
            [I_P, N_O_MISSING, N_O_MISSING, N_O_MISSING, N_P_WHOLE],
        ),
        (
            "avroChangelog",
            [I_P, N_O_MISSING, N_O_MISSING, N_O_MISSING, N_P_WHOLE],
        ),
        (
            "indexManifestOccurrence",
            [I_P, I_P, N_P_SNA, N_P_SNA, N_P_WHOLE],
        ),
        (
            "deletionVector",
            [I_P, N_P_SNA, N_O_MISSING, N_P_SNA, N_P_WHOLE],
        ),
        (
            "dynamicHash",
            [I_P, N_P_SNA, N_O_MISSING, N_P_SNA, N_P_WHOLE],
        ),
        (
            "fileIndexContainer",
            [I_P, N_O_MISSING, N_O_MISSING, N_P_SNA, N_P_WHOLE],
        ),
        (
            "fileIndexFamilyPayload",
            [I_P, N_P_CUT, N_P_MISSING, N_P_SNA, N_P_WHOLE],
        ),
        (
            "dedicatedBlob",
            [I_P, N_O_MISSING, N_O_MISSING, N_O_MISSING, N_P_WHOLE],
        ),
        (
            "dedicatedVectorVortex",
            [I_P, N_DISABLED, N_DISABLED, N_DISABLED, N_DISABLED],
        ),
        (
            "unclassifiedExtraFile",
            [I_P, N_UNCLASSIFIED, N_UNCLASSIFIED, N_P_SNA, N_P_WHOLE],
        ),
        (
            "primaryKeyVector",
            [I_P, N_P_MISSING, N_P_CUT, N_P_SNA, N_P_CUT],
        ),
        (
            "primaryKeyFullText",
            [I_P, N_DISABLED, N_DISABLED, N_DISABLED, N_DISABLED],
        ),
        (
            "sortedGlobalBtree",
            [I_P, N_P_MISSING, N_P_MISSING, N_P_SNA, N_P_CUT],
        ),
        (
            "sortedGlobalBitmap",
            [I_P, N_P_MISSING, N_P_MISSING, N_P_SNA, N_P_CUT],
        ),
        (
            "globalVectorLumina",
            [I_P, N_P_MISSING, N_P_CUT, N_P_SNA, N_P_CUT],
        ),
        (
            "globalVectorIvf",
            [I_P, N_P_MISSING, N_P_CUT, N_P_SNA, N_P_CUT],
        ),
        (
            "globalFullText",
            [I_P, N_DISABLED, N_DISABLED, N_DISABLED, N_DISABLED],
        ),
        (
            "globalMultivalue",
            [N_NEWER, N_NEWER, N_NEWER, N_NEWER, N_NEWER],
        ),
    ];

    let session = open_paimon_table(fixture("append_only"), 101)
        .await
        .expect("append_only should expose the build capability contract");
    let capabilities = serde_json::to_value(session.current_revision_root())
        .expect("Current Revision root serializes")["capabilities"]
        .as_array()
        .expect("capabilities are one exhaustive array")
        .clone();
    assert_eq!(capabilities.len(), 110);
    let actual = capabilities
        .into_iter()
        .map(|cell| {
            let family = cell["family"].as_str().expect("family");
            let surface = cell["surface"].as_str().expect("surface");
            let support = cell["support"].as_str().expect("support");
            let basis = cell["basis"].as_str().expect("basis");
            let disposition = cell["reason"].as_str().map_or_else(
                || format!("{support}/{basis}"),
                |reason| format!("{support}/{basis}/{reason}"),
            );
            (format!("{family}/{surface}"), disposition)
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(actual.len(), 110, "every family/surface cell is unique");

    for (family, dispositions) in EXPECTED {
        for (surface, expected) in SURFACES.into_iter().zip(dispositions) {
            assert_eq!(
                actual
                    .get(&format!("{family}/{surface}"))
                    .map(String::as_str),
                Some(expected),
                "wrong Phase 1 disposition for {family}/{surface}"
            );
        }
    }
}

#[tokio::test]
async fn phase_one_capability_validator_rejects_a_generically_legal_wrong_cell() {
    let session = open_paimon_table(fixture("append_only"), 102)
        .await
        .expect("append_only should expose the build capability contract");
    let mut capability = session
        .current_revision_root()
        .capabilities
        .into_iter()
        .find(|cell| {
            serde_json::to_value(cell.family).expect("family serializes") == "deletionVector"
                && serde_json::to_value(cell.surface).expect("surface serializes") == "liveDetail"
        })
        .expect("DV live-detail cell exists");
    capability.reason = Some(prisena_model::CapabilityReason::ProductCut);

    assert!(
        capability.validate_phase_one().is_err(),
        "the Paimon matrix must reject a generic owned/productCut disposition for DV live detail"
    );
}

#[tokio::test]
async fn current_revision_parent_references_are_closed_and_session_scoped() {
    let session = open_paimon_table(fixture("append_only"), 22)
        .await
        .expect("append_only should open");
    let artifacts = serde_json::to_value(
        session
            .current_account_page(page_request(PaimonAccountPageKind::ManifestArtifacts))
            .expect("artifact roots should page"),
    )
    .expect("artifact page serializes");
    let reference = artifacts["items"][0]["manifestArtifactReference"]
        .as_str()
        .expect("artifact carries reference")
        .to_owned();
    let parent = PaimonAccountPageParent::ManifestArtifact {
        manifest_artifact_reference: reference.clone(),
    };
    let page = serde_json::to_value(
        session
            .current_account_page(PaimonAccountPageRequest {
                kind: PaimonAccountPageKind::ManifestEntries,
                parent: Some(parent.clone()),
                offset: 0,
                limit: 100,
            })
            .expect("matching typed parent should resolve"),
    )
    .expect("parent page serializes");
    assert_eq!(page["parent"]["kind"], "manifestArtifact");
    assert_eq!(page["parent"]["manifestArtifactReference"], reference);

    let wrong_namespace = PaimonAccountPageRequest {
        kind: PaimonAccountPageKind::ManifestEntries,
        parent: Some(PaimonAccountPageParent::ManifestArtifact {
            manifest_artifact_reference: "paimon-partition-forged-0".to_owned(),
        }),
        offset: 0,
        limit: 100,
    };
    assert!(session.current_account_page(wrong_namespace).is_err());

    let reopened = open_paimon_table(fixture("append_only"), 23)
        .await
        .expect("equal Revision reopens independently");
    assert!(
        reopened
            .current_account_page(PaimonAccountPageRequest {
                kind: PaimonAccountPageKind::ManifestEntries,
                parent: Some(parent),
                offset: 0,
                limit: 100,
            })
            .is_err()
    );
}

#[tokio::test]
async fn provider_unavailability_is_explicit_and_never_rewrites_membership() {
    let session = open_paimon_table(fixture("adversarial_data_file"), 24)
        .await
        .expect("rejected peer evidence should remain inspectable");
    let root = serde_json::to_value(session.current_revision_root())
        .expect("Current Revision root serializes");
    assert_eq!(root["providerInventory"]["status"], "unavailable");
    assert_eq!(
        root["sections"]["providerInventory"]["status"],
        "unavailable"
    );
    let identities = serde_json::to_value(
        session
            .current_account_page(page_request(PaimonAccountPageKind::DataFileIdentities))
            .expect("Manifest-derived identities should remain visible"),
    )
    .expect("identity page serializes");
    assert!(
        identities["items"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    assert!(identities["items"].as_array().is_some_and(|items| {
        items
            .iter()
            .all(|item| item["providerReadability"] != "readable")
    }));
}

#[tokio::test]
async fn repeated_manifest_occurrences_share_one_artifact_reference() {
    let scratch = ScratchTable::from_fixture("append_only");
    let snapshot: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(scratch.0.join("snapshot/snapshot-2"))
            .expect("Snapshot JSON should read"),
    )
    .expect("Snapshot JSON should decode");
    let list_name = snapshot["baseManifestList"]
        .as_str()
        .expect("Snapshot declares base Manifest List");
    let list_path = scratch.0.join("manifest").join(list_name);
    let file_io = FileIO::from_path(scratch.0.to_str().expect("scratch path is UTF-8"))
        .and_then(|builder| builder.build())
        .expect("scratch FileIO should build");
    let mut metas = ManifestList::read(
        &file_io,
        list_path.to_str().expect("Manifest List path is UTF-8"),
    )
    .await
    .expect("Manifest List should decode");
    let repeated = metas.first().expect("fixture list is populated").clone();
    metas.push(repeated);
    ManifestList::write(
        &file_io,
        list_path.to_str().expect("Manifest List path is UTF-8"),
        &metas,
    )
    .await
    .expect("duplicate occurrence should write");

    let session = open_paimon_table(scratch.0.clone(), 26)
        .await
        .expect("duplicate occurrence should not duplicate active identity semantics");
    let occurrences = serde_json::to_value(
        session
            .current_account_page(page_request(PaimonAccountPageKind::ManifestOccurrences))
            .expect("occurrences should page"),
    )
    .expect("occurrences serialize");
    let artifacts = serde_json::to_value(
        session
            .current_account_page(page_request(PaimonAccountPageKind::ManifestArtifacts))
            .expect("artifacts should page"),
    )
    .expect("artifacts serialize");
    assert!(occurrences["total"].as_u64().unwrap() > artifacts["total"].as_u64().unwrap());
    let refs = occurrences["items"]
        .as_array()
        .expect("occurrence items")
        .iter()
        .map(|item| item["manifestArtifactReference"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert!(
        refs.iter().enumerate().any(|(index, reference)| {
            refs.iter().skip(index + 1).any(|peer| peer == reference)
        })
    );
}

#[tokio::test]
async fn conflicting_complete_metadata_for_one_identity_disables_query_and_child_authority() {
    let scratch = ScratchTable::from_fixture("append_only");
    let manifest_path = std::fs::read_dir(scratch.0.join("manifest"))
        .expect("Manifest directory should list")
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with("manifest-") && !name.starts_with("manifest-list-")
                })
        })
        .expect("fixture has a Manifest artifact");
    let file_io = FileIO::from_path(scratch.0.to_str().expect("scratch path is UTF-8"))
        .and_then(|builder| builder.build())
        .expect("scratch FileIO should build");
    let manifest_text = manifest_path.to_str().expect("Manifest path is UTF-8");
    let mut entries = Manifest::read(&file_io, manifest_text)
        .await
        .expect("Manifest should decode");
    let source = entries.first().cloned().expect("Manifest is populated");
    let encoded = serde_json::to_value(&source).expect("Manifest Entry serializes");
    let mut conflicting_file = source.file().clone();
    conflicting_file.file_size += 1;
    entries.push(ManifestEntry::new(
        FileKind::Add,
        source.partition().to_vec(),
        encoded["_BUCKET"].as_i64().unwrap() as i32,
        encoded["_TOTAL_BUCKETS"].as_i64().unwrap() as i32,
        conflicting_file,
        encoded["_VERSION"].as_i64().unwrap() as i32,
    ));
    entries.push(ManifestEntry::new(
        FileKind::Add,
        source.partition().to_vec(),
        encoded["_BUCKET"].as_i64().unwrap() as i32,
        encoded["_TOTAL_BUCKETS"].as_i64().unwrap() as i32 + 1,
        source.file().clone(),
        encoded["_VERSION"].as_i64().unwrap() as i32,
    ));
    Manifest::write(&file_io, manifest_text, &entries)
        .await
        .expect("conflicting Manifest should write");

    let session = open_paimon_table(scratch.0.clone(), 27)
        .await
        .expect("conflicting retained evidence should remain inspectable");
    assert!(session.queryable().is_err());
    let root = serde_json::to_value(session.current_revision_root()).unwrap();
    assert_eq!(root["sections"]["activeFiles"]["status"], "conflict");
    let identities = serde_json::to_value(
        session
            .current_account_page(page_request(PaimonAccountPageKind::DataFileIdentities))
            .unwrap(),
    )
    .unwrap();
    let conflict = identities["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["membership"] == "conflict")
        .expect("one identity should retain conflict outcome");
    assert_eq!(conflict["metadataStatus"], "conflict");
    assert!(conflict["fileSize"].is_null());
    assert!(conflict["physicalRecords"].is_null());
    assert!(conflict["writeSchemaId"].is_null());
    assert_eq!(conflict["statistics"]["status"], "conflict");
    assert!(conflict["fileReference"].is_null());
    assert!(conflict["bucketCoordinateReference"].is_null());
    assert!(conflict["structureAvailability"]["fileReference"].is_null());
}

#[tokio::test]
async fn changelog_occurrences_never_enter_ordinary_membership_or_source_reveal() {
    let session = open_paimon_table(fixture("pk_changelog"), 33)
        .await
        .expect("pk_changelog should open");
    let entries = serde_json::to_value(
        session
            .current_account_page(page_request(PaimonAccountPageKind::ManifestEntries))
            .expect("Manifest entries should page"),
    )
    .expect("Manifest entry page serializes");
    let changelog_refs = entries["items"]
        .as_array()
        .expect("Manifest entries are an array")
        .iter()
        .filter(|item| item["role"] == "changelog")
        .map(|item| {
            assert!(item["dataFileIdentityReference"].is_null());
            assert!(item["membership"].is_null());
            item["manifestEntryReference"]
                .as_str()
                .expect("Changelog entry has an occurrence reference")
                .to_owned()
        })
        .collect::<std::collections::BTreeSet<_>>();
    assert!(!changelog_refs.is_empty());

    let identities = serde_json::to_value(
        session
            .current_account_page(page_request(PaimonAccountPageKind::DataFileIdentities))
            .expect("ordinary identities should page"),
    )
    .expect("identity page serializes");
    for identity in identities["items"].as_array().expect("identity items") {
        let sources = identity["manifestEntryReferences"]
            .as_array()
            .expect("Source Reveal references are complete");
        assert!(!sources.is_empty());
        assert!(sources.iter().all(|reference| {
            reference
                .as_str()
                .is_some_and(|reference| !changelog_refs.contains(reference))
        }));
    }
}

#[tokio::test]
async fn adversarial_tables_keep_safe_terminal_current_revision_evidence() {
    for (ordinal, name) in [
        "adversarial_manifest_list",
        "adversarial_manifest_name",
        "adversarial_data_file",
    ]
    .into_iter()
    .enumerate()
    {
        let session = open_paimon_table(fixture(name), 30 + ordinal as u64)
            .await
            .unwrap_or_else(|error| panic!("{name} should retain safe peer evidence: {error}"));
        assert!(session.queryable().is_err(), "{name} must not query");
        let root = serde_json::to_value(session.current_revision_root())
            .expect("terminal Current Revision root serializes");
        assert_ne!(root["providerInventory"]["status"], "agrees");
        let mut safe = root.to_string();
        for kind in [
            PaimonAccountPageKind::ManifestOccurrences,
            PaimonAccountPageKind::ManifestArtifacts,
            PaimonAccountPageKind::ManifestEntries,
            PaimonAccountPageKind::DataFileIdentities,
        ] {
            safe.push_str(
                &serde_json::to_string(
                    &session
                        .current_account_page(page_request(kind))
                        .unwrap_or_else(|error| panic!("{name} {kind:?}: {error}")),
                )
                .expect("terminal page serializes"),
            );
        }
        for forbidden in [
            "sourcePath",
            "objectKey",
            "versionId",
            "etag",
            "byteRange",
            "credential",
        ] {
            assert!(
                !safe.contains(forbidden),
                "{name} leaked {forbidden}: {safe}"
            );
        }
    }
}

#[tokio::test]
async fn all_clean_fixtures_share_the_current_revision_contract_over_injected_remote_input() {
    for (ordinal, name) in [
        "append_only",
        "pk_mor",
        "pk_dv",
        "orc_append",
        "schema_evo",
        "partitioned_buckets",
        "pk_changelog",
        "avro_append",
        "dynamic_pk",
    ]
    .into_iter()
    .enumerate()
    {
        let session = open_remote_paimon_table_with_policy(
            fixture_operator(name).await,
            name.to_owned(),
            format!("s3://warehouse/tables/{name}"),
            40 + ordinal as u64,
            &prisena_model::OpenBudgetPolicy::default(),
        )
        .await
        .unwrap_or_else(|error| panic!("remote {name} should open: {error}"));
        let root = serde_json::to_value(session.current_revision_root())
            .expect("remote Current Revision root serializes");
        assert_eq!(root["origin"]["kind"], "native", "{name}");
        assert_eq!(root["providerInventory"]["status"], "agrees", "{name}");
        let identities = serde_json::to_value(
            session
                .current_account_page(page_request(PaimonAccountPageKind::DataFileIdentities))
                .unwrap_or_else(|error| panic!("remote {name} identities: {error}")),
        )
        .expect("remote identity page serializes");
        assert!(identities["total"].as_u64().unwrap() > 0, "{name}");
        let safe = format!("{root}{identities}");
        for forbidden in ["sourcePath", "objectKey", "versionId", "etag", "byteRange"] {
            assert!(
                !safe.contains(forbidden),
                "remote {name} leaked {forbidden}"
            );
        }
    }
}

fn page_request(kind: PaimonAccountPageKind) -> PaimonAccountPageRequest {
    PaimonAccountPageRequest {
        kind,
        parent: None,
        offset: 0,
        limit: 500,
    }
}

#[tokio::test]
async fn current_revision_separates_entry_claims_identity_membership_and_layout() {
    let session = open_paimon_table(fixture("pk_dv"), 11)
        .await
        .expect("pk_dv should open");

    let identities = serde_json::to_value(
        session
            .current_account_page(page_request(PaimonAccountPageKind::DataFileIdentities))
            .expect("identity account should page"),
    )
    .expect("identity page should serialize");
    let items = identities["items"]
        .as_array()
        .expect("identity items should be an array");
    assert_eq!(
        items
            .iter()
            .filter(|item| item["membership"] == "active")
            .count(),
        2,
        "the head has two unique active physical identities"
    );
    assert!(items.iter().any(|item| item["membership"] == "inactive"));
    assert!(
        items
            .iter()
            .filter(|item| item["membership"] == "inactive")
            .all(
                |item| item["structureAvailability"]["status"] == "notApplicable"
                    && item["structureAvailability"]["reason"]
                        == "Inactive identities do not receive child read authority."
            )
    );
    assert!(
        items
            .iter()
            .filter(|item| item["membership"] != "active")
            .all(|item| {
                item["fileReference"].is_null()
                    && item["structureAvailability"]["fileReference"].is_null()
            })
    );
    assert!(items.iter().all(|item| {
        item["dataFileIdentityReference"]
            .as_str()
            .is_some_and(|reference| reference.starts_with("paimon-data-file-identity-"))
    }));
    assert!(items.iter().all(|item| {
        item["statistics"]["writeSchemaId"] == item["writeSchemaId"]
            && item["statistics"]["rawRetainedValueReference"]
                .as_str()
                .is_some_and(|reference| reference.starts_with("paimon-retained-value-"))
    }));
    assert!(
        items
            .iter()
            .filter(|item| item["membership"] == "active")
            .all(|item| item["fileReference"]
                .as_str()
                .is_some_and(|reference| reference.starts_with("paimon-file-")))
    );

    let entries = serde_json::to_value(
        session
            .current_account_page(page_request(PaimonAccountPageKind::ManifestEntries))
            .expect("all entry occurrences should page without a parent filter"),
    )
    .expect("entry page should serialize");
    assert_eq!(entries["total"], 14);
    assert!(entries["items"].as_array().is_some_and(|items| {
        items
            .iter()
            .any(|entry| entry["kind"] == "delete" && entry["membership"] == "inactive")
    }));
}

#[tokio::test]
async fn statistics_distinguish_missing_write_schema_from_typed_availability() {
    let session = open_paimon_table(fixture("schema_evo"), 32)
        .await
        .expect("schema_evo should open");
    let page = serde_json::to_value(
        session
            .current_account_page(page_request(PaimonAccountPageKind::DataFileIdentities))
            .expect("schema-evolved identities should page"),
    )
    .expect("identity page serializes");
    let items = page["items"].as_array().expect("identity items");
    assert!(items.iter().any(|item| {
        item["writeSchemaId"] == "0"
            && item["statistics"]["status"] == "unavailable"
            && item["statistics"]["reason"] == "writeSchemaNotRetained"
    }));
    assert!(items.iter().any(|item| {
        item["writeSchemaId"] == "1" && item["statistics"]["status"] != "unavailable"
    }));
    for item in items {
        assert_eq!(item["membershipProvenance"]["kind"], "accountDerived");
        assert_eq!(item["fileMetadataProvenance"]["kind"], "decoderNative");
        assert_eq!(
            item["providerReadabilityProvenance"]["kind"],
            "providerDerived"
        );
        if item["statistics"]["status"] == "available" {
            assert_eq!(
                item["statistics"]["typedFieldCount"],
                item["statistics"]["typedFields"]
                    .as_array()
                    .expect("typed statistic fields")
                    .len()
            );
        }
    }
    let reference = items[0]["statistics"]["rawRetainedValueReference"]
        .as_str()
        .expect("statistics owns complete raw evidence");
    session
        .retained_value_window(reference, 0, 128)
        .expect("complete raw statistics evidence should page without source I/O");
}

#[tokio::test]
async fn partitioned_layout_keeps_raw_authority_and_typed_values_separate() {
    let session = open_paimon_table(fixture("partitioned_buckets"), 12)
        .await
        .expect("partitioned_buckets should open");
    let root = serde_json::to_value(session.current_revision_root())
        .expect("Current Revision root should serialize");
    assert_eq!(root["layoutPopulations"]["partitionIdentities"], 2);
    assert_eq!(root["layoutPopulations"]["bucketCoordinates"], 4);
    assert_eq!(root["sections"]["layout"]["total"], 4);
    let partitions = serde_json::to_value(
        session
            .current_account_page(page_request(PaimonAccountPageKind::Partitions))
            .expect("partitions should page"),
    )
    .expect("partition page should serialize");
    assert_eq!(partitions["total"], 2);
    let mut values = partitions["items"]
        .as_array()
        .expect("partition items should be an array")
        .iter()
        .map(|item| {
            assert!(
                item["partitionReference"]
                    .as_str()
                    .is_some_and(|reference| reference.starts_with("paimon-partition-"))
            );
            assert!(item["rawBinaryRow"]["retainedValueReference"].is_string());
            assert_eq!(item["typedValues"]["status"], "available");
            assert_eq!(item["rawProvenance"]["kind"], "decoderNative");
            assert_eq!(item["typedProvenance"]["kind"], "accountDerived");
            assert_eq!(item["aggregateProvenance"]["kind"], "accountDerived");
            assert!(item["typedValues"]["values"][0]["fieldName"].is_string());
            assert!(item["typedValues"]["values"][0]["isNull"].is_boolean());
            item["typedValues"]["values"][0]["value"]
                .as_str()
                .expect("region should decode as one typed string")
                .to_owned()
        })
        .collect::<Vec<_>>();
    values.sort();
    assert_eq!(values, ["east", "west"]);

    let buckets = serde_json::to_value(
        session
            .current_account_page(page_request(PaimonAccountPageKind::BucketCoordinates))
            .expect("bucket coordinates should page"),
    )
    .expect("bucket page should serialize");
    assert_eq!(buckets["total"], 4);
    assert!(buckets["items"].as_array().is_some_and(|items| {
        items
            .iter()
            .all(|item| item["mode"] == "fixed" && item["fileWrittenTotalBuckets"] == 2)
    }));
    assert_eq!(
        buckets["items"]
            .as_array()
            .expect("bucket items")
            .iter()
            .map(|item| item["physicalRecords"]
                .as_str()
                .unwrap()
                .parse::<u64>()
                .unwrap())
            .sum::<u64>(),
        15,
        "layout counts physical manifest records, never 12 logical rows"
    );
}

struct ScratchTable(PathBuf);

static SCRATCH_SEQUENCE: AtomicU64 = AtomicU64::new(0);

impl ScratchTable {
    fn from_fixture(name: &str) -> Self {
        fn copy_tree(source: &std::path::Path, destination: &std::path::Path) {
            std::fs::create_dir_all(destination).expect("scratch directory should be created");
            for entry in std::fs::read_dir(source).expect("fixture should list") {
                let entry = entry.expect("fixture entry should resolve");
                let target = destination.join(entry.file_name());
                if entry.file_type().expect("file type").is_dir() {
                    copy_tree(&entry.path(), &target);
                } else {
                    std::fs::copy(entry.path(), target).expect("fixture file should copy");
                }
            }
        }
        let path = std::env::temp_dir().join(format!(
            "prisena-current-revision-{name}-{}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            SCRATCH_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        copy_tree(&fixture(name), &path);
        Self(path)
    }
}

impl Drop for ScratchTable {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn current_revision_retains_selected_index_entries_and_dv_declarations() {
    let dynamic = open_paimon_table(fixture("dynamic_pk"), 13)
        .await
        .expect("dynamic_pk should open");
    let indexes = serde_json::to_value(
        dynamic
            .current_account_page(page_request(PaimonAccountPageKind::IndexEntries))
            .expect("Index Account should page"),
    )
    .expect("Index page should serialize");
    assert_eq!(indexes["total"], 4);
    assert!(
        indexes["items"]
            .as_array()
            .is_some_and(|items| items.iter().all(|item| item["indexType"] == "HASH"
                && item["providerVisible"] == true
                && item["artifactReference"]
                    .as_str()
                    .is_some_and(|reference| reference.starts_with("paimon-artifact-"))
                && item["indexEntryReference"]
                    .as_str()
                    .is_some_and(|reference| reference.starts_with("paimon-index-entry-"))))
    );
    let index_items = indexes["items"].as_array().expect("Index items");
    let unique_artifacts = index_items
        .iter()
        .map(|item| item["artifactReference"].as_str().unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    let unique_files = index_items
        .iter()
        .map(|item| item["fileName"].as_str().unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(unique_artifacts.len(), unique_files.len());
    assert_eq!(
        dynamic.retained_resource_vector().artifact_references,
        unique_artifacts.len() as u64
    );
    let dynamic_reference = indexes["items"][0]["artifactReference"]
        .as_str()
        .expect("witnessed HASH subject owns one Artifact Reference");
    assert_eq!(
        dynamic
            .artifact_capability_family(dynamic_reference)
            .expect("same-Session Artifact Reference resolves without I/O"),
        prisena_paimon::PaimonArtifactFamily::DynamicHash
    );
    let peer = open_paimon_table(fixture("dynamic_pk"), 130)
        .await
        .expect("peer Session opens equal evidence under a fresh namespace");
    assert!(
        peer.artifact_capability_family(dynamic_reference).is_err(),
        "equal evidence in another Session cannot resolve the original opaque reference"
    );

    let changelog = open_paimon_table(fixture("pk_changelog"), 25)
        .await
        .expect("pk_changelog should open");
    let changelog_page = serde_json::to_value(
        changelog
            .current_account_page(page_request(PaimonAccountPageKind::ChangelogEntries))
            .expect("Changelog Account should page"),
    )
    .expect("Changelog page serializes");
    assert_eq!(changelog_page["total"], 1);
    assert!(
        changelog_page["items"][0]["artifactReference"].is_null(),
        "Phase 1 must not mint a physical Artifact Reference without one witnessed subject binding"
    );
    assert_eq!(changelog.retained_resource_vector().artifact_references, 0);

    let head = open_paimon_table(fixture("pk_dv"), 14)
        .await
        .expect("pk_dv head should open");
    let head_dv = serde_json::to_value(
        head.current_account_page(page_request(PaimonAccountPageKind::DeletionVectors))
            .expect("empty head DV declarations should page"),
    )
    .expect("head DV page should serialize");
    assert_eq!(head_dv["total"], 0, "empty declaration is real empty state");

    let historical = ScratchTable::from_fixture("pk_dv");
    for snapshot_id in 6..=8 {
        std::fs::remove_file(
            historical
                .0
                .join(format!("snapshot/snapshot-{snapshot_id}")),
        )
        .expect("later scratch Snapshot should be removed");
    }
    std::fs::write(historical.0.join("snapshot/LATEST"), "5")
        .expect("scratch table should select Snapshot 5");
    let snapshot_five = open_paimon_table(historical.0.clone(), 15)
        .await
        .expect("Snapshot 5 should open from the scratch table");
    let declarations = serde_json::to_value(
        snapshot_five
            .current_account_page(page_request(PaimonAccountPageKind::DeletionVectors))
            .expect("DV declarations should page"),
    )
    .expect("DV page should serialize");
    assert_eq!(declarations["total"], 1);
    let declaration = &declarations["items"][0];
    assert_eq!(declaration["offset"], "1");
    assert_eq!(declaration["length"], "22");
    assert_eq!(declaration["cardinality"], "1");
    assert!(
        declaration["deletionVectorDeclarationReference"]
            .as_str()
            .is_some_and(|reference| reference.starts_with("paimon-deletion-vector-"))
    );
    assert!(declaration["dataFileIdentityReference"].is_string());
    assert!(
        declaration["artifactReference"]
            .as_str()
            .is_some_and(|reference| reference.starts_with("paimon-artifact-"))
    );
}

#[tokio::test]
async fn showcase_snapshot_five_exposes_one_non_empty_deletion_vector() {
    let session = open_paimon_table(fixture("showcase_pk_dv"), 141)
        .await
        .expect("the tracked showcase DV table should open");
    let root = serde_json::to_value(session.current_revision_root())
        .expect("showcase Current Revision root should serialize");
    assert_eq!(root["targetRevision"]["snapshotId"], "5");

    let declarations = serde_json::to_value(
        session
            .current_account_page(page_request(PaimonAccountPageKind::DeletionVectors))
            .expect("showcase DV declarations should page"),
    )
    .expect("showcase DV page should serialize");
    assert_eq!(declarations["total"], 1);
    assert_eq!(declarations["items"][0]["offset"], "1");
    assert_eq!(declarations["items"][0]["length"], "22");
    assert_eq!(declarations["items"][0]["cardinality"], "1");
    assert!(declarations["items"][0]["dataFileIdentityReference"].is_string());
}

fn file_references(session: &prisena_paimon::PaimonSession) -> Vec<String> {
    let page = serde_json::to_value(
        session
            .current_account_page(page_request(PaimonAccountPageKind::DataFileIdentities))
            .expect("data identities should page"),
    )
    .expect("identity page should serialize");
    page["items"]
        .as_array()
        .expect("identity items")
        .iter()
        .filter_map(|item| item["fileReference"].as_str().map(str::to_owned))
        .collect()
}

async fn fixture_operator(name: &str) -> opendal::Operator {
    async fn seed(
        operator: &opendal::Operator,
        root: &std::path::Path,
        directory: &std::path::Path,
    ) {
        let mut pending = vec![directory.to_path_buf()];
        while let Some(directory) = pending.pop() {
            for entry in std::fs::read_dir(&directory).expect("fixture directory should list") {
                let entry = entry.expect("fixture entry should resolve");
                if entry.file_type().expect("fixture type").is_dir() {
                    pending.push(entry.path());
                } else {
                    let relative = entry
                        .path()
                        .strip_prefix(root)
                        .expect("fixture stays under root")
                        .to_string_lossy()
                        .replace('\\', "/");
                    operator
                        .write(
                            &relative,
                            std::fs::read(entry.path()).expect("fixture object should read"),
                        )
                        .await
                        .expect("fixture object should seed");
                }
            }
        }
    }
    let operator = opendal::Operator::new(opendal::services::Memory::default())
        .expect("memory operator should build");
    let root = fixture(name);
    seed(&operator, &root, &root).await;
    operator
}

#[tokio::test]
async fn partitioned_parquet_identities_receive_validated_file_references_locally_and_remotely() {
    let local = open_paimon_table(fixture("partitioned_buckets"), 16)
        .await
        .expect("local partitioned table should open");
    let local_references = file_references(&local);
    assert_eq!(local_references.len(), 7);
    for reference in &local_references {
        assert!(reference.starts_with("paimon-file-"));
        let subject = local
            .parquet_subject(reference)
            .expect("validated partitioned File Reference should resolve");
        assert!(subject.structure_counts().row_groups > 0);
    }
    let local_overview = serde_json::to_value(local.overview()).expect("overview serializes");
    assert!(
        local_overview["warnings"]
            .as_array()
            .is_some_and(|warnings| warnings.iter().all(|warning| !warning
                .as_str()
                .unwrap_or_default()
                .contains("No data file")))
    );

    let operator = fixture_operator("partitioned_buckets").await;
    let remote = open_remote_paimon_table_with_policy(
        operator,
        "partitioned_buckets".to_owned(),
        "s3://warehouse/tables/partitioned_buckets".to_owned(),
        17,
        &prisena_model::OpenBudgetPolicy::default(),
    )
    .await
    .expect("remote partitioned table should open");
    let remote_references = file_references(&remote);
    assert_eq!(remote_references.len(), 7);
    for reference in &remote_references {
        assert!(remote.parquet_subject(reference).is_ok());
    }
    let remote_overview = serde_json::to_value(remote.overview()).expect("overview serializes");
    assert!(
        remote_overview["warnings"]
            .as_array()
            .is_some_and(|warnings| warnings.iter().all(|warning| !warning
                .as_str()
                .unwrap_or_default()
                .contains("No active data file")))
    );
}

#[tokio::test]
async fn current_revision_optional_limits_publish_terminal_whole_sections_without_reference_leaks()
{
    let count_baseline = open_paimon_table(fixture("pk_dv"), 27)
        .await
        .expect("count baseline should open");
    let identity_count = count_baseline
        .retained_resource_vector()
        .data_file_identity_references;
    assert!(identity_count > 1);
    let mut exact_count_policy = prisena_model::OpenBudgetPolicy::default();
    exact_count_policy
        .paimon
        .current_revision
        .data_file_identity_references = identity_count;
    let exact_count =
        prisena_paimon::open_paimon_table_with_policy(fixture("pk_dv"), 28, &exact_count_policy)
            .await
            .expect("the exact identity limit should remain available");
    assert_eq!(
        serde_json::to_value(exact_count.current_revision_root()).unwrap()["sections"]["activeFiles"]
            ["status"],
        "available"
    );
    let mut count_policy = prisena_model::OpenBudgetPolicy::default();
    count_policy
        .paimon
        .current_revision
        .data_file_identity_references = identity_count - 1;
    let count_limited =
        prisena_paimon::open_paimon_table_with_policy(fixture("pk_dv"), 18, &count_policy)
            .await
            .expect("an optional Current Revision count limit must not reject Open");
    assert!(count_limited.queryable().is_ok());
    let root = serde_json::to_value(count_limited.current_revision_root())
        .expect("limited root serializes");
    assert_eq!(root["sections"]["activeFiles"]["status"], "available");
    assert_eq!(
        root["sections"]["layout"]["capacity"]["axis"],
        "dataFileIdentityReferences"
    );
    assert_eq!(root["sections"]["layout"]["capacity"]["unit"], "items");
    assert!(root["layoutPopulations"]["partitionIdentities"].is_null());
    assert!(root["layoutPopulations"]["bucketCoordinates"].is_null());
    let identities = serde_json::to_value(
        count_limited
            .current_account_page(page_request(PaimonAccountPageKind::DataFileIdentities))
            .expect("terminal identity section should project"),
    )
    .expect("terminal identity page serializes");
    assert_eq!(identities["status"], "notRetained");
    assert_eq!(identities["coverage"]["status"], "notRetained");
    assert_eq!(identities["items"].as_array().map(Vec::len), Some(0));
    let manifest_entries = serde_json::to_value(
        count_limited
            .current_account_page(page_request(PaimonAccountPageKind::ManifestEntries))
            .expect("peer retained entries should still project"),
    )
    .expect("entry page serializes");
    assert!(
        !manifest_entries
            .to_string()
            .contains("paimon-data-file-identity-")
    );

    let ordinary = open_paimon_table(fixture("append_only"), 21)
        .await
        .expect("ordinary accounting fixture should open");
    let observed_bytes = ordinary
        .retained_resource_vector()
        .current_revision_retained_bytes;
    assert!(observed_bytes > 1);
    let mut exact_byte_policy = prisena_model::OpenBudgetPolicy::default();
    exact_byte_policy
        .paimon
        .current_revision
        .incremental_retained_bytes = observed_bytes;
    let exact_bytes = prisena_paimon::open_paimon_table_with_policy(
        fixture("append_only"),
        29,
        &exact_byte_policy,
    )
    .await
    .expect("the exact Current Revision byte limit should remain available");
    assert_eq!(
        serde_json::to_value(
            exact_bytes
                .current_account_page(page_request(PaimonAccountPageKind::ManifestOccurrences))
                .unwrap(),
        )
        .unwrap()["status"],
        "available"
    );

    let mut byte_policy = prisena_model::OpenBudgetPolicy::default();
    byte_policy
        .paimon
        .current_revision
        .incremental_retained_bytes = observed_bytes - 1;
    let byte_limited =
        prisena_paimon::open_paimon_table_with_policy(fixture("append_only"), 19, &byte_policy)
            .await
            .expect("an optional Current Revision byte limit must retain the required Session");
    assert!(byte_limited.queryable().is_ok());
    let page = serde_json::to_value(
        byte_limited
            .current_account_page(page_request(PaimonAccountPageKind::ManifestOccurrences))
            .expect("terminal Manifest Account should project"),
    )
    .expect("terminal page serializes");
    assert_eq!(page["status"], "available");
    assert!(
        page["items"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    let vector = serde_json::to_value(byte_limited.retained_resource_vector())
        .expect("Paimon resource vector serializes");
    assert!(
        vector["currentRevisionRetainedBytes"].as_u64().unwrap()
            <= byte_policy
                .paimon
                .current_revision
                .incremental_retained_bytes
    );
    assert_eq!(
        serde_json::to_value(byte_limited.current_revision_root()).unwrap()["sections"]["manifestLedger"]
            ["status"],
        "available"
    );

    let breakdown = ordinary.current_revision_retained_breakdown();
    let resources = ordinary.retained_resource_vector();
    assert_eq!(
        breakdown.total_arena_bytes,
        breakdown
            .required_native_bytes
            .checked_add(breakdown.current_revision_incremental_bytes)
            .and_then(|value| value.checked_add(breakdown.retained_large_value_bytes))
            .expect("accounting categories should add without overflow")
    );
    assert_eq!(
        resources.current_revision_retained_bytes,
        breakdown.current_revision_incremental_bytes
    );
    assert!(breakdown.required_native_bytes > 0);
    assert!(breakdown.retained_large_value_bytes > 0);
    assert!(breakdown.current_revision_incremental_bytes > 0);
    let limited_breakdown = byte_limited.current_revision_retained_breakdown();
    assert!(
        limited_breakdown.current_revision_incremental_bytes
            <= byte_policy
                .paimon
                .current_revision
                .incremental_retained_bytes
    );
    assert!(limited_breakdown.retained_large_value_bytes > 0);

    let artifact_baseline = open_paimon_table(fixture("dynamic_pk"), 30)
        .await
        .expect("artifact-reference baseline should open");
    let artifact_count = artifact_baseline
        .retained_resource_vector()
        .artifact_references;
    assert!(artifact_count > 0);
    let mut exact_artifact_policy = prisena_model::OpenBudgetPolicy::default();
    exact_artifact_policy
        .paimon
        .current_revision
        .artifact_references = artifact_count;
    let exact_artifacts = prisena_paimon::open_paimon_table_with_policy(
        fixture("dynamic_pk"),
        31,
        &exact_artifact_policy,
    )
    .await
    .expect("the exact Artifact Reference limit should remain available");
    assert_eq!(
        exact_artifacts
            .retained_resource_vector()
            .artifact_references,
        artifact_count
    );
    assert_eq!(
        serde_json::to_value(exact_artifacts.current_revision_root()).unwrap()["sections"]["indexes"]
            ["status"],
        "available"
    );
    let exact_artifact_page = serde_json::to_value(
        exact_artifacts
            .current_account_page(page_request(PaimonAccountPageKind::IndexEntries))
            .unwrap(),
    )
    .unwrap();
    assert!(
        exact_artifact_page["items"]
            .as_array()
            .is_some_and(|items| {
                items
                    .iter()
                    .all(|item| item["artifactReference"].is_string())
            })
    );

    let mut artifact_policy = prisena_model::OpenBudgetPolicy::default();
    artifact_policy.paimon.current_revision.artifact_references = artifact_count - 1;
    let artifact_limited =
        prisena_paimon::open_paimon_table_with_policy(fixture("dynamic_pk"), 32, &artifact_policy)
            .await
            .expect("artifact capability-reference pressure must not reject Open");
    let artifact_root = serde_json::to_value(artifact_limited.current_revision_root()).unwrap();
    assert_eq!(
        artifact_root["sections"]["indexes"]["status"],
        "notRetained"
    );
    assert_eq!(
        artifact_root["sections"]["indexes"]["capacity"]["axis"],
        "artifactReferences"
    );
    assert_eq!(
        artifact_root["sections"]["indexes"]["capacity"]["attempted"],
        artifact_count
    );
    assert_eq!(
        artifact_root["sections"]["indexes"]["capacity"]["limit"],
        artifact_count - 1
    );
    assert_eq!(
        artifact_root["sections"]["deletionVectors"]["status"],
        "notRetained"
    );
    assert_eq!(
        artifact_root["sections"]["deletionVectors"]["capacity"]["axis"],
        "artifactReferences"
    );
    let artifact_page = serde_json::to_value(
        artifact_limited
            .current_account_page(page_request(PaimonAccountPageKind::IndexEntries))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(artifact_page["status"], "notRetained");
    assert_eq!(artifact_page["items"].as_array().map(Vec::len), Some(0));
    assert!(!artifact_page.to_string().contains("paimon-artifact-"));
    let deletion_vector_page = serde_json::to_value(
        artifact_limited
            .current_account_page(page_request(PaimonAccountPageKind::DeletionVectors))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(deletion_vector_page["status"], "notRetained");
    assert_eq!(
        deletion_vector_page["items"].as_array().map(Vec::len),
        Some(0)
    );
    assert_eq!(
        artifact_limited
            .retained_resource_vector()
            .artifact_references,
        0
    );
}

#[tokio::test]
async fn publication_audit_is_fallibly_remeasured_from_the_retained_session() {
    let scratch = ScratchTable::from_fixture("append_only");
    let session = open_paimon_table(scratch.0.clone(), 33)
        .await
        .expect("remeasurement fixture should open");

    let first = session
        .remeasure_retained_audit()
        .expect("the retained Session should remeasure without source I/O");
    assert_eq!(first.retained_bytes, session.retained_bytes());
    assert_eq!(first.paimon_resources, session.retained_resource_vector());
    assert_eq!(
        first.current_revision_breakdown,
        session.current_revision_retained_breakdown()
    );
    assert_eq!(
        first
            .current_revision_breakdown
            .current_revision_incremental_bytes,
        first.paimon_resources.current_revision_retained_bytes
    );

    std::fs::remove_dir_all(&scratch.0).expect("the source should be removable after Open");
    let second = session
        .remeasure_retained_audit()
        .expect("publication remeasurement must consume only retained owners");
    assert_eq!(second, first);
}

#[tokio::test]
async fn current_revision_pages_survive_complete_source_removal_without_io() {
    let scratch = ScratchTable::from_fixture("append_only");
    let session = open_paimon_table(scratch.0.clone(), 20)
        .await
        .expect("scratch table should open");
    std::fs::remove_dir_all(&scratch.0).expect("scratch source should be removable after Open");

    let root = serde_json::to_value(session.current_revision_root())
        .expect("retained root should project after source removal");
    assert_eq!(root["targetRevision"]["snapshotId"], "2");
    session
        .retained_value_window(
            root["targetRevision"]["schemaValue"]["retainedValueReference"]
                .as_str()
                .expect("Schema retained reference"),
            0,
            128,
        )
        .expect("Schema raw window must remain zero-I/O after source removal");
    for kind in [
        PaimonAccountPageKind::ManifestOccurrences,
        PaimonAccountPageKind::ManifestArtifacts,
        PaimonAccountPageKind::ManifestEntries,
        PaimonAccountPageKind::DataFileIdentities,
        PaimonAccountPageKind::Partitions,
        PaimonAccountPageKind::BucketCoordinates,
        PaimonAccountPageKind::ChangelogEntries,
        PaimonAccountPageKind::IndexEntries,
        PaimonAccountPageKind::DeletionVectors,
    ] {
        session
            .current_account_page(page_request(kind))
            .unwrap_or_else(|error| {
                panic!("retained {kind:?} page should not read source: {error}")
            });
    }
}
