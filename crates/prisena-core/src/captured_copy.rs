//! Host storage and lifetime for observational file copies (ADR-0242).

mod intent;
mod quota;
#[cfg(all(test, feature = "sftp"))]
mod stock;
mod store;

pub use intent::{CopyBindingCheck, CopyBindingStatus, CopyMount, copy_failure};
pub(crate) use intent::{CopyIntent, SealedCapture, copy_storage_failure};

use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use prisena_format_plugin_host::WorkerConnection;
use prisena_storage_access::StorageSessionKey;
use prisena_storage_access::capture::{CapturedFile, CopyDestination, CopyRefusal, CopyWriter};
use sha2::{Digest, Sha256};

use crate::source_authority::CopyAuthority;
use crate::workspace_browser::policy::captured_copy as policy;

use quota::{CaptureQuota, CaptureSlot, QuotaLease, QuotaLimits};
use store::{CaptureFile, CaptureStore, write_all_at};

pub(crate) struct CaptureService {
    store: CaptureStore,
    quota: CaptureQuota,
    epoch_copies: Mutex<EpochCopies>,
}

const MAX_EPOCH_COPIES: usize = 256;

#[derive(Default)]
struct EpochCopies {
    entries: Vec<EpochCopy>,
    watched: Vec<Weak<WorkerConnection>>,
}

struct EpochCopy {
    worker: Arc<WorkerConnection>,
    copy: Arc<CopyAuthority>,
}

pub(crate) type CopyProgress = Arc<dyn Fn(u64, Option<u64>) + Send + Sync>;

impl CaptureService {
    pub(crate) fn open() -> Result<Self, CopyRefusal> {
        let parent = CaptureStore::default_parent()?;
        Ok(Self {
            store: CaptureStore::open(&parent)?,
            quota: CaptureQuota::new(QuotaLimits::from_policy()),
            epoch_copies: Mutex::default(),
        })
    }

    pub(crate) fn destination(
        &self,
        key: &StorageSessionKey,
        resources: Arc<dyn Send + Sync>,
        progress: CopyProgress,
    ) -> Result<Arc<dyn CopyDestination>, CopyRefusal> {
        self.sweep_epoch_copies();
        let slot = self.quota.begin(key)?;
        self.quota.precheck(|| self.store.available_bytes())?;
        Ok(Arc::new(Destination {
            store: self.store.clone(),
            quota: self.quota.clone(),
            _slot: slot,
            _resources: resources,
            progress,
        }))
    }

    /// Keep the quota through submission and the original Worker's release,
    /// even when the Window or an unclaimed result loses its last alias.
    pub(crate) fn retain_for_worker(
        self: &Arc<Self>,
        worker: Arc<WorkerConnection>,
        copy: Arc<CopyAuthority>,
    ) -> Result<(), CopyRefusal> {
        self.sweep_epoch_copies();
        let mut held = self
            .epoch_copies
            .lock()
            .map_err(|_| CopyRefusal::StorageUnavailable)?;
        if held.entries.len() >= MAX_EPOCH_COPIES {
            return Err(CopyRefusal::Busy);
        }
        let epoch = Arc::downgrade(&worker);
        let watch = !held.watched.iter().any(|known| known.ptr_eq(&epoch));
        held.entries.push(EpochCopy {
            worker: Arc::clone(&worker),
            copy,
        });
        if watch {
            held.watched.push(epoch.clone());
        }
        drop(held);
        if watch {
            let service = Arc::downgrade(self);
            worker.on_retirement(move || {
                std::thread::spawn(move || {
                    let mut delay = Duration::from_millis(150);
                    while let Some(service) = service.upgrade() {
                        if service.finish_epoch(&epoch) {
                            break;
                        }
                        drop(service);
                        std::thread::sleep(delay);
                        delay = (delay * 2).min(Duration::from_secs(2));
                    }
                });
            });
        }
        Ok(())
    }

    pub(crate) fn sweep_epoch_copies(&self) {
        let mut held = self
            .epoch_copies
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        held.entries.retain(|entry| {
            if !entry.worker.is_live()
                && let Ok(_delivery) = entry.copy.delivery.try_lock()
            {
                entry.copy.withdraw_descriptor();
                entry.copy.release_quota_if_drained();
            }
            entry.copy.quota_live()
        });
        held.watched.retain(|epoch| epoch.strong_count() != 0);
    }

    fn finish_epoch(&self, worker: &Weak<WorkerConnection>) -> bool {
        self.sweep_epoch_copies();
        let mut held = self
            .epoch_copies
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if held
            .entries
            .iter()
            .any(|entry| std::ptr::eq(Arc::as_ptr(&entry.worker), worker.as_ptr()))
        {
            return false;
        }
        held.watched.retain(|epoch| !epoch.ptr_eq(worker));
        true
    }
}

struct Destination {
    store: CaptureStore,
    quota: CaptureQuota,
    _slot: CaptureSlot,
    _resources: Arc<dyn Send + Sync>,
    progress: CopyProgress,
}

impl CopyDestination for Destination {
    fn reserve(&self, bytes: u64) -> Result<Box<dyn CopyWriter>, CopyRefusal> {
        if bytes > policy::MAX_COPY_BYTES {
            return Err(CopyRefusal::SizeLimit);
        }
        let quota = self.quota.reserve(bytes, || self.store.available_bytes())?;
        Ok(Box::new(Writer {
            file: self.store.create_file()?,
            quota,
            expected: bytes,
            written: 0,
            digest: Sha256::new(),
        }))
    }

    fn progress(&self, written: u64, expected: Option<u64>) {
        (self.progress)(written, expected)
    }
}

struct Writer {
    file: CaptureFile,
    quota: QuotaLease,
    expected: u64,
    written: u64,
    digest: Sha256,
}

impl CopyWriter for Writer {
    fn append(&mut self, bytes: &[u8]) -> Result<(), CopyRefusal> {
        let written = self
            .written
            .checked_add(bytes.len() as u64)
            .filter(|written| *written <= self.expected)
            .ok_or(CopyRefusal::SizeLimit)?;
        let file = self.file.writer();
        write_all_at(&file, self.written, bytes, policy::MAX_WRITE_BYTES as usize).map_err(
            |error| {
                if error.raw_os_error() == Some(rustix::io::Errno::NOSPC.raw_os_error()) {
                    CopyRefusal::DiskSpace
                } else {
                    CopyRefusal::StorageUnavailable
                }
            },
        )?;
        self.digest.update(bytes);
        self.written = written;
        Ok(())
    }

    fn seal(mut self: Box<Self>, bytes: u64) -> Result<CapturedFile, CopyRefusal> {
        if self.written != bytes || bytes > self.expected {
            return Err(CopyRefusal::EarlyEnd);
        }
        let (descriptor, release_witness) = self.file.seal(bytes)?.into_parts();
        self.quota.seal(bytes);
        Ok(CapturedFile {
            descriptor,
            release_witness,
            size: bytes,
            sha256: self.digest.finalize().into(),
            quota: Arc::new(self.quota),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{FileExt, PermissionsExt};

    use super::*;

    fn key(conn: &str, revision: &str) -> StorageSessionKey {
        StorageSessionKey {
            connection_id: conn.to_owned(),
            credential_binding: "fixture-binding".into(),
            connection_revision: revision.to_owned(),
            trust_epoch: 1,
        }
    }

    #[test]
    fn incomplete_and_sealed_copies_keep_their_original_quota() {
        let directory = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        let service = CaptureService {
            store: CaptureStore::open(&directory.path().canonicalize().unwrap()).unwrap(),
            quota: CaptureQuota::new(QuotaLimits {
                process_bytes: 12,
                process_captures: 2,
                binding_captures: 1,
                free_space_floor: 0,
            }),
            epoch_copies: Mutex::default(),
        };
        let destination = service
            .destination(&key("one", "old"), Arc::new(()), Arc::new(|_, _| {}))
            .unwrap();
        assert!(matches!(
            service.destination(&key("one", "new"), Arc::new(()), Arc::new(|_, _| {})),
            Err(CopyRefusal::Busy)
        ));
        let mut partial = destination.reserve(7).unwrap();
        partial.append(b"late").unwrap();
        assert_eq!(service.quota.usage().live_bytes, 7);
        drop(partial);
        assert_eq!(service.quota.usage().live_bytes, 0);

        let mut completed = destination.reserve(6).unwrap();
        completed.append(b"par").unwrap();
        completed.append(b"que").unwrap();
        let copy = completed.seal(6).unwrap();
        assert!(
            prisena_format_plugin_host::captured_copy_descriptor_is_delivery_ready(
                &copy.descriptor,
                6
            )
        );
        let mut bytes = [0; 6];
        copy.descriptor.read_exact_at(&mut bytes, 0).unwrap();
        assert_eq!(&bytes, b"parque");
        assert_eq!(copy.sha256.as_slice(), Sha256::digest(bytes).as_slice());
        assert_eq!(service.quota.usage().unsealed_bytes, 0);
        drop(destination);
        assert_eq!(service.quota.usage().captures, 0);
        assert_eq!(service.quota.usage().live_bytes, 6);
        let retained_reader = copy.descriptor.try_clone().unwrap();
        let CapturedFile {
            descriptor,
            release_witness,
            quota,
            ..
        } = copy;
        drop(descriptor);
        let exclusive = rustix::fs::FlockOperation::NonBlockingLockExclusive;
        assert_eq!(
            rustix::fs::flock(&release_witness, exclusive),
            Err(rustix::io::Errno::WOULDBLOCK)
        );
        assert_eq!(service.quota.usage().live_bytes, 6);
        drop(retained_reader);
        rustix::fs::flock(&release_witness, exclusive).unwrap();
        drop(release_witness);
        drop(quota);
        assert_eq!(service.quota.usage().live_bytes, 0);
    }
}
