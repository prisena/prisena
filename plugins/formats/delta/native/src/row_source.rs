//! Finite Open-time source closure, separate from physical/provider admission.
use std::mem::size_of;

use prisena_capture::{CaptureReservation, CaptureRuntime, ResourceDelta};
use prisena_delta::{DeltaInspection, DeltaSourceCandidateRefusal};
use prisena_format_worker_runtime::{AdapterFailure, LocalSourceWitness};
use prisena_plugin_sdk::local_table::{TableInputCapture, TableMemberId};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy)]
pub(super) struct RowSourcePolicy {
    enabled: bool,
    normal_profile: bool,
}
impl RowSourcePolicy {
    #[cfg(test)]
    pub const METADATA_ONLY: Self = Self {
        enabled: false,
        normal_profile: false,
    };
    pub const LOCAL_ROWS: Self = Self {
        enabled: true,
        normal_profile: true,
    };
    #[cfg(feature = "test-support")]
    pub const STRICT_CANDIDATE: Self = Self {
        enabled: true,
        normal_profile: false,
    };
    pub fn requested(self) -> bool {
        self.enabled
    }
    pub fn normal_profile(self) -> bool {
        self.normal_profile
    }
    pub fn max_row_members(self) -> usize {
        if self.normal_profile { 32 } else { 0 }
    }
}

pub(super) struct BoundAdd {
    pub active_index: usize,
    pub id: TableMemberId,
}
#[derive(Clone, Copy)]
pub(super) enum RecipeBinding {
    Json(usize),
    CheckpointRoot(usize),
    CheckpointSidecar(usize),
    Hint,
}
pub(super) struct RecipeMember {
    pub binding: RecipeBinding,
    pub id: TableMemberId,
}
pub(super) struct BoundDv {
    pub active_index: usize,
    pub id: TableMemberId,
}
pub(super) struct BoundSources {
    pub adds: Vec<BoundAdd>,
    pub metadata: Vec<RecipeMember>,
    pub deletion_vectors: Vec<BoundDv>,
}
pub(super) enum RowSources {
    NotRequested,
    Unadmitted {
        _reason: DeltaSourceCandidateRefusal,
    },
    NativeUnadmitted(&'static str),
    Bound(BoundSources),
}

fn allocation() -> AdapterFailure {
    super::budget_failure(
        "row-source-storage",
        "Delta source-closure storage exceeds its admission.",
    )
}
fn extent<T>(count: usize) -> Result<u64, AdapterFailure> {
    count
        .checked_mul(size_of::<T>())
        .and_then(|bytes| u64::try_from(bytes).ok())
        .ok_or_else(allocation)
}

pub(super) struct PreparedSources {
    pub sources: BoundSources,
    payment: CaptureReservation,
}
impl PreparedSources {
    pub fn new(
        adds: usize,
        metadata: usize,
        runtime: &CaptureRuntime,
    ) -> Result<Self, AdapterFailure> {
        Self::with_deletion_vectors(adds, metadata, 0, runtime)
    }
    pub fn with_deletion_vectors(
        adds: usize,
        metadata: usize,
        dvs: usize,
        runtime: &CaptureRuntime,
    ) -> Result<Self, AdapterFailure> {
        let retained = extent::<BoundAdd>(adds)?
            .checked_add(extent::<RecipeMember>(metadata)?)
            .and_then(|n| n.checked_add(extent::<BoundDv>(dvs).ok()?))
            .ok_or_else(allocation)?;
        // This original Open's retained admission precedes both Vec constructors.
        // The Session's independent inline shell is paid separately at final audit.
        let payment = runtime
            .reserve(ResourceDelta::default().retained_bytes(retained))
            .map_err(super::capture_failure)?;
        let mut add_records = Vec::new();
        add_records
            .try_reserve_exact(adds)
            .map_err(|_| allocation())?;
        let mut metadata_records = Vec::new();
        metadata_records
            .try_reserve_exact(metadata)
            .map_err(|_| allocation())?;
        let mut dv_records = Vec::new();
        dv_records
            .try_reserve_exact(dvs)
            .map_err(|_| allocation())?;
        if add_records.capacity() != adds
            || metadata_records.capacity() != metadata
            || dv_records.capacity() != dvs
        {
            return Err(allocation());
        }
        Ok(Self {
            sources: BoundSources {
                adds: add_records,
                metadata: metadata_records,
                deletion_vectors: dv_records,
            },
            payment,
        })
    }
    pub fn push_metadata(&mut self, member: RecipeMember) -> Result<(), AdapterFailure> {
        if self.sources.metadata.len() == self.sources.metadata.capacity() {
            return Err(allocation());
        }
        self.sources.metadata.push(member);
        Ok(())
    }
    pub fn push_add(&mut self, add: BoundAdd) -> Result<(), AdapterFailure> {
        if self.sources.adds.len() == self.sources.adds.capacity() {
            return Err(allocation());
        }
        self.sources.adds.push(add);
        Ok(())
    }
    pub fn push_dv(&mut self, entry: BoundDv) -> Result<(), AdapterFailure> {
        if self.sources.deletion_vectors.len() == self.sources.deletion_vectors.capacity() {
            return Err(allocation());
        }
        self.sources.deletion_vectors.push(entry);
        Ok(())
    }
    pub fn finish(self) -> Result<RowSources, AdapterFailure> {
        self.payment.commit().map_err(super::capture_failure)?;
        Ok(RowSources::Bound(self.sources))
    }
}
impl RowSources {
    pub fn admitted(&self) -> bool {
        matches!(self, Self::Bound(_))
    }
    pub fn refusal(&self) -> Option<&'static str> {
        match self {
            Self::Bound(_) => None,
            Self::NotRequested => Some("This factory has no row-source policy."),
            Self::Unadmitted { .. } => {
                Some("The retained source is outside the bounded local Delta row profile.")
            }
            Self::NativeUnadmitted(reason) => Some(reason),
        }
    }
    /// Already committed original-capture contribution; final semantic payment
    /// subtracts this same independently measured extent, avoiding double charge.
    pub fn retained_dynamic_bytes(&self) -> Result<u64, AdapterFailure> {
        let Self::Bound(sources) = self else {
            return Ok(0);
        };
        extent::<BoundAdd>(sources.adds.capacity())?
            .checked_add(extent::<RecipeMember>(sources.metadata.capacity())?)
            .and_then(|n| {
                n.checked_add(extent::<BoundDv>(sources.deletion_vectors.capacity()).ok()?)
            })
            .ok_or_else(allocation)
    }
    pub fn revision(
        &self,
        metadata_revision: String,
        inspection: &DeltaInspection,
        capture: &TableInputCapture,
        mut check: impl FnMut() -> Result<(), AdapterFailure>,
    ) -> Result<String, AdapterFailure> {
        let Self::Bound(sources) = self else {
            return Ok(metadata_revision);
        };
        check()?;
        let mut hash = Sha256::new();
        hash.update(b"prisena-delta-held-source-closure-v1\0");
        super::input::hash_text(&mut hash, metadata_revision.as_bytes());
        hash.update(b"flat-scalar-string-partition-no-dv-v1\0");
        // Hints are retained Discovery inputs for a future recipe catalog;
        // changing a hint does not redefine the selected fixed-Version source.
        let required_metadata = sources
            .metadata
            .iter()
            .filter(|member| !matches!(member.binding, RecipeBinding::Hint))
            .count();
        hash.update((required_metadata as u64).to_le_bytes());
        for member in &sources.metadata {
            check()?;
            let (role, ordinal) = match member.binding {
                RecipeBinding::Json(index) => (0_u8, index),
                RecipeBinding::CheckpointRoot(index) => (1, index),
                RecipeBinding::CheckpointSidecar(index) => (2, index),
                RecipeBinding::Hint => continue,
            };
            hash.update([role]);
            hash.update((ordinal as u64).to_le_bytes());
            hash_witness(&mut hash, capture.member_witness(member.id)?);
        }
        hash.update((sources.adds.len() as u64).to_le_bytes());
        for bound in &sources.adds {
            check()?;
            let add = inspection
                .active_files
                .get(bound.active_index)
                .ok_or_else(|| {
                    AdapterFailure::new("deltaInvalidMetadata", "active-source-index")
                })?;
            super::input::hash_text(&mut hash, add.identity.path.as_bytes());
            super::input::hash_text(&mut hash, add.relative_path.as_bytes());
            hash.update(add.size.to_le_bytes());
            hash_witness(&mut hash, capture.member_witness(bound.id)?);
        }
        for entry in &sources.deletion_vectors {
            check()?;
            let add = inspection
                .active_files
                .get(entry.active_index)
                .ok_or_else(|| AdapterFailure::new("deltaInvalidMetadata", "DV-source-index"))?;
            if add.deletion_vector.is_none() {
                return Err(AdapterFailure::new(
                    "deltaInvalidMetadata",
                    "DV-source-descriptor",
                ));
            }
            hash.update(entry.active_index.to_le_bytes());
            hash_witness(&mut hash, capture.member_witness(entry.id)?);
        }
        check()?;
        Ok(format!("rev·delta-held-source-v1·{:x}", hash.finalize()))
    }
}
fn hash_witness(hash: &mut Sha256, witness: LocalSourceWitness) {
    super::input::hash_witness(hash, witness);
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_capture::{CaptureLimits, RetainedAudit};

    fn runtime(retained: u64) -> CaptureRuntime {
        CaptureRuntime::new(
            "row-source-layout-test",
            CaptureLimits {
                retained_bytes: retained,
                accounted_high_water_bytes: retained,
                metadata_source_read_bytes: 1,
                witnessed_subjects: 1,
                provider_paths: 1,
                opaque_handles: 1,
                deadline_millis: 10_000,
                max_blocking_tasks: 1,
                max_open_subjects: 1,
            },
        )
        .unwrap()
    }
    #[test]
    fn shallow_source_vectors_are_prior_paid_and_exactly_audited_on_the_original_capture() {
        let bytes = extent::<BoundAdd>(2).unwrap() + extent::<RecipeMember>(3).unwrap();
        let exact = runtime(bytes);
        let prepared = PreparedSources::new(2, 3, &exact).unwrap();
        assert_eq!(exact.progress().reserved_retained_bytes, bytes);
        assert_eq!(exact.progress().metadata_source_read_bytes, 0);
        let bound = prepared.finish().unwrap();
        assert_eq!(bound.retained_dynamic_bytes().unwrap(), bytes);
        assert_eq!(exact.progress().retained_bytes, bytes);
        exact
            .seal(RetainedAudit {
                retained_bytes: bytes,
                ..RetainedAudit::default()
            })
            .unwrap();
        let short = runtime(bytes - 1);
        assert!(PreparedSources::new(2, 3, &short).is_err());
        assert_eq!(short.progress().reserved_retained_bytes, 0);
        assert_eq!(short.progress().retained_bytes, 0);
    }
    #[test]
    fn source_vector_extent_overflow_and_unpublished_rollback_never_commit_a_partial_bill() {
        assert!(extent::<BoundAdd>(usize::MAX).is_err());
        let bytes = extent::<BoundAdd>(2).unwrap() + extent::<RecipeMember>(3).unwrap();
        let capture = runtime(bytes);
        drop(PreparedSources::new(2, 3, &capture).unwrap());
        assert_eq!(capture.progress().reserved_retained_bytes, 0);
        assert_eq!(capture.progress().retained_bytes, 0);
        capture.seal(RetainedAudit::default()).unwrap();
    }
}
