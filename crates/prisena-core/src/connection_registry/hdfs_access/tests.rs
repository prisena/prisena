//! T-N3 / B-HD5 / B-HD20 (unit part): defensive composition tests. Test doubles
//! and fictitious keys only; no socket, KDC, network proxy or real credential.
use super::*;
use crate::application_settings::{NativeSettings, SettingsStartup};
use krb5::checked::CheckedServiceCredential;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};
use zeroize::Zeroizing;
pub(super) mod peer;
mod reader_ownership;
mod review;
pub(crate) static TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Default)]
pub(super) struct Gate {
    open: AtomicBool,
    changed: Notify,
}
impl Gate {
    pub fn release(&self) {
        self.open.store(true, Ordering::Release);
        self.changed.notify_waiters();
    }
    pub async fn wait(&self) {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if self.open.load(Ordering::Acquire) {
                return;
            }
            changed.await;
        }
    }
}
pub(super) fn poll<F: Future>(future: Pin<&mut F>) -> Poll<F::Output> {
    future.poll(&mut Context::from_waker(Waker::noop()))
}
pub(super) struct Vault {
    pub gate: Gate,
    pub hold: AtomicBool,
    pub locked: AtomicBool,
    pub panic: AtomicBool,
    pub reads: AtomicUsize,
    pub late: AtomicUsize,
    pub wrong_client: AtomicBool,
}
impl Default for Vault {
    fn default() -> Self {
        Self {
            gate: Gate::default(),
            hold: AtomicBool::new(false),
            locked: AtomicBool::new(false),
            panic: AtomicBool::new(false),
            reads: AtomicUsize::new(0),
            late: AtomicUsize::new(0),
            wrong_client: AtomicBool::new(false),
        }
    }
}
pub(super) struct Fixture {
    _directory: tempfile::TempDir,
    pub authority: ConnectionAuthority,
    pub vault: Arc<Vault>,
    pub clock: Arc<Mutex<SystemTime>>,
}
impl Fixture {
    pub fn new() -> Self {
        Self::with_kdc_ports(&[18088, 18089])
    }
    pub(in crate::connection_registry::hdfs_access) fn with_kdc_ports(ports: &[u16]) -> Self {
        Self::with_nn_host(ports, "127.0.0.1")
    }
    pub(in crate::connection_registry::hdfs_access) fn with_nn_host(
        ports: &[u16],
        nn_host: &str,
    ) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let generation = NEXT.fetch_add(1, Ordering::SeqCst);
        let directory = tempfile::TempDir::new().unwrap();
        let connections = ["alice", "bob"].map(|client| serde_json::json!({
            "connectionId":client,"connectionRevision":format!("revision.{client}"),"displayName":client,"presentationOrder":0,
            "access":{"protocol":"hdfs","config":{
                "schemaVersion":1,"realm":"PRISENA.TEST","clientPrincipal":format!("{client}@PRISENA.TEST"),
                "kdcEndpoints":ports.iter().map(|port| serde_json::json!({"host":"127.0.0.1","port":port})).collect::<Vec<_>>(),
                "nameNode":{"endpoint":{"host":nn_host,"port":18020},"servicePrincipal":"nn/fixture.test@PRISENA.TEST"},
                "dataNodeMappings":[{"advertisedEndpoint":{"host":"127.0.0.1","port":19866},"connectEndpoint":{"host":"127.0.0.1","port":19868},"servicePrincipal":"dn/fixture.test@PRISENA.TEST"}],
                "protection":"aes256Sha2GssapiPrivacyV1"
            }},
            "credentialBinding":{"bindingId":format!("binding.{generation}.{client}"),"source":{"kind":"vaultStatic"}}
        }));
        let document = serde_json::json!({"format":"prisena.application-settings","schemaVersion":6,"documentRevision":0,"connections":connections,"mountedRoots":[],"connectionDeletionTombstones":[],"credentialCleanupTombstones":[]});
        std::fs::write(
            directory.path().join("application-settings.json"),
            serde_json::to_vec(&document).unwrap(),
        )
        .unwrap();
        let settings = match NativeSettings::open(directory.path()).unwrap() {
            SettingsStartup::Ready(settings) => settings,
            _ => panic!("test settings must be ready"),
        };
        let vault = Arc::new(Vault::default());
        let reader = Arc::clone(&vault);
        let store = NativeCredentialStore::new(
            |_, _| async { Ok(()) },
            |_| async { Err(NativeCredentialStoreError::Unavailable) },
            |_| async { Ok(()) },
        )
        .with_hdfs_read(move |hold| {
            let reader = Arc::clone(&reader);
            async move {
                reader.reads.fetch_add(1, Ordering::SeqCst);
                if reader.hold.load(Ordering::Acquire) {
                    reader.gate.wait().await;
                }
                if !hold.may_read() {
                    reader.late.fetch_add(1, Ordering::SeqCst);
                }
                assert!(
                    !reader.panic.load(Ordering::Acquire),
                    "fictitious vault failure"
                );
                let result = if reader.locked.load(Ordering::Acquire) {
                    Err(NativeCredentialStoreError::Locked)
                } else {
                    let client = if reader.wrong_client.load(Ordering::Acquire) {
                        "wrong-client"
                    } else if hold.binding_id().ends_with(".alice") {
                        "alice"
                    } else {
                        "bob"
                    };
                    Ok(peer::payload(client))
                };
                Ok(hold.complete(result))
            }
        });
        let clock = Arc::new(Mutex::new(UNIX_EPOCH + Duration::from_secs(peer::NOW)));
        let mut authority = ConnectionAuthority::new_with_native_credential_store(settings, store);
        let now = Arc::clone(&clock);
        authority.credential_now = Arc::new(move || *now.lock().unwrap());
        Self {
            _directory: directory,
            authority,
            vault,
            clock,
        }
    }
    pub fn operation(&mut self, client: &str) -> HdfsCheckOperation {
        self.authority
            .begin_hdfs_check(client, &format!("revision.{client}"))
            .unwrap()
    }
}
pub(super) struct TestNameNode {
    pub gate: Gate,
    pub hold: bool,
    pub calls: AtomicUsize,
    pub wrong_endpoint: bool,
    pub panic: bool,
}
impl Default for TestNameNode {
    fn default() -> Self {
        Self {
            gate: Gate::default(),
            hold: false,
            calls: AtomicUsize::new(0),
            wrong_endpoint: false,
            panic: false,
        }
    }
}
impl namenode::NameNodeCheck for TestNameNode {
    async fn check(
        &self,
        binding: prisena_hdfs_nn::NameNodeBinding<'_>,
        credential: &CheckedServiceCredential,
        control: &AuthorityControl,
        _: &ledger::NnFunding,
    ) -> prisena_hdfs_nn::Result<(prisena_hdfs_nn::CheckProof, prisena_hdfs_nn::CloseReport)> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        assert!(!self.panic, "fictitious NN adapter failure");
        if self.hold {
            self.gate.wait().await;
        }
        control.checkpoint()?;
        credential
            .validate_at(control.checkpoint()?)
            .map_err(|_| NnFailure::Expired)?;
        if self.wrong_endpoint || binding.numeric.port() != 18020 {
            return Err(NnFailure::InvalidBinding);
        }
        assert_eq!(credential.service().components, ["nn", "fixture.test"]);
        let progress = prisena_hdfs_nn::Progress::default();
        Ok((
            prisena_hdfs_nn::CheckProof {
                requested_flags: 0x3e,
                message_key_enctype: 20,
                expected_encryption_key_bytes: 32,
                acceptor_subkey: false,
                auth_conf_selected: true,
                progress,
            },
            prisena_hdfs_nn::CloseReport {
                stream_owner_released: true,
                shutdown_requested_successfully: true,
                progress,
            },
        ))
    }
}
/// All disposable owners, tasks and payments return to the measured original
/// account-control baseline. Retaining the observing account is intentional.
pub(super) fn assert_retired(account: &ledger::OperationAccount) {
    let reference = ledger::HdfsAggregate::global()
        .begin_host_operation(Instant::now() + Duration::from_secs(10))
        .unwrap();
    assert_eq!(account.snapshot().live, reference.snapshot().live);
    assert!(!account.snapshot().accounting_fault);
    assert!(!ledger::HdfsAggregate::global().snapshot().accounting_fault);
}

#[test]
fn refuses_invalid_host_acquisition_authority_and_drains_every_stage() {
    let host_runtime = supervisor::process::HdfsHostRuntime::new().unwrap();
    host_runtime
        .block_on(async {
            let _serial = TEST_LOCK.lock().await;
            // Positive two-identity composition proves each AS-REQ carries only its own
            // explicit cname and the service set/NN configuration never crosses owners.
            {
                let mut fixture = Fixture::new();
                let mut alice = fixture.operation("alice");
                let mut bob = fixture.operation("bob");
                let accounts = [alice.account(), bob.account()];
                let alice_peer = peer::Peer::new("alice");
                let bob_peer = peer::Peer::new("bob");
                let nn = TestNameNode::default();
                let (a, b) = tokio::join!(
                    alice.run_with(&alice_peer, &nn),
                    bob.run_with(&bob_peer, &nn)
                );
                assert_eq!(a.as_ref().unwrap().identity.connection_id, "alice");
                assert_eq!(b.as_ref().unwrap().identity.connection_id, "bob");
                assert_eq!(alice_peer.calls.load(Ordering::SeqCst), 2);
                assert_eq!(bob_peer.calls.load(Ordering::SeqCst), 2);
                assert!(!a.as_ref().unwrap().proof.acceptor_subkey);
                drop((a, b));
                assert!(alice.drain().await.vault_owner_retired);
                assert!(bob.drain().await.vault_owner_retired);
                drop((alice, bob));
                for account in &accounts {
                    assert_retired(account);
                }
            }
            // Every AS/TGS failure is fixed, redacted and final for this acquisition.
            for (case, at, class) in [
                (peer::Case::Error(24), 1, HdfsFailureClass::Authentication),
                (peer::Case::Error(6), 1, HdfsFailureClass::Authentication),
                (peer::Case::Error(18), 1, HdfsFailureClass::Authentication),
                (peer::Case::Error(23), 1, HdfsFailureClass::Authentication),
                (peer::Case::WrongKey, 1, HdfsFailureClass::Authentication),
                (
                    peer::Case::Error(37),
                    1,
                    HdfsFailureClass::EnvironmentPolicy,
                ),
                (
                    peer::Case::Error(14),
                    1,
                    HdfsFailureClass::EnvironmentPolicy,
                ),
                (
                    peer::Case::EmptyEnctypes,
                    1,
                    HdfsFailureClass::EnvironmentPolicy,
                ),
                (peer::Case::Enctype, 1, HdfsFailureClass::EnvironmentPolicy),
                (
                    peer::Case::ForeignError("client"),
                    1,
                    HdfsFailureClass::Protection,
                ),
                (
                    peer::Case::ForeignError("realm"),
                    1,
                    HdfsFailureClass::Protection,
                ),
                (
                    peer::Case::ForeignError("service"),
                    1,
                    HdfsFailureClass::Protection,
                ),
                (peer::Case::Error(24), 2, HdfsFailureClass::Authentication),
                (peer::Case::Client, 1, HdfsFailureClass::Protection),
                (peer::Case::Realm, 1, HdfsFailureClass::Protection),
                (peer::Case::Service, 2, HdfsFailureClass::Protection),
                (peer::Case::Expired, 2, HdfsFailureClass::Protection),
            ] {
                let mut fixture = Fixture::new();
                let mut operation = fixture.operation("alice");
                let account = operation.account();
                let mut io = peer::Peer::new("alice");
                io.case = case;
                io.case_at = at;
                let nn = TestNameNode::default();
                let failure = operation.run_with(&io, &nn).await.err().unwrap();
                assert_eq!(failure.class(), class, "{failure:?}");
                assert_eq!(io.calls.load(Ordering::SeqCst), at);
                assert_eq!(nn.calls.load(Ordering::SeqCst), 0);
                let text = format!("{failure:?} {failure}");
                assert!(!text.contains(peer::PRIVATE_TEXT));
                assert!(!text.contains(&hex::encode(peer::KEY)));
                let snapshot = fixture
                    .authority
                    .hdfs_kdc_budget(
                        "alice",
                        "revision.alice",
                        HdfsAcquisitionKind::ForegroundDirect,
                    )
                    .unwrap();
                assert_eq!(
                    snapshot.auth_paused,
                    class == HdfsFailureClass::Authentication
                );
                assert_eq!(
                    snapshot.automatic_paused,
                    class == HdfsFailureClass::EnvironmentPolicy
                );
                operation.drain().await;
                drop(operation);
                assert_retired(&account);
            }
            // Cancellation after a matched authentication refusal suppresses the
            // result but cannot erase AuthPaused for that same original Binding.
            {
                use krb5::host::{ExchangeAllowance, HostIo, HostResult};
                struct CancelAfterReply<'a> {
                    io: &'a peer::Peer,
                    cancel: &'a HdfsCancelHandle,
                }
                impl dispatch::TrackedIo for CancelAfterReply<'_> {
                    fn dispatch(&self) -> &dispatch::DispatchState {
                        dispatch::TrackedIo::dispatch(self.io)
                    }
                }
                impl HostIo for CancelAfterReply<'_> {
                    type Reply = Vec<u8>;
                    fn checkpoint(&self) -> HostResult<CheckedTime> {
                        self.io.checkpoint()
                    }
                    async fn exchange(
                        &self,
                        request: &[u8],
                        allowance: ExchangeAllowance,
                    ) -> HostResult<Vec<u8>> {
                        let reply = self.io.exchange(request, allowance).await?;
                        self.cancel.cancel();
                        Ok(reply)
                    }
                }
                let mut fixture = Fixture::new();
                let mut operation = fixture.operation("alice");
                let account = operation.account();
                let cancel = operation.cancel_handle();
                let mut io = peer::Peer::new("alice");
                io.case = peer::Case::Error(24);
                let adapter = CancelAfterReply {
                    io: &io,
                    cancel: &cancel,
                };
                assert!(matches!(
                    operation.run_with(&adapter, &TestNameNode::default()).await,
                    Err(HdfsAccessFailure::Canceled)
                ));
                assert!(
                    fixture
                        .authority
                        .hdfs_kdc_budget(
                            "alice",
                            "revision.alice",
                            HdfsAcquisitionKind::ForegroundDirect
                        )
                        .unwrap()
                        .auth_paused
                );
                operation.drain().await;
                drop(operation);
                drop(cancel);
                assert_retired(&account);
            }
            // Locked or mismatched vault material reaches neither KDC nor NameNode.
            for locked in [true, false] {
                let mut fixture = Fixture::new();
                fixture.vault.locked.store(locked, Ordering::Release);
                fixture.vault.wrong_client.store(!locked, Ordering::Release);
                let mut operation = fixture.operation("alice");
                let account = operation.account();
                let io = peer::Peer::new("alice");
                let nn = TestNameNode::default();
                assert!(matches!(
                    operation.run_with(&io, &nn).await,
                    Err(HdfsAccessFailure::Credential(_))
                ));
                assert_eq!(io.calls.load(Ordering::SeqCst), 0);
                assert_eq!(
                    fixture
                        .authority
                        .hdfs_kdc_budget(
                            "alice",
                            "revision.alice",
                            HdfsAcquisitionKind::ConnectionCheck
                        )
                        .unwrap()
                        .used,
                    0
                );
                operation.drain().await;
                drop(operation);
                assert_retired(&account);
            }
            // Cancellation at vault, AS, TGS and NN waits drops actual futures, then
            // awaits the one original late vault supply before issuing a drain report.
            for stage in 0..4 {
                let mut fixture = Fixture::new();
                fixture.vault.hold.store(stage == 0, Ordering::Release);
                let mut operation = fixture.operation("alice");
                let account = operation.account();
                let cancel = operation.cancel_handle();
                let mut io = peer::Peer::new("alice");
                io.hold_at = if stage == 1 || stage == 2 { stage } else { 0 };
                let nn = TestNameNode {
                    hold: stage == 3,
                    ..TestNameNode::default()
                };
                let mut running = Box::pin(operation.run_with(&io, &nn));
                assert!(poll(running.as_mut()).is_pending());
                cancel.cancel();
                assert!(matches!(running.await, Err(HdfsAccessFailure::Canceled)));
                let mut draining = Box::pin(operation.drain());
                if stage == 0 {
                    assert!(poll(draining.as_mut()).is_pending());
                    fixture.vault.gate.release();
                }
                let report = draining.await;
                assert!(report.vault_future_completed && report.vault_owner_retired);
                if stage == 0 {
                    assert_eq!(fixture.vault.late.load(Ordering::SeqCst), 1);
                    assert_eq!(io.calls.load(Ordering::SeqCst), 0);
                }
                drop(cancel);
                drop(operation);
                assert_retired(&account);
            }
            // Revocation and a backwards or invalid wall clock stop a held acquisition;
            // none can be laundered into a successful late Check.
            for mode in 0..4 {
                let mut fixture = Fixture::new();
                let mut operation = fixture.operation("alice");
                let account = operation.account();
                let mut io = peer::Peer::new("alice");
                io.hold_at = 1;
                let nn = TestNameNode::default();
                let mut running = Box::pin(operation.run_with(&io, &nn));
                assert!(poll(running.as_mut()).is_pending());
                match mode {
                    0 => {
                        fixture.authority.revoke_all("alice");
                    }
                    1 => {
                        *fixture.clock.lock().unwrap() =
                            UNIX_EPOCH + Duration::from_secs(peer::NOW - 1);
                    }
                    2 => {
                        *fixture.clock.lock().unwrap() = UNIX_EPOCH - Duration::from_secs(1);
                    }
                    _ => {
                        *fixture.clock.lock().unwrap() =
                            UNIX_EPOCH + Duration::from_secs(peer::NOW + 7200);
                    }
                }
                io.gate.release();
                let failure = running.await.err().unwrap();
                assert!(
                    matches!(
                        (mode, failure),
                        (0, HdfsAccessFailure::Revoked)
                            | (1 | 2, HdfsAccessFailure::Clock)
                            | (3, HdfsAccessFailure::NameNode(NnFailure::Expired))
                    ),
                    "{mode}: {failure:?}"
                );
                operation.drain().await;
                drop(operation);
                assert_retired(&account);
            }
            // An endpoint mismatch fails before publishing a protected NN observation.
            {
                let mut fixture = Fixture::new();
                let mut operation = fixture.operation("alice");
                let account = operation.account();
                assert!(matches!(
                    operation
                        .run_with(
                            &peer::Peer::new("alice"),
                            &TestNameNode {
                                wrong_endpoint: true,
                                ..TestNameNode::default()
                            }
                        )
                        .await,
                    Err(HdfsAccessFailure::NameNode(NnFailure::InvalidBinding))
                ));
                operation.drain().await;
                drop(operation);
                assert_retired(&account);
            }
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            super::supervisor::test_support::exercise(&host_runtime).await;
        })
        .unwrap();
}

pub(super) struct Backend {
    pub io: peer::Peer,
    pub nn: TestNameNode,
}

pub(in crate::connection_registry::hdfs_access) mod fixture;
