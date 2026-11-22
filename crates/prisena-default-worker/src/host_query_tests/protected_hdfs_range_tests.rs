use std::net::SocketAddr;

use prisena_core::hdfs_checks::{HdfsAuthenticationMethod, HdfsDataCipher, HdfsLinkProtection};
use prisena_hdfs_auth::NativeHdfsCredential;
use prisena_hdfs_contract::{HdfsAuthenticationV2, HdfsConnectionConfigV2};
use prisena_storage_access::hdfs::{HdfsKeytabSource, HdfsVaultKeytab};
use zeroize::Zeroizing;

use super::*;

struct FixtureKeytab {
    session: StorageSessionKey,
    configuration: HdfsConnectionConfigV2,
    payload: Zeroizing<Vec<u8>>,
}

impl HdfsKeytabSource for FixtureKeytab {
    fn read_keytab(
        &self,
        key: &StorageSessionKey,
        configuration: &HdfsConnectionConfigV2,
    ) -> Result<HdfsVaultKeytab, StorageFailure> {
        assert_eq!(key, &self.session);
        assert_eq!(configuration, &self.configuration);
        Ok(HdfsVaultKeytab {
            binding_id: key.credential_binding.clone(),
            payload: self.payload.clone(),
        })
    }
}

#[test]
#[ignore = "requires the managed secure Hadoop fixture and the built Parquet Worker"]
fn stock_protected_hdfs_through_confined_range_worker() {
    let _serial = super::super::spawned_worker::one_spawned_worker_at_a_time();
    let name_node: SocketAddr = std::env::var("PRISENA_TEST_NAMENODE_ADDRESS")
        .unwrap()
        .parse()
        .unwrap();
    let kdc: SocketAddr = std::env::var("PRISENA_TEST_KDC_ADDRESS")
        .unwrap()
        .parse()
        .unwrap();
    assert!(name_node.ip().is_loopback() && kdc.ip().is_loopback());
    let data_node_port: u16 = std::env::var("PRISENA_HDFS_FIXTURE_DN_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let oracle = std::env::var("PRISENA_HDFS_FIXTURE_PATH").unwrap();
    let mutable = std::env::var("PRISENA_HDFS_FIXTURE_MUTABLE_PATH").unwrap();
    let mode = std::env::var("PRISENA_TEST_DATANODE_MODE").unwrap();
    let settings: HdfsConnectionSettingsV2 = serde_json::from_value(json!({
        "schemaVersion": 2,
        "authentication": {
            "kind": "kerberos",
            "realm": "PRISENA.TEST",
            "clientPrincipal": "client@PRISENA.TEST",
            "kdcEndpoints": [{ "host": "127.0.0.1", "port": kdc.port() }]
        },
        "nameNodes": [{
            "endpoint": { "host": "127.0.0.1", "port": name_node.port() },
            "servicePrincipal": "hdfs/namenode.prisena.test@PRISENA.TEST"
        }],
        "minimumProtection": "followCluster",
        "dataNodeAddressMode": "hostname",
        "dataNodeAllowlist": [{ "host": "127.0.0.1", "port": data_node_port }]
    }))
    .unwrap();
    let configuration = settings.config().clone();
    let HdfsAuthenticationV2::Kerberos {
        client_principal, ..
    } = configuration.authentication()
    else {
        panic!("the fixture requires an explicit Kerberos client");
    };
    let directory = PathBuf::from(std::env::var_os("PRISENA_TEST_KDC_KEYTABS").unwrap());
    let raw = Zeroizing::new(std::fs::read(directory.join("client.keytab")).unwrap());
    let payload = NativeHdfsCredential::new(client_principal, raw)
        .unwrap()
        .into_vault_payload()
        .unwrap();
    let keytab = Arc::new(FixtureKeytab {
        session: StorageSessionKey {
            connection_id: "stock-protected".into(),
            connection_revision: "stock-protected-1".into(),
            credential_binding: "fixture-binding".into(),
            trust_epoch: 0,
        },
        configuration,
        payload,
    });
    let select = |path: &str| {
        let keytab = keytab.clone();
        RemoteRangeSelection {
            session_key: keytab.session.clone(),
            resolve_session: Box::new(move |storage, key| {
                let backend =
                    HdfsBackend::for_kerberos(key.clone(), &keytab.configuration, keytab.clone())?;
                storage.session(key.clone(), || backend)
            }),
            locator: RemoteLocator::relative(path.strip_prefix('/').unwrap().into()).unwrap(),
            picked_file: None,
            protocol: "hdfs".into(),
            source_name: path.rsplit('/').next().unwrap().into(),
            source_path: format!("hdfs://{name_node}{path}"),
        }
    };
    let hosted = HostedPlugin::spawn("parquet");
    let (local, local_open) = hosted
        .open_file("parquet.open.v1", &demo_fixture(), b"{}")
        .unwrap();
    let (remote, remote_open) = open_range(&hosted, "protected-stock-open", select(&oracle), b"{}");
    let HostSessionSourceAccess::HdfsRange { protection } = remote.source_access else {
        panic!("expected the Host's actual HDFS protection");
    };
    let (link, cipher) = match mode.as_str() {
        "token-auth" => (HdfsLinkProtection::Authentication, None),
        "token-integrity" => (HdfsLinkProtection::Integrity, None),
        "token-privacy" | "key-3des" => {
            (HdfsLinkProtection::Privacy, Some(HdfsDataCipher::TripleDes))
        }
        "token-aes" | "key-aes" => (HdfsLinkProtection::Privacy, Some(HdfsDataCipher::AesCtr)),
        _ => panic!("unexpected fixture mode"),
    };
    assert_eq!(
        protection.authentication,
        HdfsAuthenticationMethod::Kerberos
    );
    assert_eq!(
        protection.service_principal.as_deref(),
        Some("hdfs/namenode.prisena.test@PRISENA.TEST")
    );
    assert_eq!(protection.data_node, Some(link));
    assert_eq!(protection.data_node_cipher, cipher);
    assert_eq!(
        open_comparable(serde_json::from_slice(&local_open).unwrap()),
        open_comparable(remote_open)
    );
    assert_paired_reads(&hosted, &local, &remote.session_handle);

    let (old, _) = open_range(&hosted, "protected-mutable", select(&mutable), b"{}");
    let row_groups = br#"{"offset":0,"limit":2}"#;
    let retained = hosted.project("parquet.row-groups.v1", &old.session_handle, row_groups);
    mutate_stock_fixture("kerberos-data", "rewrite");
    let preview = json!({ "request": { "scope": { "kind": "file" } }, "offset": 0, "limit": 5 });
    let failed = hosted
        .live_read("parquet.preview.v1", &old.session_handle, preview)
        .unwrap_err();
    assert_eq!(
        failed.failure.unwrap().code.as_deref(),
        Some("sourceChanged")
    );
    assert_eq!(
        hosted.project("parquet.row-groups.v1", &old.session_handle, row_groups),
        retained
    );
    println!("Verified confined HDFS Range Channel {mode}, paired results and replacement");
}
