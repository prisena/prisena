use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures::stream::{self, BoxStream};
use futures::{StreamExt, TryStreamExt};
use object_store::path::Path;
use object_store::{
    CopyOptions, Error as StoreError, GetOptions, GetResult, ListResult, MultipartUpload,
    ObjectMeta, ObjectStore, PutMultipartOptions, PutOptions, PutPayload, PutResult,
    Result as StoreResult,
};

use crate::model::{HudiFailure, HudiOpenPolicy, ProviderInventoryAudit};

#[derive(Clone, Debug)]
pub(crate) struct RevisionedObject {
    pub meta: ObjectMeta,
    pub revision: String,
}

impl RevisionedObject {
    pub fn path(&self) -> String {
        self.meta.location.to_string()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ObjectInventory {
    pub objects: Vec<RevisionedObject>,
}

impl ObjectInventory {
    pub fn by_path(&self) -> BTreeMap<String, RevisionedObject> {
        self.objects
            .iter()
            .cloned()
            .map(|object| (object.path(), object))
            .collect()
    }
}

#[derive(Debug)]
pub(crate) struct ContainedReadOnlyStore {
    inner: Arc<dyn ObjectStore>,
    root: Path,
    root_string: String,
    expected: Option<Arc<BTreeMap<String, RevisionedObject>>>,
    reads: Mutex<Vec<String>>,
    mutation_attempts: AtomicU64,
}

impl ContainedReadOnlyStore {
    pub fn new(inner: Arc<dyn ObjectStore>, root: Path) -> Result<Self, HudiFailure> {
        let root_string = root.to_string();
        if root_string.is_empty() {
            return Err(HudiFailure::InvalidConfiguration {
                message: "contained Hudi object-store root must not be empty".to_string(),
            });
        }
        Ok(Self {
            inner,
            root,
            root_string,
            expected: None,
            reads: Mutex::new(Vec::new()),
            mutation_attempts: AtomicU64::new(0),
        })
    }

    pub fn guarded(&self, inventory: &ObjectInventory) -> Arc<Self> {
        Arc::new(Self {
            inner: self.inner.clone(),
            root: self.root.clone(),
            root_string: self.root_string.clone(),
            expected: Some(Arc::new(inventory.by_path())),
            reads: Mutex::new(Vec::new()),
            mutation_attempts: AtomicU64::new(0),
        })
    }

    fn contains(&self, path: &Path) -> bool {
        contained_by(&self.root_string, path)
    }

    fn require_path(&self, path: &Path) -> StoreResult<()> {
        if self.contains(path) {
            Ok(())
        } else {
            Err(store_error(HudiFailure::ContainmentViolation {
                path: path.to_string(),
            }))
        }
    }

    fn expected_object(&self, path: &Path) -> StoreResult<Option<&RevisionedObject>> {
        self.require_path(path)?;
        let Some(expected) = &self.expected else {
            return Ok(None);
        };
        Ok(expected.get(&path.to_string()))
    }

    fn observe(&self, operation: &str, path: &Path) {
        self.reads
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(format!("{operation}:{}", path));
    }

    fn deny<T>(&self, operation: &str) -> StoreResult<T> {
        self.mutation_attempts.fetch_add(1, Ordering::AcqRel);
        Err(store_error(HudiFailure::MutationDenied {
            operation: operation.to_string(),
        }))
    }

    pub async fn inventory(&self, policy: &HudiOpenPolicy) -> Result<ObjectInventory, HudiFailure> {
        let mut stream = self.inner.list(Some(&self.root));
        let capacity = usize::try_from(policy.max_objects).unwrap_or(usize::MAX);
        let mut metas = Vec::with_capacity(capacity.min(16_384));
        while let Some(meta) = stream.try_next().await.map_err(HudiFailure::upstream)? {
            check_bound(
                "objects",
                u64::try_from(metas.len() + 1).unwrap_or(u64::MAX),
                policy.max_objects,
            )?;
            if !self.contains(&meta.location) {
                return Err(HudiFailure::ContainmentViolation {
                    path: meta.location.to_string(),
                });
            }
            metas.push(meta);
        }
        metas.sort_by(|left, right| left.location.cmp(&right.location));
        let objects = metas
            .into_iter()
            .map(|meta| {
                let revision = revision(&meta)?;
                Ok(RevisionedObject { meta, revision })
            })
            .collect::<Result<Vec<_>, HudiFailure>>()?;
        let inventory_bytes = objects
            .iter()
            .try_fold(0_u64, |total, object| {
                let path_and_revision = u64::try_from(object.path().len())
                    .unwrap_or(u64::MAX)
                    .saturating_add(u64::try_from(object.revision.len()).unwrap_or(u64::MAX));
                total.checked_add(path_and_revision)
            })
            .ok_or_else(|| HudiFailure::BoundExceeded {
                axis: "inventoryBytes".to_string(),
                attempted: u64::MAX.to_string(),
                limit: policy.max_evidence_bytes.to_string(),
            })?;
        check_bound("inventoryBytes", inventory_bytes, policy.max_evidence_bytes)?;
        Ok(ObjectInventory { objects })
    }

    pub fn clear_ledger(&self) {
        self.reads
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        self.mutation_attempts.store(0, Ordering::Release);
    }

    pub async fn validate_expected_inventory(&self) -> Result<(), HudiFailure> {
        let expected = self
            .expected
            .as_ref()
            .ok_or_else(|| HudiFailure::InvalidConfiguration {
                message: "provider revision validation requires a frozen inventory".to_owned(),
            })?;
        let mut observed = BTreeMap::new();
        let mut stream = self.inner.list(Some(&self.root));
        while let Some(meta) = stream.try_next().await.map_err(HudiFailure::upstream)? {
            if !self.contains(&meta.location) {
                return Err(HudiFailure::ContainmentViolation {
                    path: meta.location.to_string(),
                });
            }
            if observed.len() >= expected.len() {
                return Err(HudiFailure::SourceDrift {
                    dimension: "providerInventory".to_owned(),
                    selected: expected.len().to_string(),
                    current: "more objects than the frozen inventory".to_owned(),
                });
            }
            let object = RevisionedObject {
                revision: revision(&meta)?,
                meta,
            };
            observed.insert(object.path(), object);
        }
        if observed.len() != expected.len() {
            return Err(HudiFailure::SourceDrift {
                dimension: "providerInventory".to_owned(),
                selected: expected.len().to_string(),
                current: observed.len().to_string(),
            });
        }
        for (path, expected_object) in expected.iter() {
            let current = observed.get(path).ok_or_else(|| HudiFailure::SourceDrift {
                dimension: "providerInventory".to_owned(),
                selected: path.clone(),
                current: "absent".to_owned(),
            })?;
            if current.revision != expected_object.revision
                || current.meta.size != expected_object.meta.size
            {
                return Err(HudiFailure::SourceDrift {
                    dimension: "objectRevision".to_owned(),
                    selected: format!("{}:{}", expected_object.revision, expected_object.meta.size),
                    current: format!("{}:{}", current.revision, current.meta.size),
                });
            }
        }
        Ok(())
    }

    pub fn root_string(&self) -> String {
        self.root_string.clone()
    }

    pub fn root_path(&self) -> Path {
        self.root.clone()
    }

    pub fn inventory_audit(&self, allowed: &BTreeSet<String>) -> ProviderInventoryAudit {
        let reads = self
            .reads
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let observed_paths: BTreeSet<String> = reads
            .iter()
            .filter_map(|event| {
                let (operation, path) = event.split_once(':')?;
                (operation == "get").then(|| path.to_string())
            })
            .collect();
        let unexpected_paths: Vec<String> = observed_paths.difference(allowed).cloned().collect();
        let mutations = self.mutation_attempts.load(Ordering::Acquire);
        ProviderInventoryAudit {
            observed_reads: reads.len().to_string(),
            unique_observed_objects: observed_paths.len().to_string(),
            unexpected_paths: unexpected_paths.clone(),
            mutation_attempts: mutations.to_string(),
            complete: unexpected_paths.is_empty() && mutations == 0,
        }
    }

    #[cfg(test)]
    pub fn mutation_attempts(&self) -> u64 {
        self.mutation_attempts.load(Ordering::Acquire)
    }
}

impl fmt::Display for ContainedReadOnlyStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "prisena-hudi-contained({})", self.root)
    }
}

#[async_trait]
impl ObjectStore for ContainedReadOnlyStore {
    async fn put_opts(
        &self,
        _location: &Path,
        _payload: PutPayload,
        _options: PutOptions,
    ) -> StoreResult<PutResult> {
        self.deny("put_opts")
    }

    async fn put_multipart_opts(
        &self,
        _location: &Path,
        _options: PutMultipartOptions,
    ) -> StoreResult<Box<dyn MultipartUpload>> {
        self.deny("put_multipart_opts")
    }

    async fn get_opts(&self, location: &Path, mut options: GetOptions) -> StoreResult<GetResult> {
        let expected = self.expected_object(location)?;
        if self.expected.is_some() && expected.is_none() {
            return Err(StoreError::NotFound {
                path: location.to_string(),
                source: "object was absent from the exact Open inventory".into(),
            });
        }
        if let Some(expected) = expected {
            if let Some(version) = &expected.meta.version {
                options.version = Some(version.clone());
            } else if let Some(e_tag) = &expected.meta.e_tag {
                options.if_match = Some(e_tag.clone());
            }
        }
        let result = self.inner.get_opts(location, options).await?;
        if let Some(expected) = expected {
            validate_revision(expected, &result.meta)?;
        }
        self.observe("get", location);
        Ok(result)
    }

    fn delete_stream(
        &self,
        _locations: BoxStream<'static, StoreResult<Path>>,
    ) -> BoxStream<'static, StoreResult<Path>> {
        self.mutation_attempts.fetch_add(1, Ordering::AcqRel);
        Box::pin(stream::once(async {
            Err(store_error(HudiFailure::MutationDenied {
                operation: "delete_stream".to_string(),
            }))
        }))
    }

    fn list(&self, prefix: Option<&Path>) -> BoxStream<'static, StoreResult<ObjectMeta>> {
        let effective = prefix.cloned().unwrap_or_else(|| self.root.clone());
        if let Err(error) = self.require_path(&effective) {
            return Box::pin(stream::once(async move { Err(error) }));
        }
        self.observe("list", &effective);
        if let Some(expected) = &self.expected {
            let metas = expected
                .values()
                .filter(|object| object.meta.location.prefix_matches(&effective))
                .map(|object| Ok(object.meta.clone()))
                .collect::<Vec<_>>();
            Box::pin(stream::iter(metas))
        } else {
            let root = self.root_string.clone();
            Box::pin(self.inner.list(Some(&effective)).map(move |result| {
                result.and_then(|meta| {
                    if contained_by(&root, &meta.location) {
                        Ok(meta)
                    } else {
                        Err(store_error(HudiFailure::ContainmentViolation {
                            path: meta.location.to_string(),
                        }))
                    }
                })
            }))
        }
    }

    async fn list_with_delimiter(&self, prefix: Option<&Path>) -> StoreResult<ListResult> {
        let effective = prefix.cloned().unwrap_or_else(|| self.root.clone());
        self.require_path(&effective)?;
        self.observe("listDelimiter", &effective);
        let Some(expected) = &self.expected else {
            let result = self.inner.list_with_delimiter(Some(&effective)).await?;
            for meta in &result.objects {
                self.require_path(&meta.location)?;
            }
            for prefix in &result.common_prefixes {
                self.require_path(prefix)?;
            }
            return Ok(result);
        };
        let mut objects = Vec::new();
        let mut prefixes = BTreeSet::new();
        for object in expected.values() {
            let Some(mut suffix) = object.meta.location.prefix_match(&effective) else {
                continue;
            };
            let Some(first) = suffix.next() else {
                continue;
            };
            if suffix.next().is_some() {
                prefixes.insert(effective.clone().join(first));
            } else {
                objects.push(object.meta.clone());
            }
        }
        Ok(ListResult {
            common_prefixes: prefixes.into_iter().collect(),
            objects,
        })
    }

    async fn copy_opts(&self, _from: &Path, _to: &Path, _options: CopyOptions) -> StoreResult<()> {
        self.deny("copy_opts")
    }
}

fn revision(meta: &ObjectMeta) -> Result<String, HudiFailure> {
    if let Some(version) = &meta.version {
        Ok(format!("version:{version}"))
    } else if let Some(e_tag) = &meta.e_tag {
        Ok(format!("etag:{e_tag}"))
    } else {
        Err(HudiFailure::UnstableObjectRevision {
            path: meta.location.to_string(),
        })
    }
}

fn contained_by(root: &str, path: &Path) -> bool {
    let candidate = path.to_string();
    candidate == root
        || candidate
            .strip_prefix(root)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

fn validate_revision(expected: &RevisionedObject, current: &ObjectMeta) -> StoreResult<()> {
    let current_revision = revision(current).map_err(store_error)?;
    if current_revision != expected.revision || current.size != expected.meta.size {
        return Err(store_error(HudiFailure::SourceDrift {
            dimension: "objectRevision".to_string(),
            selected: format!("{}:{}", expected.revision, expected.meta.size),
            current: format!("{current_revision}:{}", current.size),
        }));
    }
    Ok(())
}

fn store_error(error: HudiFailure) -> StoreError {
    StoreError::Generic {
        store: "prisena-hudi",
        source: Box::new(error),
    }
}

pub(crate) fn check_bound(axis: &str, attempted: u64, limit: u64) -> Result<(), HudiFailure> {
    if attempted > limit {
        Err(HudiFailure::BoundExceeded {
            axis: axis.to_string(),
            attempted: attempted.to_string(),
            limit: limit.to_string(),
        })
    } else {
        Ok(())
    }
}
