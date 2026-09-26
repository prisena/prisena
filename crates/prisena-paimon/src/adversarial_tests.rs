//! Open-time containment regression suite over the tracked adversarial
//! fixtures (`test-data/paimon/adversarial_*`). Ported verbatim from the former
//! `tests/current_revision_account.rs` integration target: every adversarial
//! table must still open with safe terminal Current Revision evidence, withhold
//! Query, and never leak source locators or credentials.

use std::path::PathBuf;

use crate::{PaimonAccountPageKind, PaimonAccountPageRequest, open_paimon_table};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/paimon")
        .join(name)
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
