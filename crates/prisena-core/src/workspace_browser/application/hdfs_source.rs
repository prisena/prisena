//! HD-6: a Root retains native configuration and scheduling, never credentials.
//! Every finite Slice re-enters the current registry before vault acquisition.
use super::super::driver::hdfs::runtime::{DiscoveryAuthority, NativeRuntime, access_failure};
use super::super::driver::hdfs::{HdfsDriver, policy::BindingBudget};
use super::*;
use crate::connection_registry::hdfs_access::{
    ControlArc, HdfsAccessFailure, HdfsAcquisitionAdmission, HdfsAcquisitionKind, HdfsCurrentRoot,
    HdfsDiscoveryBegin, HdfsDiscoveryBudget, HdfsDiscoveryRequest, HdfsKdcBudgetSnapshot,
    HdfsMountScope,
};
use crate::connection_registry::{ConnectionProjection, MountedRootProjection};
use crate::hdfs_account as ledger;
use prisena_hdfs_contract::HdfsMountedRootV1;
use prisena_hdfs_nn::ScopeId;
use std::time::Instant;

pub(super) mod activation;
mod root_check;
pub use activation::HdfsRootActivationSeed;
pub(crate) use activation::{BoundHdfsActivationSeed, HdfsSeedContext};
pub use root_check::{HdfsRootCheckReply, check_hdfs_mounted_root};

struct ApplicationHdfsAuthority<R> {
    registry: R,
    budget: ControlArc<HdfsDiscoveryBudget>,
    mount: String,
    root: HdfsMountedRootV1,
    current: ControlArc<HdfsCurrentRoot>,
    scope: HdfsMountScope,
}
impl<R: BrowserMountAccess> DiscoveryAuthority for ApplicationHdfsAuthority<R> {
    fn validate_configuration(&self, binding: &BindingRevision) -> Result<(), HdfsAccessFailure> {
        if self.scope.is_current()
            && self
                .budget
                .matches(&binding.connection, &binding.revision, &binding.binding)
        {
            Ok(())
        } else {
            Err(HdfsAccessFailure::Authority)
        }
    }
    fn budget(
        &self,
        binding: &BindingRevision,
        kind: HdfsAcquisitionKind,
    ) -> Result<HdfsKdcBudgetSnapshot, HdfsAccessFailure> {
        self.validate_configuration(binding)?;
        self.budget.snapshot(kind)
    }
    fn reserve_acquisition(
        &self,
        binding: &BindingRevision,
        kind: HdfsAcquisitionKind,
        deadline: Instant,
    ) -> Result<Option<HdfsAcquisitionAdmission>, HdfsAccessFailure> {
        self.validate_configuration(binding)?;
        self.budget.reserve(kind, deadline).map(Some)
    }
    fn begin(
        &self,
        binding: &BindingRevision,
        kind: HdfsAcquisitionKind,
        account: ledger::OperationAccount,
        admission: Option<HdfsAcquisitionAdmission>,
    ) -> Result<HdfsDiscoveryBegin, HdfsAccessFailure> {
        self.validate_configuration(binding)?;
        let request = HdfsDiscoveryRequest::new(
            &binding.connection,
            &binding.revision,
            &binding.binding,
            kind,
            account,
            admission,
        )?
        .with_mount(
            &self.mount,
            &self.root,
            Some(self.current.clone()),
            self.scope.clone(),
        )?;
        self.registry.begin_hdfs_discovery(request)
    }
}

fn hdfs_binding(connection: &ConnectionProjection) -> Result<BindingRevision, HdfsAccessFailure> {
    let crate::application_settings::ConnectionAccessV1::Hdfs(access) = &connection.access else {
        return Err(HdfsAccessFailure::UnsupportedPath);
    };
    let config = access.config();
    let endpoint = config.namenode().endpoint();
    let host = endpoint.host();
    Ok(BindingRevision {
        connection: connection.connection_id.clone(),
        revision: connection.connection_revision.clone(),
        binding: connection.credential_binding_id.clone(),
        endpoint: if host.contains(':') {
            format!("hdfs://[{host}]:{}", endpoint.port())
        } else {
            format!("hdfs://{host}:{}", endpoint.port())
        },
        trust_epoch: 0,
    })
}

fn native_scope(generation: u64) -> Result<ScopeId, HdfsAccessFailure> {
    let mut nonce = [0; 16];
    getrandom::fill(&mut nonce).map_err(|_| HdfsAccessFailure::Entropy)?;
    if generation == 0 || nonce == [0; 16] {
        return Err(HdfsAccessFailure::Entropy);
    }
    Ok(ScopeId {
        root_generation: generation,
        authorization_nonce: nonce,
    })
}

#[allow(clippy::too_many_arguments)]
async fn native_runtime<R: BrowserMountAccess>(
    clock: Arc<dyn BrowserClock>,
    registry: &R,
    mount: &MountedRootProjection,
    connection: &ConnectionProjection,
    directory: DirectoryBinding,
    current: ControlArc<HdfsCurrentRoot>,
    account: ledger::RootAccount,
    mount_scope: HdfsMountScope,
) -> Result<
    (
        NativeRuntime,
        ControlArc<HdfsDiscoveryBudget>,
        BindingRevision,
        HdfsMountScope,
    ),
    HdfsAccessFailure,
> {
    let binding = hdfs_binding(connection)?;
    let crate::application_settings::MountedRootScopeV1::Hdfs(scope) = &mount.root else {
        return Err(HdfsAccessFailure::UnsupportedPath);
    };
    let root = scope.root();
    if !mount_scope.matches(
        &mount.mount_id,
        &binding.connection,
        &binding.revision,
        &binding.binding,
    ) || mount_scope.root() != root
    {
        return Err(HdfsAccessFailure::Authority);
    }
    // The authority adapter and all of its copied strings are paid before Arc
    // construction. NativeRuntime drops that Arc before the transferred permit.
    let payment = account
        .reserve_owned(
            std::mem::size_of::<ApplicationHdfsAuthority<R>>()
                + 2 * std::mem::size_of::<usize>()
                + mount.mount_id.len()
                + root.absolute_path().as_str().len(),
        )
        .map_err(|_| HdfsAccessFailure::Funding)?;
    let budget = ControlArc::new(
        registry
            .hdfs_discovery_budget(
                &binding.connection,
                &binding.revision,
                &binding.binding,
                &account,
            )
            .await?,
    );
    let host = registry.hdfs_discovery_runtime().await?;
    let authority = Arc::new(ApplicationHdfsAuthority {
        registry: registry.clone(),
        budget: budget.clone(),
        mount: mount.mount_id.clone(),
        root: root.clone(),
        current,
        scope: mount_scope.clone(),
    });
    let scope = native_scope(directory.mount_epoch.0)?;
    let runtime = NativeRuntime::for_application(
        clock,
        authority,
        binding.clone(),
        directory,
        scope,
        host,
        account,
        payment,
    )?;
    Ok((runtime, budget, binding, mount_scope))
}

impl ApplicationBrowser {
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn prepare_hdfs_source(
        self: &Arc<Self>,
        workbench: Arc<crate::Workbench>,
        document: BrowserDocument,
        root_id: String,
        gesture: bool,
        registry: &impl BrowserMountAccess,
        permit: &BrowserPreparationPermit,
        mount: MountedRootProjection,
        connection: ConnectionProjection,
    ) -> Result<(), BrowserCommandRefusal> {
        let crate::application_settings::MountedRootScopeV1::Hdfs(scope) = &mount.root else {
            return Err(unavailable(BrowserErrorCode::UnsupportedPath));
        };
        let path = scope.root().absolute_path().as_str();
        self.registry_configuration(
            connection.connection_revision.clone(),
            mount.root.clone(),
            0,
        );
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if state
                .hdfs_scope
                .as_ref()
                .is_some_and(|scope| !scope.is_current())
            {
                // Synchronous native Mount fencing catches A -> B -> A even
                // if an asynchronous registry notification observes only A.
                Self::configuration_changed_state(&mut state);
            }
        }
        if !self.needs_source(&document, &root_id, gesture) {
            return Ok(());
        }
        permit.check()?;
        let version = self.preparation_version();
        let recognition = match workbench.workspace().browser_source(&root_id) {
            Ok(crate::workspace_root::BrowserRootSource::Hdfs { recognition }) => recognition,
            _ => return Err(BrowserCommandRefusal::StaleDirectoryBinding),
        };
        let root = BrowserRootId(root_id.clone());
        let (root_generation, seed_context) = workbench
            .workspace()
            .hdfs_activation_context(&root_id)
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?;
        let previous = {
            let state = self
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            activation::context(&state, &root_id, root_generation, &connection, &mount)
        };
        let seed_context = seed_context.filter(|seed| {
            seed.scope.matches(
                &mount.mount_id,
                &connection.connection_id,
                &connection.connection_revision,
                &connection.credential_binding_id,
            ) && seed.scope.root() == scope.root()
        });
        let account = if let Some(previous) = &previous {
            previous.account.clone()
        } else if let Some(seed) = &seed_context {
            seed.account.clone()
        } else {
            ledger::HdfsAggregate::global().begin_root().map_err(|_| {
                refusal(super::super::policy::limited(
                    BrowserLimitReason::ResourceCapacity,
                ))
            })?
        };
        let mount_epoch = if let Some(previous) = &previous {
            previous.mount
        } else {
            MountAuthorityEpoch(next_id().map_err(refusal)?)
        };
        let directory = DirectoryBinding {
            owner: document.0.clone(),
            root: root.clone(),
            mount_epoch,
            directory_epoch: directory_epoch().map_err(refusal)?,
            locator: path.as_bytes().to_vec(),
            expected_identity: None,
        };
        let fence = HdfsCurrentRoot::new(&account, root_id.len(), || {
            let browser = Arc::downgrade(self);
            let owner = Arc::downgrade(&workbench);
            let root = root.clone();
            let document = document.clone();
            move || {
                let owner = owner.upgrade().ok_or(HdfsAccessFailure::Canceled)?;
                if !owner.hdfs_owner_current() {
                    return Err(HdfsAccessFailure::Canceled);
                }
                if owner.workspace().browser_root_generation(&root.0).ok() != Some(root_generation)
                {
                    return Err(HdfsAccessFailure::Authority);
                }
                let browser = browser.upgrade().ok_or(HdfsAccessFailure::Canceled)?;
                let state = browser
                    .state
                    .lock()
                    .map_err(|_| HdfsAccessFailure::Authority)?;
                current(&state, &document).map_err(|_| HdfsAccessFailure::Canceled)?;
                if state.root.as_ref() != Some(&root)
                    || state.preparation_version != version
                    || state.mount != mount_epoch
                    || state.rebinding
                {
                    return Err(HdfsAccessFailure::Authority);
                }
                Ok(())
            }
        })
        .map_err(|error| refusal(access_failure(error)))?;
        let original_scope = if let Some(previous) = &previous {
            previous.scope.clone()
        } else if let Some(seed) = &seed_context {
            seed.scope.clone()
        } else {
            registry
                .hdfs_mount_scope(&mount.mount_id, &connection.connection_revision, &account)
                .await
                .map_err(|error| refusal(access_failure(error)))?
        };
        let (runtime, budget, binding, mount_scope) = native_runtime(
            self.runtime.clock.clone(),
            registry,
            &mount,
            &connection,
            directory.clone(),
            fence,
            account.clone(),
            original_scope,
        )
        .await
        .map_err(|error| refusal(access_failure(error)))?;
        permit.check()?;
        if previous
            .as_ref()
            .is_some_and(|previous| !previous.scope.same(&mount_scope))
        {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        let prepared = if previous.is_none() {
            let open =
                workbench
                    .workspace()
                    .take_hdfs_activation(&root_id, root_generation, &mount_scope);
            Some(
                activation::HdfsActivationPreparation::new(
                    account,
                    document.0.window,
                    &root,
                    root_generation,
                    mount_epoch,
                    &binding,
                    mount_scope.clone(),
                    open,
                )
                .map_err(|error| refusal(access_failure(error)))?,
            )
        } else {
            None
        };
        let open_activation = previous
            .as_ref()
            .is_some_and(|previous| !previous.continuing)
            || prepared.as_ref().is_some_and(|prepared| prepared.is_open());
        let continued = previous
            .as_ref()
            .is_some_and(|previous| previous.continuing);
        let policy = self.runtime.scheduler.policy();
        let driver = HdfsDriver::new(
            Arc::new(runtime),
            Arc::new(BindingBudget::from_browser(
                binding.clone(),
                &BrowserPolicy::proposed_v1(policy.epoch),
            )),
            directory,
            CapabilityEpoch(0),
            policy.epoch,
        );
        let mut browser = StorageBrowser::with_scheduler(
            Arc::new(WakeDriver {
                driver: Arc::new(driver),
                wake: self.wake.clone(),
            }),
            self.runtime.clock.clone(),
            self.runtime.scheduler.clone(),
        )
        .map_err(refusal)?;
        browser.set_wake(self.wake.clone());
        browser.set_hdfs_budget(budget);
        browser
            .register_owner(document.0.clone())
            .map_err(refusal)?;
        browser
            .register_root(RootRegistration {
                window: document.0.window,
                root: root.clone(),
                mount_epoch,
                locator: path.as_bytes().to_vec(),
                binding: Some(binding.clone()),
                acquisition: BrowserLeaseAcquisition::FreshPerOperation,
                calibration: BrowserCalibrationMode::ExplicitAndManualOnly,
                activated: open_activation || continued,
            })
            .map_err(refusal)?;
        // Decide presentation before installing the new engine. A fresh D4
        // authorization may browse its new Binding with None; it must never
        // inherit the old generation's Direct gesture or leave a mixed summary.
        if workbench
            .workspace()
            .browser_root_generation(&root_id)
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?
            != root_generation
        {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        let remote = workbench
            .workspace()
            .current()
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?
            .filter(|root| root.root_id == root_id)
            .and_then(|root| root.remote)
            .filter(|remote| {
                remote.mount_id == mount.mount_id
                    && remote.transport
                        == crate::workspace_root::RemoteRootTransport::HdfsGssapiPrivacy
            })
            .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
        let same_binding = remote.connection_id == connection.connection_id
            && remote.connection_revision == connection.connection_revision;
        let original_file_open = match remote.file_open {
            crate::workspace_root::RemoteRootFileOpen::None => {
                crate::workspace_root::RemoteRootFileOpen::None
            }
            crate::workspace_root::RemoteRootFileOpen::Direct => {
                crate::workspace_root::RemoteRootFileOpen::Direct
            }
            _ => return Err(BrowserCommandRefusal::StaleDirectoryBinding),
        };
        let file_open = {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            current(&state, &document)?;
            if state.preparation_version != version || state.root.as_ref() != Some(&root) {
                return Err(BrowserCommandRefusal::StaleDirectoryBinding);
            }
            let file_open = if same_binding && !state.rebinding {
                original_file_open
            } else {
                crate::workspace_root::RemoteRootFileOpen::None
            };
            state.engine = Some(Engine::Hdfs(browser));
            state.engine_version = Some(version);
            state.mount = mount_epoch;
            state.binding = Some(binding.clone());
            state.hdfs_scope = Some(mount_scope);
            if let Some(prepared) = prepared {
                state.hdfs_prepared = Some(prepared);
            }
            state.mount_activation = open_activation;
            state.mounted_lease = None;
            state.local_handle = None;
            state.recognizer = Some(super::recognition::Recognizer::Hdfs(recognition));
            state.rebinding = false;
            state.subscriptions.clear();
            state.inner_sequence = 0;
            state.remote_root = Some(path.as_bytes().to_vec());
            file_open
        };
        workbench
            .workspace()
            .publish_browser_remote_presentation(
                &root_id,
                crate::workspace_root::RemoteRootFacts {
                    mount_id: mount.mount_id.clone(),
                    connection_id: connection.connection_id.clone(),
                    connection_name: connection.display_name.clone(),
                    connection_revision: connection.connection_revision.clone(),
                    transport: crate::workspace_root::RemoteRootTransport::HdfsGssapiPrivacy,
                    file_open,
                },
                mount.display_name.clone(),
                format!("{}{path}", binding.endpoint),
            )
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?;
        self.finish_preparation(&workbench, &root_id)
    }
}
