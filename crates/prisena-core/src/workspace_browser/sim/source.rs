//! One simulated source: a namespace whose native order matches the
//! profile's declared comparator, and the fake Driver serving it.

use super::driver::encode_locator;
use super::namespace::Resolution;
use crate::workspace_browser::contract::{
    CrossOperationIdentity, MountAuthorityEpoch, NativeObjectIdentity, Tick,
};
use crate::workspace_browser::wire::BrowserRootId;

use std::sync::Arc;

use crate::workspace_browser::contract::{
    CountAndBytes, DirectoryBinding, EnumerationStart, NameBindingProbe, NameBindingProbeBatch,
    NamespaceWork, NativeOwner, NativeScope, ObservationGeneration, OperationPurpose,
    PreparationRequest, ProbeLimits, RawKey, RawName,
};
use crate::workspace_browser::wire::{BrowserFacet, MAX_BROWSER_RAW_NAME_BYTES};

use super::driver::{SimContinuation, SimDriver};
use super::env::{SimEnv, sim_owner};
use super::namespace::{LookupBehavior, NativeOrder, SimNamespace};
use super::profile::{SimMechanics, SimSourceProfile};
use super::run::{OperationRun, RunAccounts, RunPlan, run_operation};

/// Probe batch limits for tests (fixture values, not D8 selections).
pub(crate) fn sim_probe_limits() -> ProbeLimits {
    ProbeLimits {
        per_operation: CountAndBytes {
            count: 64,
            bytes: 1 << 20,
        },
    }
}

#[derive(Clone)]
pub(crate) struct SimSource {
    pub env: SimEnv,
    pub namespace: SimNamespace,
    pub driver: Arc<SimDriver>,
}

impl SimSource {
    /// S3 → object store in unsigned order; HDFS → signed order; the rest a
    /// seeded hash order (no global name order). `lookup` is the volume's
    /// actual behavior for filesystem-like sources.
    pub(crate) fn new(env: &SimEnv, profile: SimSourceProfile, lookup: LookupBehavior) -> Self {
        let clock = env.clock();
        let namespace = match profile.mechanics {
            SimMechanics::Token => SimNamespace::object_store(clock, NativeOrder::Utf8Unsigned),
            SimMechanics::Range => {
                SimNamespace::filesystem(clock, NativeOrder::JavaSigned, LookupBehavior::ByteExact)
            }
            SimMechanics::Handle | SimMechanics::Stream => SimNamespace::filesystem(
                clock,
                NativeOrder::Hashed {
                    seed: env.seed() ^ 0x4841_5348,
                },
                lookup,
            ),
        };
        let driver = Arc::new(SimDriver::new(env, &namespace, profile));
        Self {
            env: env.clone(),
            namespace,
            driver,
        }
    }

    pub(crate) fn owner(&self) -> NativeOwner {
        sim_owner(1, 1)
    }

    /// A fresh binding of `path` (empty: the Root) for the default owner.
    pub(crate) fn bind(&self, path: &[Vec<u8>]) -> DirectoryBinding {
        self.binding(self.owner(), "root", path)
    }

    /// A fresh binding of `path` (the Root when empty) under a new epoch.
    pub(crate) fn binding(
        &self,
        owner: NativeOwner,
        root: &str,
        path: &[Vec<u8>],
    ) -> DirectoryBinding {
        DirectoryBinding {
            expected_identity: match self.namespace.resolve(path) {
                Resolution::Directory(object) => {
                    let (device, born) = self
                        .namespace
                        .directory_facts(object)
                        .unwrap_or((0, Tick(0)));
                    match self.driver.profile().traits.identity.value {
                        Some(CrossOperationIdentity::HdfsFileId) => {
                            Some(NativeObjectIdentity::Hdfs { file_id: object.0 })
                        }
                        Some(CrossOperationIdentity::DevInoBirthtime) => {
                            Some(NativeObjectIdentity::Local {
                                device,
                                inode: object.get(),
                                birth_seconds: (born.0 / 1000) as i64,
                                birth_nanos: ((born.0 % 1000) * 1_000_000) as u32,
                            })
                        }
                        _ => None,
                    }
                }
                _ => None,
            },
            owner,
            root: BrowserRootId(root.into()),
            mount_epoch: MountAuthorityEpoch(1),
            directory_epoch: self.env.next_directory_epoch(),
            locator: encode_locator(path),
        }
    }

    pub(crate) fn child_binding(
        &self,
        parent: &DirectoryBinding,
        entry: &crate::workspace_browser::contract::NativeEntry,
    ) -> Option<DirectoryBinding> {
        use crate::workspace_browser::contract::NamespaceDriver;
        Some(DirectoryBinding {
            locator: self.driver.child_locator(parent, entry).ok()?.into_bytes(),
            directory_epoch: self.env.next_directory_epoch(),
            expected_identity: entry.identity.clone(),
            ..parent.clone()
        })
    }
    pub(crate) fn listing_request(&self, binding: &DirectoryBinding) -> PreparationRequest {
        self.driver.request(
            binding,
            NativeScope::Directory,
            OperationPurpose::InitialEnumeration,
        )
    }

    pub(crate) async fn run(
        &self,
        request: PreparationRequest,
        work: NamespaceWork<SimContinuation>,
        plan: &RunPlan,
    ) -> OperationRun<SimContinuation> {
        let authority = self.env.authority();
        run_operation(
            self.driver.as_ref(),
            self.env.clock(),
            authority.clone(),
            Some(RunAccounts {
                authority: &authority,
                ledger: self.env.ledger(),
            }),
            request,
            work,
            plan,
        )
        .await
    }

    /// Lists `binding` from the beginning.
    pub(crate) async fn list(
        &self,
        binding: &DirectoryBinding,
        plan: &RunPlan,
    ) -> OperationRun<SimContinuation> {
        let request = self.listing_request(binding);
        self.run(
            request,
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            plan,
        )
        .await
    }

    /// Probes exact raw names of `binding` with the profile's declared kind.
    pub(crate) async fn probe(
        &self,
        binding: &DirectoryBinding,
        names: &[&[u8]],
        expected: ObservationGeneration,
        plan: &RunPlan,
    ) -> OperationRun<SimContinuation> {
        let kind = self
            .driver
            .profile()
            .probe_kind()
            .expect("probe() needs a source with name probes");
        let probes = names
            .iter()
            .map(|name| NameBindingProbe {
                directory: binding.clone(),
                key: RawKey {
                    name: RawName::new(name.to_vec(), MAX_BROWSER_RAW_NAME_BYTES)
                        .expect("probe names are bounded"),
                    comparator: self.driver.profile().comparator(),
                    facet: if self.driver.profile().mechanics == SimMechanics::Token {
                        BrowserFacet::Object
                    } else {
                        BrowserFacet::Name
                    },
                },
                kind,
                expected_observation: expected,
            })
            .collect();
        let batch = NameBindingProbeBatch::new(probes, sim_probe_limits())
            .expect("probe fixtures fit the probe limits");
        let request = self
            .driver
            .request(binding, batch.scope(), OperationPurpose::Probe);
        self.run(request, NamespaceWork::Probes(batch), plan).await
    }
}
