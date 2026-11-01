//! Non-shipping native command fixtures, enabled only by the shell's dev
//! dependency. Metadata uses the real local Browser; capture uses a simulated
//! SFTP-profile transport through the real kernel/store. No protocol or native
//! acceptance is implied, and no constructor is reachable from WebView IPC.
use super::captured_open::{CaptureFactory, CaptureSeed, OpenCopyCancellation, OpenCopyService};
use super::*;
use crate::captured_copy::*;
use crate::connection_registry::{ConnectionProjection, MountedRootProjection};
use crate::workspace_root::{
    RemoteRecognition, RemoteRootFacts, RemoteRootFileOpen, RemoteRootTransport,
    SelectedWorkspaceRegistry,
};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const BODY: &[u8] = b"copy123";

#[derive(Clone)]
pub struct CopyFixture(Arc<FixtureState>);

/// Keep the real Local file-recognition share live beside the fixture's
/// enumeration and capture. The transport is remote, so its Open preparation
/// must not also prepay a Local candidate's transient descriptors.
pub fn recognition_headroom(
    owner: &Arc<crate::Workbench>,
    selection: &BrowserOpenSelection,
) -> Box<dyn Send + Sync> {
    let browser = owner.existing_storage_browser().unwrap();
    let document = browser.document();
    let account = {
        let state = browser.state.lock().unwrap();
        let Engine::Local(core) = state.engine.as_ref().unwrap() else {
            panic!("fixture metadata is Local");
        };
        let BrowserOpenSelection::CurrentNameBinding { view, display_id } = selection else {
            panic!("fixture name binding");
        };
        let entry = core.entry_witness(&document.0, view, display_id).unwrap();
        Account::observation(&entry.directory, None)
    };
    let policy = browser.runtime.scheduler.policy();
    let id = OperationId(next_id().unwrap());
    browser
        .runtime
        .scheduler
        .enqueue(
            id,
            account,
            BrowserInterest::BackgroundRecognition,
            LiveResources {
                bytes: policy.probes.per_operation.bytes as u64,
                tasks: 1,
                permits: 1,
                file_descriptors: crate::workspace_browser::policy::local::RECOGNITION_FDS,
                ..Default::default()
            },
            browser.runtime.clock.now(),
        )
        .unwrap();
    let (_, payment) = browser
        .runtime
        .scheduler
        .next_for(browser.runtime.clock.now(), |candidate| candidate == id)
        .unwrap()
        .expect("fixture recognition share");
    let prepared = browser.prepare_open(&document, selection).unwrap();
    assert!(prepared.is_captured_copy());
    let preparation = prepared.capture_preparation().resources();
    assert_eq!(
        preparation.file_descriptors, 0,
        "remote copy must not reserve Local Open descriptors"
    );
    assert_eq!(preparation.tasks, 1);
    Box::new(payment)
}

struct FixtureState {
    binding: BindingRevision,
    mount_path: Vec<u8>,
    fail: AtomicBool,
    hold: AtomicBool,
    resumed: tokio::sync::Notify,
}

impl CopyFixture {
    pub fn set_failure(&self, fail: bool) {
        self.0.fail.store(fail, Ordering::Release);
    }
    pub fn set_hold(&self, hold: bool) {
        self.0.hold.store(hold, Ordering::Release);
        self.0.resumed.notify_waiters();
    }

    pub(super) fn factory(&self) -> CaptureFactory {
        let fixture = self.clone();
        Arc::new(move |kernel, slot, request, account, job| {
            let transport = Arc::new(FixtureTransport(fixture.clone()));
            Box::pin(async move {
                let task = job.start_task(&kernel, slot, transport, request, account)?;
                Ok(task.finished().await)
            })
        })
    }

    pub(super) fn seed(
        &self,
        state: &State,
        entry: &EntryWitness,
    ) -> Result<CaptureSeed, BrowserCommandRefusal> {
        if entry.native.kind != BrowserEntryKind::File {
            return Err(unavailable(BrowserErrorCode::UnsupportedPath));
        }
        let target = CaptureTarget::new(&self.0.mount_path, entry.locator.bytes())
            .map_err(|_| BrowserCommandRefusal::InvalidRequest)?;
        Ok(CaptureSeed {
            browser_mount: state.mount,
            protocol: CaptureProtocol::Sftp,
            binding: self.0.binding.clone(),
            account: Account::observation(&entry.directory, Some(&self.0.binding)),
            target,
            listed: ListedFacts {
                size: Some(BODY.len() as u64),
                modified: observation().modified,
            },
            factory: self.factory(),
            owner: entry.retained_owner(),
        })
    }
}

/// Installs a Window-owned fixture with the caller's actual registry identity.
/// `parent` is a private disposable directory supplied by the native test.
pub async fn install(
    owner: &Arc<crate::Workbench>,
    parent: &Path,
    mount: MountedRootProjection,
    connection: ConnectionProjection,
) -> Result<(CopyFixture, BrowserOpenSelection), String> {
    let error = || "copyFixtureUnavailable".to_owned();
    let config = connection
        .access
        .sftp()
        .ok_or_else(|| "copyFixtureConnection".to_owned())?;
    let path = mount
        .root
        .sftp()
        .ok_or_else(|| "copyFixtureMount".to_owned())?
        .absolute_path()
        .as_bytes()
        .to_vec();
    let trust = connection
        .host_key_trust
        .as_ref()
        .ok_or_else(|| "copyFixtureTrust".to_owned())?
        .trust_epoch();
    let fixture = CopyFixture(Arc::new(FixtureState {
        binding: BindingRevision {
            connection: connection.connection_id.clone(),
            revision: connection.connection_revision.clone(),
            binding: connection.credential_binding_id.clone(),
            endpoint: format!("sftp://{}:{}", config.host(), config.port()),
            trust_epoch: trust,
        },
        mount_path: path,
        fail: AtomicBool::new(false),
        hold: AtomicBool::new(false),
        resumed: tokio::sync::Notify::new(),
    }));
    let namespace = parent.join("namespace");
    std::fs::create_dir(&namespace).map_err(|_| error())?;
    std::fs::write(namespace.join("input.parquet"), BODY).map_err(|_| error())?;
    // Fixture selection resolves TMPDIR aliases before the no-follow open.
    let namespace = namespace
        .canonicalize()
        .map_err(|_| "copyFixtureNamespace".to_owned())?;
    let root = owner
        .workspace()
        .bind_prepared(SelectedWorkspaceRegistry::prepare_browser_remote(
            RemoteRootFacts {
                mount_id: mount.mount_id,
                connection_id: connection.connection_id,
                connection_name: connection.display_name,
                connection_revision: connection.connection_revision,
                transport: RemoteRootTransport::SshPinnedHostKey,
                file_open: RemoteRootFileOpen::captured_copy(),
            },
            "Copy fixture".into(),
            "sftp://fixture.test:22/data".into(),
            RemoteRecognition::default(),
        ))
        .map_err(|_| "copyFixtureRoot".to_owned())?;
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1)))
        .map_err(|_| "copyFixturePolicy".to_owned())?;
    let runtime = Arc::new(Runtime {
        scheduler: Scheduler::new(policy, clock.now()),
        clock,
    });
    let browser = ApplicationBrowser::with_runtime(runtime.clone())
        .map_err(|_| "copyFixtureBrowser".to_owned())?;
    let document = browser.document();
    browser
        .select_root(&document, &root.root_id)
        .map_err(|_| "copyFixtureSelectRoot".to_owned())?;
    let (handle, volume) = tokio::task::spawn_blocking(move || {
        let handle = prisena_format_plugin_host::root_handle::RootHandle::open(&namespace)?;
        let volume = handle.open_directory(Path::new(""))?.volume();
        Ok::<_, std::io::Error>((handle, volume))
    })
    .await
    .map_err(|_| "copyFixtureLocalTask".to_owned())?
    .map_err(|_| "copyFixtureLocalHandle".to_owned())?;
    browser
        .install_local_handle(
            &document,
            &root.root_id,
            handle,
            volume,
            browser.preparation_version(),
        )
        .map_err(|_| "copyFixtureLocalRoot".to_owned())?;
    let receipt = browser.command(&document, BrowserCommandKind::Gesture, &serde_json::json!({
        "requestSequence":1,"root":root.root_id,"directory":{"kind":"root"},"interest":"visibleDirectory",
        "activation":"activateForBrowsing","query":{"sort":"sourceOrder"},"freshness":"cachedAllowed",
        "windowRows":1,"pins":{"selected":[],"expanded":[]}
    }), Some(Arc::new(|_| true)), Ok(()));
    let BrowserCommandReceipt::Sequenced {
        outcome: BrowserReceiptOutcome::Observed { view },
        ..
    } = receipt
    else {
        return Err("copyFixtureObserve".into());
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let display = loop {
        browser.pump();
        let display = {
            let state = browser.state.lock().map_err(|_| error())?;
            let Engine::Local(core) = state.engine.as_ref().ok_or_else(error)? else {
                return Err(error());
            };
            core.view(&document.0, &view).ok().and_then(|view| {
                view.0
                    .rows
                    .iter()
                    .find(|row| row.wire.name.display == "input.parquet")
                    .map(|row| row.wire.display_id.clone())
            })
        };
        if let Some(display) = display {
            break display;
        }
        if std::time::Instant::now() >= deadline {
            return Err(error());
        }
        tokio::task::yield_now().await;
    };
    {
        let mut state = browser.state.lock().map_err(|_| error())?;
        // The Local driver still owns its metadata RootHandle. The source
        // being opened is remote, as in the real SFTP/FTPS installers: keeping
        // this handle here would also reserve Local Open's eight transient FDs
        // beside the capture envelope on the same Root.
        state.local_handle = None;
        state.binding = Some(fixture.0.binding.clone());
        state.remote_root = Some(fixture.0.mount_path.clone());
        state.copy_fixture = Some(fixture.clone());
    }
    let store_parent = parent
        .canonicalize()
        .map_err(|_| "copyFixtureParent".to_owned())?;
    let store = tokio::task::spawn_blocking(move || CaptureStore::open(&store_parent))
        .await
        .map_err(|_| "copyFixtureStoreTask".to_owned())?
        .map_err(|_| "copyFixtureStore".to_owned())?;
    let mut limits = QuotaLimits::from_policy();
    limits.free_space_floor = 0;
    let kernel = CaptureKernel::new(
        store,
        CaptureQuota::new(limits),
        CaptureRuntime::from_policy().map_err(|_| error())?,
        runtime.scheduler.clone(),
        runtime.clock.clone(),
    );
    owner
        .install_copy_fixture(browser, OpenCopyService::from_kernel(kernel))
        .map_err(|_| error())?;
    Ok((
        fixture,
        BrowserOpenSelection::CurrentNameBinding {
            view,
            display_id: display,
        },
    ))
}

fn observation() -> CaptureObservation {
    CaptureObservation {
        kind: ObservedKind::RegularFile,
        size: Some(ObservedSize {
            bytes: BODY.len() as u64,
            basis: SizeBasis::Exact,
        }),
        modified: Some(BrowserModifiedTime {
            unix_seconds: 1_793_000_000,
            nanoseconds: 0,
            precision: BrowserTimePrecision::Seconds,
        }),
        unique: None,
    }
}

struct FixtureTransport(CopyFixture);
#[derive(Clone, Default)]
struct FixtureStop(OpenCopyCancellation);
impl StopHandle for FixtureStop {
    fn request_stop(&self, reason: StopReason) {
        self.0.request(reason);
    }
}
struct FixtureOperation {
    fixture: CopyFixture,
    authority: Arc<CaptureAuthority>,
    stop: FixtureStop,
}
impl CaptureTransport for FixtureTransport {
    type Stop = FixtureStop;
    type Capture = FixtureOperation;
    fn protocol(&self) -> CaptureProtocol {
        CaptureProtocol::Sftp
    }
    fn new_stop_handle(&self, _: OperationId) -> FixtureStop {
        FixtureStop::default()
    }
    async fn prepare(
        &self,
        _: CaptureRequest,
        stop: FixtureStop,
        authority: Arc<CaptureAuthority>,
    ) -> Result<FixtureOperation, CaptureFailure> {
        Ok(FixtureOperation {
            fixture: self.0.clone(),
            authority,
            stop,
        })
    }
}
impl CaptureOperation for FixtureOperation {
    async fn run(
        &mut self,
        mut admission: CaptureAdmission,
    ) -> Result<CaptureTransferred, CaptureFailure> {
        self.authority.admit_connection_attempt()?;
        let observed = observation();
        admission.check(&observed)?;
        let mut sink = admission.admit(&observed)?;
        loop {
            let resumed = self.fixture.0.resumed.notified();
            tokio::pin!(resumed);
            resumed.as_mut().enable();
            if !self.fixture.0.hold.load(Ordering::Acquire) {
                break;
            }
            tokio::select! { _ = &mut resumed => {}, _ = self.stop.0.stopped() => return Err(CaptureFailure::stopped(StopReason::Cancelled)), }
        }
        if self.fixture.0.fail.load(Ordering::Acquire) {
            return Err(CaptureFailure::transport(
                CaptureFailureCode::EndpointUnavailable,
                "fixture.transfer",
                None,
            ));
        }
        sink.append(BODY).await?;
        Ok(CaptureTransferred {
            sink,
            after: observed,
            checks: CaptureChecks::required(CaptureProtocol::Sftp),
            counters: CaptureCounters {
                requests: 1,
                short_reads: 0,
            },
        })
    }
    async fn finish(self, _: CaptureEnd) -> CaptureSettlement {
        CaptureSettlement::released(WorkCost::default())
    }
}
