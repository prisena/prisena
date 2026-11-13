//! Common scheduler projection over the original ordinary BTreeMap and the
//! SAME existing intrusive prejob Nodes. Native records never enter the tree.
use super::JobRecord;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct JobStore {
    ordinary: BTreeMap<String, JobRecord>,
    pub(super) native_prejobs: crate::source_metadata::PendingPredecodedOpens,
}
impl JobStore {
    #[cfg(test)]
    pub(super) fn test_ordinary_len(&self) -> usize {
        self.ordinary.len()
    }
    pub(super) fn get(&self, id: &str) -> Option<&JobRecord> {
        self.ordinary
            .get(id)
            .or_else(|| self.native_prejobs.job(id))
    }
    pub(super) fn get_mut(&mut self, id: &str) -> Option<&mut JobRecord> {
        if self.ordinary.contains_key(id) {
            return self.ordinary.get_mut(id);
        }
        self.native_prejobs.job_mut(id)
    }
    pub(super) fn contains_key(&self, id: &str) -> bool {
        self.get(id).is_some()
    }
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.ordinary.len() + self.native_prejobs.jobs().count()
    }
    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.ordinary.is_empty() && self.native_prejobs.jobs().next().is_none()
    }
    /// Concrete no-heap lexicographic merge; the accepted Nodes retain their
    /// lexicographic order inside the same list as pending preparations.
    pub(super) fn iter(&self) -> impl Iterator<Item = (&String, &JobRecord)> {
        let mut ordinary = self.ordinary.iter().peekable();
        let mut native = self.native_prejobs.jobs().peekable();
        std::iter::from_fn(move || {
            let take_native = match (ordinary.peek(), native.peek()) {
                (_, None) => false,
                (None, Some(_)) => true,
                (Some((left, _)), Some(right)) => *left > right.native_store_id(),
            };
            if take_native {
                native
                    .next()
                    .map(|record| (record.native_store_id(), record))
            } else {
                ordinary.next()
            }
        })
    }
    pub(super) fn values(&self) -> impl Iterator<Item = &JobRecord> {
        self.iter().map(|(_, job)| job)
    }
    pub(super) fn values_mut(&mut self) -> impl Iterator<Item = &mut JobRecord> {
        let mut ordinary = self.ordinary.values_mut().peekable();
        let mut native = self.native_prejobs.jobs_mut().peekable();
        std::iter::from_fn(move || {
            let take_native = match (ordinary.peek(), native.peek()) {
                (_, None) => false,
                (None, Some(_)) => true,
                (Some(left), Some(right)) => left.native_store_id() > right.native_store_id(),
            };
            if take_native {
                native.next()
            } else {
                ordinary.next()
            }
        })
    }
    /// Actual native admission has already paid the record's owned children.
    /// This only moves it into the original-paid SAME Node, without a key
    /// clone, BTree node allocation, replacement Box or another registry.
    pub(super) fn insert(
        &mut self,
        id: String,
        record: JobRecord,
    ) -> Result<(), crate::source_metadata::NativeStoreError> {
        if record.native_store_event_original().is_some() {
            if id != *record.native_store_id() || self.ordinary.contains_key(&id) {
                if let Some(original) = record.native_store_original() {
                    original.poison_account();
                }
                drop(record);
                return Err(crate::source_metadata::NativeStoreError);
            }
            self.native_prejobs.install_job(record)
        } else {
            if self.contains_key(&id) {
                if let Some(original) = record.native_store_original() {
                    original.poison_account();
                }
                drop(record);
                return Err(crate::source_metadata::NativeStoreError);
            }
            self.ordinary.insert(id, record);
            Ok(())
        }
    }
    /// Native admission already owns the record ID. Do not allocate a second
    /// key String merely to move the SAME prejob Box into its accepted order.
    pub(super) fn insert_native(
        &mut self,
        record: JobRecord,
    ) -> Result<(), crate::source_metadata::NativeStoreError> {
        if record.native_store_event_original().is_none()
            || self.ordinary.contains_key(record.native_store_id())
        {
            if let Some(original) = record.native_store_original() {
                original.poison_account();
            }
            return Err(crate::source_metadata::NativeStoreError);
        }
        self.native_prejobs.install_job(record)
    }
    pub(super) fn remove(&mut self, id: &str) -> Option<JobRecord> {
        self.ordinary
            .remove(id)
            .or_else(|| self.native_prejobs.remove_job(id))
    }
}
#[cfg(test)]
impl std::ops::Index<&String> for JobStore {
    type Output = JobRecord;
    fn index(&self, index: &String) -> &Self::Output {
        self.get(index).expect("test Job record")
    }
}
