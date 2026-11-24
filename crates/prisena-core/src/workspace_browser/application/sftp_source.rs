//! Bind native SFTP browsing to the exact saved Mount and Connection Revision.

use prisena_storage_access::StorageAccess;

use super::*;
use crate::{
    workspace_browser::driver::sftp::{SftpDriver, SftpRootSpec},
    workspace_root::{RemoteRecognition, SftpWorkspaceMount},
};

impl ApplicationBrowser {
    pub fn revoke_sftp_settings_authority(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(binding) = state.binding.clone()
            && let Some(Engine::Sftp(browser)) = &mut state.engine
        {
            browser.revoke(&binding);
            self.wake.notify_one();
        }
    }

    pub async fn prepare_sftp_source(
        self: &Arc<Self>,
        workbench: Arc<crate::Workbench>,
        document: BrowserDocument,
        root_id: String,
        permit: &BrowserPreparationPermit,
        storage: Arc<StorageAccess>,
        recognition: Option<RemoteRecognition>,
    ) -> Result<(), BrowserCommandRefusal> {
        let _initializing = self.initializing.lock().await;
        permit.check()?;
        let source = workbench
            .workspace()
            .sftp_source(&root_id)
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?
            .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
        self.select_root(&document, &root_id)?;
        if !self.needs_source(&document, &root_id, true) {
            return Ok(());
        }
        let version = self.preparation_version();
        self.install_sftp(&document, &root_id, &source, storage, version, recognition)?;
        if workbench
            .workspace()
            .sftp_source(&root_id)
            .ok()
            .flatten()
            .is_some_and(|current| current.same_source(&source))
        {
            return Ok(());
        }
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.engine_version == Some(version)
            && state.root.as_ref().is_some_and(|root| root.0 == root_id)
        {
            Self::remove_inner(&mut state);
            self.wake.notify_one();
        }
        Err(BrowserCommandRefusal::StaleDirectoryBinding)
    }

    fn install_sftp(
        &self,
        document: &BrowserDocument,
        root: &str,
        source: &SftpWorkspaceMount,
        storage: Arc<StorageAccess>,
        version: u64,
        recognition: Option<RemoteRecognition>,
    ) -> Result<(), BrowserCommandRefusal> {
        self.source_current(document, root)?;
        let root_id = BrowserRootId(root.to_owned());
        let (spec, registered) = sftp_registration(document, root_id.clone(), source)?;
        let mount = spec.mount_epoch;
        let binding = spec.binding.clone();
        let driver = Arc::new(SftpDriver::new(
            storage,
            spec,
            self.runtime.scheduler.clone(),
            self.runtime.clock.clone(),
        ));
        let mut browser = StorageBrowser::with_scheduler(
            Arc::new(WakeDriver {
                driver,
                wake: self.wake.clone(),
            }),
            self.runtime.clock.clone(),
            self.runtime.scheduler.clone(),
        )
        .map_err(refusal)?;
        browser.set_wake(self.wake.clone());
        browser
            .register_owner(document.0.clone())
            .map_err(refusal)?;
        browser.register_root(registered).map_err(refusal)?;
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        current(&state, document)?;
        if state.preparation_version != version || state.root.as_ref() != Some(&root_id) {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        state.mount = mount;
        state.local_handle = None;
        state.recognizer = recognition.map(super::recognition::Recognizer::CapturedCopy);
        state.engine = Some(Engine::Sftp(browser));
        state.engine_version = Some(version);
        state.binding = Some(binding);
        state.inner_sequence = 0;
        Ok(())
    }

    pub fn rebind_sftp_root(&self, root: &str, source: &SftpWorkspaceMount) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !state.live
            || state
                .root
                .as_ref()
                .is_none_or(|selected| selected.0 != root)
        {
            return;
        }
        let document = BrowserDocument(state.owner.clone());
        let root = BrowserRootId(root.to_owned());
        if let Ok((spec, registered)) = sftp_registration(&document, root.clone(), source)
            && let Some(Engine::Sftp(browser)) = &mut state.engine
            && browser.rebind_root(registered).is_ok()
        {
            let mount = spec.mount_epoch;
            let binding = spec.binding.clone();
            browser.driver().driver.rebind(spec);
            state.mount = mount;
            state.binding = Some(binding);
            state.preparation_version = state.preparation_version.saturating_add(1);
            state.engine_version = Some(state.preparation_version);
        } else {
            Self::remove_inner(&mut state);
            state.root = Some(root);
        }
        drop(state);
        self.wake.notify_one();
    }
}

fn sftp_registration(
    document: &BrowserDocument,
    root: BrowserRootId,
    source: &SftpWorkspaceMount,
) -> Result<(SftpRootSpec, RootRegistration), BrowserCommandRefusal> {
    let mount_epoch = MountAuthorityEpoch(next_id().map_err(refusal)?);
    let key = &source.connection.key;
    let binding = BindingRevision {
        connection: key.connection_id.clone(),
        revision: key.connection_revision.clone(),
        binding: key.credential_binding.clone(),
        endpoint: source.connection.endpoint_name(),
        trust_epoch: key.trust_epoch,
    };
    let mut registered = registration(document, root.clone(), mount_epoch, Some(binding.clone()));
    registered.acquisition = BrowserLeaseAcquisition::FreshPerOperation;
    registered.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
    registered.activated = false;
    Ok((
        SftpRootSpec {
            owner: document.0.clone(),
            root,
            mount_epoch,
            binding,
            mount: source.clone(),
        },
        registered,
    ))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::Duration;

    use serde_json::json;
    use tokio::io::AsyncReadExt;
    use tokio::sync::mpsc;

    use super::super::tests::{observe, outcome, service};
    use super::*;
    use crate::application_settings::{NativeSettings, SettingsStartup};
    use crate::connection_registry::{
        ConnectionMutation, ConnectionMutationRequest, SftpHostKeyRequest,
        apply_connection_mutation, prepare_sftp_credential_mutation,
    };
    use crate::sftp_host_key::SftpHostKeyObservations;
    use crate::workspace_root::{
        HostKeyDecision, ObservedHostKey, RemoteRootFileOpen, SftpAuthenticationMethodV1,
        SftpBindingSource, SftpConnectionSettingsV1, SftpMountedRootSettingsV1,
        SftpPathCheckStatus, SftpSecret, StorageFailure, StorageSessionKey,
    };

    struct FixtureBinding {
        settings: Arc<Mutex<NativeSettings>>,
        observations: Arc<SftpHostKeyObservations>,
        password: String,
    }

    impl SftpBindingSource for FixtureBinding {
        fn authorize_connect(&self, key: &StorageSessionKey) -> Result<(), StorageFailure> {
            self.observations
                .authorize(self.settings.lock().unwrap().snapshot(), key)?;
            Ok(())
        }

        fn acquire(&self, key: &StorageSessionKey) -> Result<SftpSecret, StorageFailure> {
            self.observations
                .authorize(self.settings.lock().unwrap().snapshot(), key)?;
            Ok(SftpSecret::Password(self.password.clone().into()))
        }

        fn observe_host_key(
            &self,
            key: &StorageSessionKey,
            observed: ObservedHostKey,
            decision: HostKeyDecision,
        ) -> Result<(), StorageFailure> {
            self.observations.report(
                self.settings.lock().unwrap().snapshot(),
                key,
                observed,
                decision,
                1234,
            )
        }
    }

    #[tokio::test]
    #[ignore = "requires the owned loopback OpenSSH fixture"]
    async fn sftp_mount_requires_confirmed_trust_and_browses_raw_names() {
        let address = std::env::var("SB_ADDR").unwrap();
        let port = address
            .strip_prefix("127.0.0.1:")
            .unwrap()
            .parse::<u16>()
            .unwrap();
        let secrets = PathBuf::from(std::env::var_os("SB_SECRETS").unwrap());
        let password = std::fs::read_to_string(secrets.join("password")).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let SettingsStartup::FirstRun(mut settings) =
            NativeSettings::open(directory.path()).unwrap()
        else {
            panic!("fresh fixture Settings")
        };
        let saved = prepare_sftp_credential_mutation(
            &settings,
            ConnectionMutationRequest {
                expected_document_revision: 0,
                mutation: ConnectionMutation::CreateSftpConnection {
                    display_name: "SFTP fixture".into(),
                    config: SftpConnectionSettingsV1::new(
                        "127.0.0.1",
                        port,
                        "browse",
                        SftpAuthenticationMethodV1::Password,
                    )
                    .unwrap(),
                },
            },
        )
        .unwrap()
        .commit(&mut settings)
        .unwrap();
        let mounted = apply_connection_mutation(
            &mut settings,
            ConnectionMutationRequest {
                expected_document_revision: saved.registry.document_revision,
                mutation: ConnectionMutation::CreateSftpMountedRoot {
                    connection_id: saved.connection_id.clone(),
                    display_name: "Literal names".into(),
                    root: SftpMountedRootSettingsV1::new("/data/nonutf8").unwrap(),
                },
            },
        )
        .unwrap();
        let mount_id = &mounted.registry.mounted_roots[0].mount_id;
        let settings = Arc::new(Mutex::new(settings));
        let observations = SftpHostKeyObservations::new();
        let source: Arc<dyn SftpBindingSource> = Arc::new(FixtureBinding {
            settings: Arc::clone(&settings),
            observations: Arc::clone(&observations),
            password: password.trim_end().to_owned(),
        });
        let process = Arc::new(crate::ProcessWorkbenchRuntime::default());
        let storage = process.storage_access().unwrap();
        let mount = SftpWorkspaceMount::select(
            settings.lock().unwrap().snapshot(),
            mount_id,
            Arc::clone(&source),
        )
        .unwrap();
        assert_eq!(
            mount.check_path(&storage).await.status,
            SftpPathCheckStatus::TrustChanged
        );
        {
            let mut settings = settings.lock().unwrap();
            let view = observations
                .view(settings.snapshot(), &saved.connection_id)
                .unwrap();
            assert!(view.trusted.is_none());
            let pending = view.pending.unwrap();
            let request = SftpHostKeyRequest {
                connection_id: saved.connection_id.clone(),
                observation_id: pending.observation_id,
                expected_document_revision: mounted.registry.document_revision,
            };
            let reviewed = observations.review(settings.snapshot(), &request).unwrap();
            let confirmed = observations
                .confirmation_mutation(settings.snapshot(), &request, &reviewed, 1500)
                .unwrap();
            settings
                .apply(request.expected_document_revision, confirmed)
                .unwrap();
            observations.sync_settings(settings.snapshot());
            assert!(observations.review(settings.snapshot(), &request).is_none());
        }

        let mount = SftpWorkspaceMount::select(
            settings.lock().unwrap().snapshot(),
            mount_id,
            Arc::clone(&source),
        )
        .unwrap();
        assert_eq!(mount.connection.key.trust_epoch, 1);
        let workbench = Arc::new(process.create_workbench("sftp-browser").unwrap());
        let (browser, document, view, display_id) = observe_fixture(
            Arc::clone(&workbench),
            mount,
            Arc::clone(&storage),
            |rows, _| {
                rows.iter()
                    .find(|entry| {
                        entry.kind == BrowserEntryKind::File
                            && hex::decode(&entry.name.raw_hex).unwrap() == b"caf\xe9.parquet"
                            && matches!(&entry.recognition, BrowserRecognition::Candidates { candidates }
                                if candidates.len() == 1 && candidates[0].format_id == "parquet")
                    })
                    .map(|entry| entry.display_id.clone())
            },
        )
        .await;
        assert!(
            browser
                .prepare_open(
                    &document,
                    &BrowserOpenSelection::CurrentNameBinding { view, display_id }
                )
                .unwrap()
                .is_captured_copy()
        );
        browser.close();

        let large = {
            let mut settings = settings.lock().unwrap();
            let revision = settings.snapshot().document_revision();
            apply_connection_mutation(
                &mut settings,
                ConnectionMutationRequest {
                    expected_document_revision: revision,
                    mutation: ConnectionMutation::CreateSftpMountedRoot {
                        connection_id: saved.connection_id,
                        display_name: "More than one projection batch".into(),
                        root: SftpMountedRootSettingsV1::new("/data/d100k").unwrap(),
                    },
                },
            )
            .unwrap();
            let id = &settings
                .snapshot()
                .mounted_roots()
                .iter()
                .find(|mount| mount.root.sftp().unwrap().absolute_path() == "/data/d100k")
                .unwrap()
                .mount_id;
            SftpWorkspaceMount::select(settings.snapshot(), id, Arc::clone(&source)).unwrap()
        };
        let (browser, _, _, retained) = observe_fixture(
            Arc::clone(&workbench),
            large,
            Arc::clone(&storage),
            |_, status| {
                let coverage = &status.coverage;
                (coverage.observed_entries > 500
                    && matches!(
                        coverage.traversal,
                        BrowserTraversal::Partial {
                            reason: BrowserLimitReason::Requests,
                            ..
                        }
                    ))
                .then_some(coverage.observed_entries)
            },
        )
        .await;
        assert!(retained > 500);
        browser.close();

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = [0u8; 256];
            assert!(socket.read(&mut buffer).await.unwrap() > 0);
            while socket.read(&mut buffer).await.unwrap() > 0 {}
        });
        let held = {
            let mut settings = settings.lock().unwrap();
            let saved = prepare_sftp_credential_mutation(
                &settings,
                ConnectionMutationRequest {
                    expected_document_revision: settings.snapshot().document_revision(),
                    mutation: ConnectionMutation::CreateSftpConnection {
                        display_name: "Held SSH identification".into(),
                        config: SftpConnectionSettingsV1::new(
                            "127.0.0.1",
                            port,
                            "browse",
                            SftpAuthenticationMethodV1::Password,
                        )
                        .unwrap(),
                    },
                },
            )
            .unwrap()
            .commit(&mut settings)
            .unwrap();
            let mount = apply_connection_mutation(
                &mut settings,
                ConnectionMutationRequest {
                    expected_document_revision: saved.registry.document_revision,
                    mutation: ConnectionMutation::CreateSftpMountedRoot {
                        connection_id: saved.connection_id,
                        display_name: "Held fixture".into(),
                        root: SftpMountedRootSettingsV1::new("/").unwrap(),
                    },
                },
            )
            .unwrap();
            let id = &mount
                .registry
                .mounted_roots
                .iter()
                .find(|root| root.display_name == "Held fixture")
                .unwrap()
                .mount_id;
            SftpWorkspaceMount::select(settings.snapshot(), id, source).unwrap()
        };
        let (browser, _, _, ()) = observe_fixture(workbench, held, storage, |_, status| {
            matches!(
                status.freshness.state,
                BrowserFreshnessState::Paused {
                    issue: BrowserIssue {
                        code: BrowserErrorCode::EndpointUnavailable,
                        recovery: BrowserRecovery::BoundedBackoff,
                        ..
                    }
                }
            )
            .then_some(())
        })
        .await;
        browser.close();
        tokio::time::timeout(Duration::from_secs(1), server)
            .await
            .unwrap()
            .unwrap();
    }

    async fn observe_fixture<T>(
        workbench: Arc<crate::Workbench>,
        mount: SftpWorkspaceMount,
        storage: Arc<StorageAccess>,
        accept: impl Fn(&[BrowserEntry], &BrowserViewStatus) -> Option<T>,
    ) -> (Arc<ApplicationBrowser>, BrowserDocument, BrowserViewRef, T) {
        let root = workbench.workspace().bind_sftp(mount).unwrap();
        assert_eq!(
            root.remote.unwrap().file_open,
            RemoteRootFileOpen::captured_copy()
        );
        let browser = service();
        let document = browser.document();
        let permit = browser.reserve_preparation(&document).unwrap();
        browser
            .prepare_sftp_source(
                workbench,
                document.clone(),
                root.root_id.clone(),
                &permit,
                storage,
                Some(RemoteRecognition::new(std::collections::BTreeMap::from([
                    ("parquet".into(), [".parquet".into(), ".pq".into()].into()),
                ]))),
            )
            .await
            .unwrap();
        drop(permit);
        browser.start();
        let (send, mut events) = mpsc::unbounded_channel();
        let mut command = observe(1);
        command["root"] = root.root_id.into();
        command["directory"] = json!({"kind": "root"});
        let accepted = outcome(browser.command(
            &document,
            BrowserCommandKind::Observe,
            &command,
            Some(Arc::new(move |event| send.send(event).is_ok())),
            Ok(()),
        ));
        let BrowserReceiptOutcome::Observed { view } = accepted else {
            panic!("SFTP observation refused: {accepted:?}");
        };
        command["requestSequence"] = 2.into();
        command["existing"] = json!(view);
        command["directory"] = json!({"kind": "existingObservation"});
        command["activation"] = "activateForBrowsing".into();
        command["freshness"] = "explicitRetry".into();
        let activated = outcome(browser.command(
            &document,
            BrowserCommandKind::Gesture,
            &command,
            None,
            Ok(()),
        ));
        assert!(
            matches!(activated, BrowserReceiptOutcome::Observed { .. }),
            "{activated:?}"
        );

        let mut observed = Vec::new();
        let (view, selected) = tokio::time::timeout(Duration::from_secs(10), async {
            let mut request_sequence = 2;
            loop {
                let event = events.recv().await.unwrap();
                if observed.len() < 12 {
                    observed.push(format!("{:?}", event.body));
                }
                let (rows, status, committed) = match event.body {
                    BrowserEventBody::Snapshot { snapshot: BrowserSnapshot::Complete { window } } => (window.entries, window.status, true),
                    BrowserEventBody::Patch { patch } => (patch.upserts, patch.status, true),
                    BrowserEventBody::Status { status } => (Vec::new(), status.state, status.committed_view.is_some()),
                    _ => continue,
                };
                let view = BrowserViewRef { lease: event.lease, epoch: event.epoch };
                if committed {
                    request_sequence += 1;
                    browser.command(&document, BrowserCommandKind::Ack,
                        &json!({"requestSequence": request_sequence, "view": view, "sequence": event.sequence}), None, Ok(()));
                }
                if let Some(selected) = accept(&rows, &status) {
                    break (view, selected);
                }
                assert!(!matches!(status.freshness.state, BrowserFreshnessState::Paused { .. }), "{status:?}");
            }
        }).await.unwrap_or_else(|error| panic!("SFTP listing did not arrive: {error}; observed: {observed:?}"));
        (browser, document, view, selected)
    }
}
