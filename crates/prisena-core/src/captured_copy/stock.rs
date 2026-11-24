use std::os::unix::fs::{FileExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use prisena_storage_access::capture::{CopyRefusal, CopyWriter};
use prisena_storage_access::sftp::{
    HostKeyDecision, HostKeyPin, ObservedHostKey, SftpBindingSource, SftpCopyRequest, SftpEndpoint,
    SftpSecret,
};
use prisena_storage_access::{
    CAPTURE_COPY_ENVELOPE, LIST_DIRECTORY_ENVELOPE, ListRequest, RemoteLocator, RequestScope,
    StorageAccess, StorageFailure, StorageSessionHandle,
};
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;

use super::*;

struct Login {
    password: String,
    pin: Mutex<Option<HostKeyPin>>,
}

impl SftpBindingSource for Login {
    fn authorize_connect(&self, _key: &StorageSessionKey) -> Result<(), StorageFailure> {
        Ok(())
    }

    fn acquire(&self, _key: &StorageSessionKey) -> Result<SftpSecret, StorageFailure> {
        Ok(SftpSecret::Password(self.password.clone().into()))
    }

    fn observe_host_key(
        &self,
        _key: &StorageSessionKey,
        observed: ObservedHostKey,
        decision: HostKeyDecision,
    ) -> Result<(), StorageFailure> {
        if decision == HostKeyDecision::FirstContact {
            *self.pin.lock().unwrap() = Some(HostKeyPin::confirm(&observed));
        }
        Ok(())
    }
}

struct Fixture {
    storage: StorageAccess,
    service: CaptureService,
    endpoint: SftpEndpoint,
    login: Arc<Login>,
    _directory: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let port = std::env::var("SB_ADDR")
            .unwrap()
            .strip_prefix("127.0.0.1:")
            .unwrap()
            .parse()
            .unwrap();
        let secrets = PathBuf::from(std::env::var_os("SB_SECRETS").unwrap());
        let password = std::fs::read_to_string(secrets.join("password")).unwrap();
        let directory = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        let service = CaptureService {
            store: CaptureStore::open(&directory.path().canonicalize().unwrap()).unwrap(),
            quota: CaptureQuota::new(QuotaLimits::from_policy()),
            epoch_copies: Mutex::default(),
        };
        Self {
            storage: StorageAccess::new().unwrap(),
            service,
            endpoint: SftpEndpoint::new("127.0.0.1".into(), port, "browse".into()).unwrap(),
            login: Arc::new(Login {
                password: password.trim_end().into(),
                pin: Mutex::default(),
            }),
            _directory: directory,
        }
    }

    fn session(
        &self,
        connection: &str,
        pin: Option<HostKeyPin>,
    ) -> (StorageSessionKey, StorageSessionHandle) {
        let key = StorageSessionKey {
            connection_id: connection.into(),
            connection_revision: "fixture-revision".into(),
            credential_binding: "fixture-binding".into(),
            trust_epoch: u64::from(pin.is_some()),
        };
        let session = self
            .storage
            .sftp_session(key.clone(), self.endpoint.clone(), pin, self.login.clone())
            .unwrap();
        (key, session)
    }

    fn pinned(&self, connection: &str) -> (StorageSessionKey, StorageSessionHandle) {
        let pin = self
            .login
            .pin
            .lock()
            .unwrap()
            .clone()
            .expect("first contact observed a fixture key");
        self.session(connection, Some(pin))
    }

    fn request(
        &self,
        session: StorageSessionHandle,
        name: &str,
        destination: Arc<dyn CopyDestination>,
    ) -> SftpCopyRequest {
        let operation = self
            .storage
            .begin_operation(session, CAPTURE_COPY_ENVELOPE, None)
            .unwrap();
        SftpCopyRequest {
            scope: RequestScope { session, operation },
            locator: RemoteLocator::relative(PathBuf::from("data/capture").join(name)).unwrap(),
            destination,
        }
    }

    fn destination(&self, key: &StorageSessionKey) -> Arc<dyn CopyDestination> {
        self.service
            .destination(key, Arc::new(()), Arc::new(|_, _| {}))
            .unwrap()
    }
}

struct BeforeBody {
    delegate: Arc<dyn CopyDestination>,
    act: Box<dyn Fn() + Send + Sync>,
}

impl CopyDestination for BeforeBody {
    fn reserve(&self, bytes: u64) -> Result<Box<dyn CopyWriter>, CopyRefusal> {
        let writer = self.delegate.reserve(bytes)?;
        (self.act)();
        Ok(writer)
    }
}

#[tokio::test]
#[ignore = "requires the stock loopback OpenSSH harness"]
async fn stock_openssh_captures_and_fences_the_exact_file() {
    let fixture = Fixture::new();
    let storage = &fixture.storage;
    let (key, unpinned) = fixture.session("capture-first-contact", None);
    let request = fixture.request(unpinned, "demo.parquet", fixture.destination(&key));
    let operation = request.scope.operation;
    let refused = storage.copy_sftp(request).await.unwrap_err();
    assert_eq!(refused.reason, StorageFailure::TrustChanged);
    assert_eq!(refused.usage.sign_ins, 0);
    assert!(fixture.login.pin.lock().unwrap().is_none());
    storage.finish_operation(operation);

    let operation = storage
        .begin_operation(unpinned, LIST_DIRECTORY_ENVELOPE, None)
        .unwrap();
    let first = storage
        .list(ListRequest {
            scope: RequestScope {
                session: unpinned,
                operation,
            },
            directory: RemoteLocator::relative("data/capture".into()).unwrap(),
            max_entries: 10,
            continuation: None,
        })
        .await
        .unwrap_err();
    assert_eq!(first.reason, StorageFailure::TrustChanged);
    storage.finish_operation(operation);

    let (key, session) = fixture.pinned("capture-clean");
    for (name, expected) in [
        (
            "demo.parquet",
            include_bytes!("../../../../test-data/prisena-demo.parquet").to_vec(),
        ),
        ("large.bin", (0..251u8).collect::<Vec<_>>().repeat(6500)),
    ] {
        let request = fixture.request(session, name, fixture.destination(&key));
        let operation = request.scope.operation;
        let reply = storage.copy_sftp(request).await.unwrap();
        storage.finish_operation(operation);
        let file = reply.value.file;
        assert_eq!(file.size, expected.len() as u64);
        assert_eq!(reply.usage.sign_ins, 1);
        assert_eq!(reply.usage.source_bytes, file.size);
        assert!(
            prisena_format_plugin_host::captured_copy_descriptor_is_delivery_ready(
                &file.descriptor,
                file.size
            )
        );
        let mut captured = vec![0; expected.len()];
        file.descriptor.read_exact_at(&mut captured, 0).unwrap();
        assert_eq!(captured, expected);
        assert_eq!(file.sha256.as_slice(), Sha256::digest(expected).as_slice());
    }
    assert_eq!(fixture.service.quota.usage().live_bytes, 0);
    let request = fixture.request(session, "oversize.bin", fixture.destination(&key));
    let operation = request.scope.operation;
    let refused = storage.copy_sftp(request).await.unwrap_err();
    storage.finish_operation(operation);
    assert_eq!(refused.reason, StorageFailure::Copy(CopyRefusal::SizeLimit));
    assert_eq!(refused.usage.source_bytes, 0);

    let (key, session) = fixture.pinned("capture-changed");
    let container = std::env::var("SB_CONTAINER").unwrap();
    assert!(container.starts_with("prisena-sftp-spike"));
    let docker = std::env::var_os("SB_DOCKER").unwrap();
    let destination = Arc::new(BeforeBody {
        delegate: fixture.destination(&key),
        act: Box::new(move || {
            assert!(
                std::process::Command::new(&docker)
                    .args([
                        "exec",
                        "-u",
                        "browse",
                        &container,
                        "touch",
                        "-t",
                        "202601020304.05",
                        "/data/capture/changed.bin",
                    ])
                    .status()
                    .unwrap()
                    .success()
            );
        }),
    });
    let request = fixture.request(session, "changed.bin", destination);
    let operation = request.scope.operation;
    let failed = storage.copy_sftp(request).await.unwrap_err();
    storage.finish_operation(operation);
    assert_eq!(failed.reason, StorageFailure::SourceChanged);
    assert_eq!(fixture.service.quota.usage().live_bytes, 0);

    let (key, session) = fixture.pinned("capture-vault");
    let (started, admitted) = oneshot::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let started = Mutex::new(Some(started));
    let wait = Mutex::new(wait);
    let destination = Arc::new(BeforeBody {
        delegate: fixture.destination(&key),
        act: Box::new(move || {
            started.lock().unwrap().take().unwrap().send(()).unwrap();
            wait.lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
        }),
    });
    let request = fixture.request(session, "large.bin", destination);
    let operation = request.scope.operation;
    let call = storage.copy_sftp(request);
    tokio::pin!(call);
    tokio::select! {
        reached = admitted => reached.unwrap(),
        early = &mut call => panic!("copy did not reserve before body I/O: {early:?}"),
    }
    storage.set_vault_locked(true);
    assert_eq!(
        storage
            .begin_operation(session, CAPTURE_COPY_ENVELOPE, None)
            .unwrap_err()
            .reason,
        StorageFailure::CredentialUnavailable
    );
    release.send(()).unwrap();
    let copy = call.await.unwrap();
    assert_eq!(copy.value.file.size, 251 * 6500);
    storage.finish_operation(operation);
    drop(copy);
    storage.set_vault_locked(false);

    for revoke in [false, true] {
        let (key, session) = fixture.pinned(if revoke {
            "capture-revoked"
        } else {
            "capture-cancel"
        });
        let (started, admitted) = oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let started = Mutex::new(Some(started));
        let wait = Mutex::new(wait);
        let destination = Arc::new(BeforeBody {
            delegate: fixture.destination(&key),
            act: Box::new(move || {
                started.lock().unwrap().take().unwrap().send(()).unwrap();
                wait.lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap();
            }),
        });
        let request = fixture.request(session, "large.bin", destination);
        let operation = request.scope.operation;
        let call = storage.copy_sftp(request);
        tokio::pin!(call);
        tokio::select! {
            reached = admitted => reached.unwrap(),
            early = &mut call => panic!("copy did not reach its held writer: {early:?}"),
        }
        if revoke {
            storage.revoke_session_key(&key);
        } else {
            storage.cancel_operation(operation);
        }
        assert_eq!(fixture.service.quota.usage().captures, 1);
        release.send(()).unwrap();
        let result = call.await.unwrap_err();
        assert_eq!(
            result.reason,
            if revoke {
                StorageFailure::Revoked
            } else {
                StorageFailure::Canceled
            }
        );
        assert_eq!(result.usage.source_bytes, 0);
        assert_eq!(fixture.service.quota.usage().live_bytes, 0);
        assert_eq!(fixture.service.quota.usage().captures, 0);
    }
}
