use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use prisena_hdfs_auth::{NativeHdfsCredential, borrow_vault_keytab};
use prisena_hdfs_contract::Principal;
use prisena_storage_access::{LIST_DIRECTORY_ENVELOPE, ListRequest, RemoteLocator};

use crate::application_settings::{NativeSettings, SettingsStartup};
use crate::connection_registry::{apply_connection_mutation, prepare_hdfs_keytab_mutation};
use crate::hdfs_checks::HdfsAuthenticationMethod;
use crate::workspace_root::{
    HdfsKeytabSource, HdfsVaultKeytab, RemoteRootFileOpen, RemoteRootTransport,
};

use super::*;

const CLIENT: &str = "client@PRISENA.TEST";
const SERVICE: &str = "hdfs/namenode.prisena.test@PRISENA.TEST";

struct FixtureKeytab {
    key: StorageSessionKey,
    configuration: Arc<HdfsConnectionConfigV2>,
    client: Principal,
    item: HdfsVaultKeytab,
    reads: AtomicUsize,
}

impl HdfsKeytabSource for FixtureKeytab {
    fn read_keytab(
        &self,
        key: &StorageSessionKey,
        configuration: &HdfsConnectionConfigV2,
    ) -> Result<HdfsVaultKeytab, StorageFailure> {
        if key != &self.key || configuration != self.configuration.as_ref() {
            return Err(StorageFailure::Revoked);
        }
        self.reads.fetch_add(1, Ordering::Relaxed);
        Ok(HdfsVaultKeytab {
            binding_id: self.item.binding_id.clone(),
            payload: self.item.payload.clone(),
        })
    }
}

impl FixtureKeytab {
    fn examine_public_bytes(&self, bytes: &[u8]) {
        let keytab = borrow_vault_keytab(&self.client, &self.item.payload).unwrap();
        let json = std::str::from_utf8(bytes).unwrap();
        for key_material in keytab.keytab().windows(32) {
            assert!(
                !exposes_fixture_key(bytes, json, key_material),
                "fixture key material appeared in a public payload"
            );
        }
        assert!(
            !json.contains("client.keytab"),
            "fixture keytab path appeared in a public payload"
        );
    }
}

fn exposes_fixture_key(payload: &[u8], text: &str, key: &[u8]) -> bool {
    if payload.windows(key.len()).any(|window| window == key) || text.contains(&hex::encode(key)) {
        return true;
    }
    let numbers: Vec<_> = key.iter().map(u8::to_string).collect();
    text.contains(&numbers.join(",")) || text.contains(&numbers.join(", "))
}

#[test]
fn public_payload_guard_detects_decimal_fixture_key_arrays() {
    let key: Vec<u8> = (128..160).collect();
    let compact = serde_json::to_string(&key).unwrap();
    let spaced = format!("{key:?}");
    for leaked in [compact, spaced] {
        assert!(exposes_fixture_key(leaked.as_bytes(), &leaked, &key));
    }
    assert!(!exposes_fixture_key(
        b"{\"ticketEncryptionType\":20}",
        "{\"ticketEncryptionType\":20}",
        &key
    ));
}

fn endpoint(variable: &str) -> SocketAddr {
    let endpoint: SocketAddr = std::env::var(variable).unwrap().parse().unwrap();
    assert!(endpoint.ip().is_loopback());
    endpoint
}

fn verify_protection(
    outcome: HdfsCheckOutcome,
    source: &FixtureKeytab,
    expected: HdfsLinkProtection,
    enctype: u16,
) {
    source.examine_public_bytes(&serde_json::to_vec(&outcome).unwrap());
    let HdfsCheckOutcome::Verified { protection } = outcome else {
        panic!("expected a verified stock Kerberos check: {outcome:?}");
    };
    assert_eq!(
        protection.authentication,
        HdfsAuthenticationMethod::Kerberos
    );
    assert_eq!(protection.service_principal.as_deref(), Some(SERVICE));
    assert_eq!(protection.ticket_encryption_type, Some(enctype));
    assert_eq!(protection.name_node, expected);
    assert_eq!(protection.data_node, None);
    assert_eq!(protection.data_node_cipher, None);
}

#[tokio::test]
#[ignore = "requires the managed stock Kerberos NameNode and MIT KDC"]
async fn stock_fixture_kerberos_browser_checks_reuses_and_locks_the_bound_session() {
    let kdc = endpoint("PRISENA_TEST_KDC_ADDRESS");
    let node = endpoint("PRISENA_TEST_NAMENODE_ADDRESS");
    let keytabs = PathBuf::from(std::env::var_os("PRISENA_TEST_KDC_KEYTABS").unwrap());
    let expected = match std::env::var("PRISENA_TEST_NAMENODE_PROTECTION")
        .unwrap()
        .as_str()
    {
        "authentication" => HdfsLinkProtection::Authentication,
        "integrity" => HdfsLinkProtection::Integrity,
        "privacy" => HdfsLinkProtection::Privacy,
        other => panic!("unknown fixture protection {other}"),
    };
    let enctype = std::env::var("PRISENA_TEST_NAMENODE_TICKET_ENCTYPE")
        .unwrap()
        .parse()
        .unwrap();
    let directory = tempfile::tempdir().unwrap();
    let SettingsStartup::FirstRun(mut settings) = NativeSettings::open(directory.path()).unwrap()
    else {
        panic!("expected disposable Settings owner");
    };
    let plan = prepare_hdfs_keytab_mutation(&settings, serde_json::from_value(json!({
        "expectedDocumentRevision":0, "mutation":{"kind":"createHdfsConnection", "displayName":"Stock Kerberos fixture",
            "config":{"schemaVersion":2, "authentication":{"kind":"kerberos", "realm":"PRISENA.TEST", "clientPrincipal":CLIENT,
                "kdcEndpoints":[{"host":kdc.ip().to_string(),"port":kdc.port()}]},
                "nameNodes":[{"endpoint":{"host":node.ip().to_string(),"port":node.port()},"servicePrincipal":SERVICE}],
            }
        },
    })).unwrap()).unwrap();
    let client = plan.client().clone();
    let raw = std::fs::read(keytabs.join("client.keytab")).unwrap().into();
    let payload = NativeHdfsCredential::new(&client, raw)
        .unwrap()
        .into_vault_payload()
        .unwrap();
    let created = plan.commit(&mut settings).unwrap();
    let mounted = apply_connection_mutation(&mut settings, serde_json::from_value(json!({
        "expectedDocumentRevision":created.registry.document_revision, "mutation":{"kind":"createHdfsMountedRoot",
        "connectionId":created.connection_id,"displayName":"Browse fixture","root":{"absolutePath":"/browse"}},
    })).unwrap()).unwrap();
    let mount = HdfsWorkspaceMount::select(
        settings.snapshot(),
        &mounted.registry.mounted_roots[0].mount_id,
    )
    .unwrap();
    let source = Arc::new(FixtureKeytab {
        key: mount.connection.key.clone(),
        configuration: Arc::clone(&mount.connection.configuration),
        client,
        item: HdfsVaultKeytab {
            binding_id: mount.connection.key.credential_binding.clone(),
            payload,
        },
        reads: AtomicUsize::new(0),
    });
    for name in [
        "application-settings.json",
        "application-settings.backup.json",
    ] {
        source.examine_public_bytes(&std::fs::read(directory.path().join(name)).unwrap());
    }

    let mut fixture = BrowserFixture::open(mount.clone()).await;
    fixture
        .process
        .install_hdfs_keytab_source(source.clone())
        .unwrap();
    let summary = fixture.workbench.workspace().current().unwrap().unwrap();
    source.examine_public_bytes(&serde_json::to_vec(&summary).unwrap());
    let remote = summary.remote.unwrap();
    assert_eq!(remote.transport, RemoteRootTransport::HdfsKerberos);
    assert_eq!(remote.file_open, RemoteRootFileOpen::Direct);

    let checked = mount
        .connection
        .check_candidate(&fixture.process)
        .await
        .unwrap();
    assert_eq!(checked.reply().usage.sign_ins, 1);
    verify_protection(
        HdfsCheckOutcome::verified(checked.reply().value.clone()),
        &source,
        expected,
        enctype,
    );
    let connected = checked.promote().unwrap();
    verify_protection(
        mount.check_root(&fixture.process).await,
        &source,
        expected,
        enctype,
    );

    let observed_source = source.clone();
    let mut root = fixture.observe_with(json!({"kind":"root"}), move |event| {
        observed_source.examine_public_bytes(&serde_json::to_vec(event).unwrap());
    });
    completed(fixture.settle(&mut root).await);
    assert_eq!(root.entries.len(), 20);
    for ordinal in 1..=20 {
        let observed_source = source.clone();
        let mut child =
            fixture.observe_with(root.child(&format!("dir-{ordinal:02}")), move |event| {
                observed_source.examine_public_bytes(&serde_json::to_vec(event).unwrap());
            });
        completed(fixture.settle(&mut child).await);
        assert_eq!(child.entries.len(), 1);
        assert_eq!(child.entries[0].name.display, "nested");
        fixture.release(child);
    }
    assert_eq!(source.reads.load(Ordering::Relaxed), 1);

    let storage = fixture.process.storage_access().unwrap();
    let id = storage
        .begin_operation(connected, LIST_DIRECTORY_ENVELOPE, None)
        .unwrap();
    let scope = RequestScope {
        session: connected,
        operation: id,
    };
    let locator = RemoteLocator::relative(PathBuf::from("browse")).unwrap();
    let entry = storage
        .stat(StatRequest {
            scope,
            locator: locator.clone(),
            kind: StatKind::Entry,
        })
        .await
        .unwrap();
    assert_eq!(entry.usage.sign_ins, 0);
    fixture.process.set_storage_vault_locked(true).unwrap();
    let admitted = storage
        .list(ListRequest {
            scope,
            directory: locator,
            max_entries: 20,
            continuation: None,
        })
        .await
        .unwrap();
    assert_eq!(admitted.value.entries.len(), 20);
    assert_eq!(admitted.usage.sign_ins, 0);
    storage.finish_operation(id);
    assert!(matches!(
        mount.check_root(&fixture.process).await,
        HdfsCheckOutcome::Refused {
            reason: HdfsCheckFailure::CredentialUnavailable,
            ..
        }
    ));
    assert_eq!(source.reads.load(Ordering::Relaxed), 1);

    fixture.process.set_storage_vault_locked(false).unwrap();
    verify_protection(
        mount.check_root(&fixture.process).await,
        &source,
        expected,
        enctype,
    );
    assert_eq!(source.reads.load(Ordering::Relaxed), 2);
    fixture.release(root);
}
