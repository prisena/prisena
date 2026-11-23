//! Bind native S3 browsing to the exact saved Mount and Connection Revision.

use prisena_storage_access::StorageAccess;

use super::*;
use crate::{
    workspace_browser::driver::s3::{S3Driver, S3RootSpec},
    workspace_root::S3WorkspaceMount,
};

impl ApplicationBrowser {
    pub fn revoke_s3_settings_authority(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(binding) = state.binding.clone()
            && let Some(Engine::S3(browser)) = &mut state.engine
        {
            browser.revoke(&binding);
            self.wake.notify_one();
        }
    }

    pub async fn prepare_s3_source(
        self: &Arc<Self>,
        workbench: Arc<crate::Workbench>,
        document: BrowserDocument,
        root_id: String,
        permit: &BrowserPreparationPermit,
        storage: Arc<StorageAccess>,
    ) -> Result<(), BrowserCommandRefusal> {
        let _initializing = self.initializing.lock().await;
        permit.check()?;
        let source = workbench
            .workspace()
            .s3_source(&root_id)
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?
            .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
        self.select_root(&document, &root_id)?;
        if !self.needs_source(&document, &root_id, true) {
            return Ok(());
        }
        let version = self.preparation_version();
        self.install_s3(&document, &root_id, &source, storage, version)?;
        if workbench
            .workspace()
            .s3_source(&root_id)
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

    fn install_s3(
        &self,
        document: &BrowserDocument,
        root: &str,
        source: &S3WorkspaceMount,
        storage: Arc<StorageAccess>,
        version: u64,
    ) -> Result<(), BrowserCommandRefusal> {
        self.source_current(document, root)?;
        let root_id = BrowserRootId(root.to_owned());
        let (spec, registered) = s3_registration(document, root_id.clone(), source)?;
        let mount = spec.mount_epoch;
        let binding = spec.binding.clone();
        let driver = Arc::new(S3Driver::new(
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
        state.recognizer = None;
        state.engine = Some(Engine::S3(browser));
        state.engine_version = Some(version);
        state.binding = Some(binding);
        state.inner_sequence = 0;
        Ok(())
    }

    pub fn rebind_s3_root(&self, root: &str, source: &S3WorkspaceMount) {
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
        if let Ok((spec, registered)) = s3_registration(&document, root.clone(), source)
            && let Some(Engine::S3(browser)) = &mut state.engine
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

fn s3_registration(
    document: &BrowserDocument,
    root: BrowserRootId,
    source: &S3WorkspaceMount,
) -> Result<(S3RootSpec, RootRegistration), BrowserCommandRefusal> {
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
    registered.locator = source
        .location
        .prefix()
        .ok_or(BrowserCommandRefusal::InvalidRequest)?
        .to_vec();
    registered.acquisition = if source.connection.uses_vault() {
        BrowserLeaseAcquisition::FreshPerOperation
    } else {
        BrowserLeaseAcquisition::NoCredential
    };
    registered.activated = false;
    Ok((
        S3RootSpec {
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
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::mpsc;

    use crate::application_settings::{
        Addressing, ConnectionEndpoint, NativeSettings, RegionBinding, S3ConnectionAccess,
        S3MountedRootV1, SettingsStartup, TransportSecurity,
    };
    use crate::connection_registry::{
        ConnectionMutation, ConnectionMutationRequest, S3CredentialChange,
        apply_connection_mutation,
    };
    use crate::workspace_root::{
        S3CredentialSource, S3StaticCredential, StorageFailure, StorageSessionKey,
    };

    use super::super::tests::{observe, outcome, service};
    use super::*;

    struct SavedAnonymous(StorageSessionKey);

    impl S3CredentialSource for SavedAnonymous {
        fn authorize_anonymous_s3(&self, key: &StorageSessionKey) -> Result<(), StorageFailure> {
            if key == &self.0 {
                Ok(())
            } else {
                Err(StorageFailure::Revoked)
            }
        }

        fn read_s3_credentials(
            &self,
            _: &StorageSessionKey,
        ) -> Result<S3StaticCredential, StorageFailure> {
            Err(StorageFailure::CredentialUnavailable)
        }
    }

    #[tokio::test]
    async fn saved_s3_prefix_requires_explicit_open_to_bind_one_file() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut peer, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                assert!(request.len() < 8192);
                request.push(peer.read_u8().await.unwrap());
            }
            let request = String::from_utf8(request).unwrap();
            assert!(request.starts_with("GET /owner/?"));
            assert!(request.contains("&prefix=oracle%2F HTTP/1.1"));
            let xml = "<ListBucketResult><EncodingType>url</EncodingType><IsTruncated>false</IsTruncated><Contents><Key>oracle/sample.parquet</Key><Size>16</Size></Contents></ListBucketResult>";
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                xml.len()
            );
            peer.write_all(header.as_bytes()).await.unwrap();
            peer.write_all(xml.as_bytes()).await.unwrap();
        });
        let directory = tempfile::tempdir().unwrap();
        let SettingsStartup::FirstRun(mut settings) =
            NativeSettings::open(directory.path()).unwrap()
        else {
            panic!("fresh test Settings");
        };
        let saved = apply_connection_mutation(
            &mut settings,
            ConnectionMutationRequest {
                expected_document_revision: 0,
                mutation: ConnectionMutation::CreateS3Connection {
                    display_name: "S3 fixture".into(),
                    config: S3ConnectionAccess {
                        endpoint: ConnectionEndpoint::Custom {
                            base_url: url,
                            signing_region: "us-east-1".into(),
                            default_bucket_region: "us-east-1".into(),
                        },
                        addressing: Addressing::PathStyle,
                        transport: TransportSecurity::HttpCleartext,
                    },
                    credential: S3CredentialChange::Anonymous,
                },
            },
        )
        .unwrap();
        let mounted = apply_connection_mutation(
            &mut settings,
            ConnectionMutationRequest {
                expected_document_revision: saved.registry.document_revision,
                mutation: ConnectionMutation::CreateS3MountedRoot {
                    connection_id: saved.connection_id,
                    display_name: "Oracle".into(),
                    root: S3MountedRootV1 {
                        bucket: "owner".into(),
                        prefix: "oracle".into(),
                        region_binding: RegionBinding::ConnectionDefault,
                    },
                },
            },
        )
        .unwrap();
        let mount_id = &mounted.registry.mounted_roots[0].mount_id;
        let mount = S3WorkspaceMount::select(settings.snapshot(), mount_id).unwrap();
        let process = Arc::new(crate::ProcessWorkbenchRuntime::default());
        process
            .install_s3_credential_source(Arc::new(SavedAnonymous(mount.connection.key.clone())))
            .unwrap();
        let workbench = Arc::new(process.create_workbench("s3-browser").unwrap());
        let root = workbench.workspace().bind_s3(mount).unwrap();
        assert_eq!(
            root.remote.unwrap().file_open,
            crate::workspace_root::RemoteRootFileOpen::Direct
        );

        let browser = service();
        let document = browser.document();
        let permit = browser.reserve_preparation(&document).unwrap();
        browser
            .prepare_s3_source(
                Arc::clone(&workbench),
                document.clone(),
                root.root_id.clone(),
                &permit,
                process.storage_access().unwrap(),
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
            panic!("unadmitted S3 observation: {accepted:?}");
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
        let (view, display_id) = tokio::time::timeout(Duration::from_secs(5), async {
            let mut request_sequence = 2;
            loop {
                let event = events.recv().await.unwrap();
                if observed.len() < 12 {
                    observed.push(format!("{:?}", event.body));
                }
                let view = BrowserViewRef { lease: event.lease, epoch: event.epoch };
                let (rows, committed) = match event.body {
                    BrowserEventBody::Snapshot {
                        snapshot: BrowserSnapshot::Complete { window },
                    } => (window.entries, true),
                    BrowserEventBody::Patch { patch } => (patch.upserts, true),
                    BrowserEventBody::Status { status } => {
                        assert!(
                            !matches!(
                                status.state.freshness.state,
                                BrowserFreshnessState::Paused { .. }
                            ),
                            "{status:?}"
                        );
                        (Vec::new(), status.committed_view.is_some())
                    }
                    _ => continue,
                };
                if committed {
                    request_sequence += 1;
                    browser.command(
                        &document,
                        BrowserCommandKind::Ack,
                        &json!({ "requestSequence": request_sequence, "view": view, "sequence": event.sequence }),
                        None,
                        Ok(()),
                    );
                }
                if let Some(item) = rows
                    .into_iter()
                    .find(|entry| entry.name.display == "sample.parquet")
                {
                    break (view, item.display_id);
                }
            }
        })
        .await
        .unwrap_or_else(|error| panic!("S3 listing did not arrive: {error}; server finished: {}; observed: {observed:?}", server.is_finished()));
        let opened = browser
            .prepare_open(
                &document,
                &BrowserOpenSelection::CurrentNameBinding { view, display_id },
            )
            .unwrap();
        opened
            .verify_s3_open(workbench.workspace(), settings.snapshot())
            .unwrap();
        let range = opened
            .range_selection(workbench.workspace())
            .unwrap()
            .selection;
        assert_eq!(
            range.locator.as_s3().unwrap().object_key(),
            Some(b"oracle/sample.parquet".as_slice())
        );
        assert_eq!(range.source_path, "s3://owner/oracle/sample.parquet");
        let prior_config = settings.snapshot().connections()[0]
            .access
            .s3()
            .unwrap()
            .clone();
        apply_connection_mutation(
            &mut settings,
            ConnectionMutationRequest {
                expected_document_revision: mounted.registry.document_revision,
                mutation: ConnectionMutation::UpdateS3Connection {
                    connection_id: range.session_key.connection_id,
                    expected_connection_revision: range.session_key.connection_revision,
                    display_name: "S3 fixture".into(),
                    config: S3ConnectionAccess {
                        addressing: Addressing::VirtualHostedStyle,
                        ..prior_config
                    },
                    credential: S3CredentialChange::KeepCurrent,
                },
            },
        )
        .unwrap();
        assert!(
            opened
                .verify_s3_open(workbench.workspace(), settings.snapshot())
                .is_err()
        );
        browser.close();
        server.await.unwrap();
    }
}
