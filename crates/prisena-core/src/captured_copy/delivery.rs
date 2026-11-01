//! A captured copy sealed for its one delivery, and the fence that delivery
//! must pass (ADR-0242 items 3, 5 and 6; WP12d).
//!
//! `CapturedCopyDelivery` binds a copy's read-only twin to the provenance of
//! the same capture: it is formed only from the capture's sealed witness, is
//! not `Clone` and exposes no descriptor, and `DelegatedSource::captured_copy`
//! consumes it. `CapturedCopyDeliveryFence` carries the retained capture
//! authority, which must still be current and unrevoked whenever the copy is
//! about to be delivered; it never reaches the private wire.
//!
//! WP12f composes a delivery inside this module, once per sealed capture
//! (`CaptureReport::result`, a `CapturedCopy`):
//! 1. `content.into_delivery()` hands over the copy's read-only descriptor and
//!    its `QuotaLease` (WP12a);
//! 2. `CapturedCopyDelivery::seal(&witness, File::from(descriptor))` converts
//!    the witness (`provenance_of_sealed`) and checks the twin;
//! 3. the lease stays with the Session, outside the delivery, until the
//!    Worker's source-release acknowledgement or the epoch's end (B-R21);
//!    dropping the twin alone returns no quota.
//!
//! A refusal at step 2 drops the twin; the copy's blocks are freed when the
//! lease and the last descriptor are gone.

use std::fmt;
use std::fs::File;
use std::sync::Arc;

use prisena_format_plugin_contract::captured_copy::CapturedCopyProvenance;
use prisena_format_plugin_host::captured_copy_descriptor_is_delivery_ready;

use crate::workspace_browser::contract::BindingRevision;

use super::failure::{CaptureDetail, CaptureFailure, CaptureFailureCode};
use super::provenance::provenance_of_sealed;
use super::witness::CaptureWitness;

impl super::CapturedCopy {
    /// The one composition point for a completed Host capture. The quota
    /// remains separate from the descriptor so a Worker release, rather than
    /// an arbitrary source alias's last Drop, returns it (B-R21).
    pub(crate) fn into_host_delivery(
        self,
    ) -> Result<(CapturedCopyDelivery, super::QuotaLease, CaptureWitness), CaptureFailure> {
        let Self { content, witness } = self;
        let (descriptor, lease) = content.into_delivery().ok_or_else(|| {
            CaptureFailure::new(
                CaptureFailureCode::StorageUnavailable,
                CaptureDetail::TwinNotDeliverable,
            )
        })?;
        let delivery = CapturedCopyDelivery::seal(&witness, File::from(descriptor))?;
        Ok((delivery, lease, witness))
    }
}

/// One sealed capture's copy, ready for its one delivery.
///
/// Invariants (only `seal`, and in tests `for_tests`, construct one):
/// - the twin is a regular file with no name, opened read-only, exactly
///   `provenance.size` bytes long (`captured_copy_descriptor_is_delivery_ready`);
/// - `provenance` is `provenance_of_sealed` of the witness of the capture the
///   twin holds, and `digest` is that witness's SHA-256, equal to
///   `provenance.content_sha256`.
pub(crate) struct CapturedCopyDelivery {
    twin: File,
    provenance: CapturedCopyProvenance,
    digest: [u8; 32],
}

impl CapturedCopyDelivery {
    /// Seals one capture's twin for delivery: the read-only descriptor that
    /// `CapturedContent::into_delivery` hands over once the copy store's seal
    /// closed the copy's only writable descriptor, with the witness of the
    /// same `CapturedCopy` (WP12a; ADR-0242 item 6). It is private to the
    /// capture module, so no other code can pair a twin with a provenance;
    /// WP12f's composition lives here (see the module notes). A refusal
    /// drops the twin.
    pub(super) fn seal(witness: &CaptureWitness, twin: File) -> Result<Self, CaptureFailure> {
        let provenance = provenance_of_sealed(witness)?;
        Self::bind(twin, provenance, *witness.sha256())
    }

    /// A delivery of `twin` under a stated provenance, for tests only.
    #[cfg(test)]
    pub(crate) fn for_tests(
        twin: File,
        provenance: CapturedCopyProvenance,
    ) -> Result<Self, CaptureFailure> {
        provenance.validate().map_err(|error| {
            CaptureFailure::new(
                CaptureFailureCode::Protocol,
                CaptureDetail::Provenance(error),
            )
        })?;
        let digest = provenance.content_sha256;
        Self::bind(twin, provenance, digest)
    }

    fn bind(
        twin: File,
        provenance: CapturedCopyProvenance,
        digest: [u8; 32],
    ) -> Result<Self, CaptureFailure> {
        if digest != provenance.content_sha256
            || !captured_copy_descriptor_is_delivery_ready(&twin, provenance.size)
        {
            return Err(CaptureFailure::new(
                CaptureFailureCode::StorageUnavailable,
                CaptureDetail::TwinNotDeliverable,
            ));
        }
        Ok(Self {
            twin,
            provenance,
            digest,
        })
    }

    pub(crate) fn provenance(&self) -> &CapturedCopyProvenance {
        &self.provenance
    }

    /// The copy's content SHA-256, the Session's Revision (item 5).
    pub(crate) fn digest(&self) -> &[u8; 32] {
        &self.digest
    }

    /// The twin and its provenance. Only `DelegatedSource::captured_copy`
    /// takes a delivery apart, keeping the twin for its one dispatch.
    pub(crate) fn into_parts(self) -> (File, CapturedCopyProvenance) {
        (self.twin, self.provenance)
    }
}

// A twin's descriptor and its server location stay out of diagnostics.
impl fmt::Debug for CapturedCopyDelivery {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CapturedCopyDelivery([REDACTED])")
    }
}

/// What the Host now knows of a copy's retained capture authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum CaptureAuthorityState {
    /// The Connection, Revision, Binding and trust epoch are the ones the
    /// copy was captured under, and nothing revoked them.
    Current,
    /// The Connection or its Revision was revoked or deleted.
    Revoked,
    /// The Connection, Revision, Binding or trust epoch changed: open again
    /// from the current Root.
    Changed,
}

/// The Host's answer for a retained capture authority. WP12f implements it
/// over the Connection registry and the Host's revocations; it is Host-only
/// and never crosses to a Worker or the WebView.
pub(crate) trait CaptureAuthorityOracle: Send + Sync {
    fn state(&self, retained: &BindingRevision) -> CaptureAuthorityState;
}

/// A captured copy's delivery fence (ADR-0242 item 3): delivery requires the
/// Connection, Revision, Binding and trust epoch the copy was captured under
/// to be still current and unrevoked. `DelegatedSource` asks it before the
/// twin leaves its slot and frees the copy on a refusal; a delivered copy no
/// longer consults it, so a published copy stays readable after a revocation.
pub(crate) struct CapturedCopyDeliveryFence {
    retained: BindingRevision,
    oracle: Arc<dyn CaptureAuthorityOracle>,
}

impl CapturedCopyDeliveryFence {
    /// The fence of a copy captured under `retained` (its capture request's
    /// Binding).
    pub(crate) fn new(retained: BindingRevision, oracle: Arc<dyn CaptureAuthorityOracle>) -> Self {
        Self { retained, oracle }
    }

    pub(crate) fn retained(&self) -> &BindingRevision {
        &self.retained
    }

    pub(crate) fn state(&self) -> CaptureAuthorityState {
        self.oracle.state(&self.retained)
    }
}

impl fmt::Debug for CapturedCopyDeliveryFence {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CapturedCopyDeliveryFence([REDACTED])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::captured_copy::tests_support::{
        FakeRemote, FakeScript, FakeTransport, Harness, test_binding, test_limits, test_request,
    };
    use crate::captured_copy::{
        CaptureAdmission, CaptureProtocol, CaptureQuota, CaptureStore, CapturedCopy, QuotaLimits,
        capture,
    };

    async fn sealed(bytes: &[u8]) -> CapturedCopy {
        let transport = FakeTransport::new(
            CaptureProtocol::Sftp,
            FakeRemote::file(bytes),
            FakeScript::default(),
        );
        let request = test_request(
            CaptureProtocol::Sftp,
            b"orders.parquet",
            test_limits(),
            None,
        );
        Harness::new(&transport, request)
            .run(&transport)
            .await
            .result
            .expect("the fake capture seals")
    }

    /// A twin as the copy store leaves it: the bytes written through a
    /// writable descriptor that is closed, read through an unnamed twin.
    fn twin(bytes: &[u8]) -> File {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("copy");
        std::fs::write(&path, bytes).unwrap();
        let twin = File::open(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        twin
    }

    /// F2: a delivery is the sealed capture's own provenance and digest
    /// beside an unnamed, read-only twin of the sealed length.
    #[tokio::test]
    async fn a_delivery_binds_a_sealed_capture_to_its_twin() {
        let bytes = b"captured orders";
        let copy = sealed(bytes).await;
        let delivery =
            CapturedCopyDelivery::seal(&copy.witness, twin(&copy.content.bytes())).unwrap();
        assert_eq!(
            delivery.provenance(),
            &provenance_of_sealed(&copy.witness).unwrap()
        );
        assert_eq!(delivery.digest(), copy.witness.sha256());
        assert_eq!(format!("{delivery:?}"), "CapturedCopyDelivery([REDACTED])");
        let (delivered, provenance) = delivery.into_parts();
        assert_eq!(delivered.metadata().unwrap().len(), bytes.len() as u64);
        assert_eq!(provenance.content_revision(), copy.witness.revision());

        let directory = tempfile::tempdir().unwrap();
        let named_path = directory.path().join("named");
        std::fs::write(&named_path, bytes).unwrap();
        let writable_path = directory.path().join("writable");
        std::fs::write(&writable_path, bytes).unwrap();
        let writable = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&writable_path)
            .unwrap();
        std::fs::remove_file(&writable_path).unwrap();
        for refused in [
            File::open(&named_path).unwrap(),
            writable,
            twin(b"captured orders, longer"),
            File::open(directory.path()).unwrap(),
        ] {
            let failure = CapturedCopyDelivery::seal(&copy.witness, refused).unwrap_err();
            assert_eq!(failure.code(), CaptureFailureCode::StorageUnavailable);
            assert_eq!(failure.detail(), CaptureDetail::TwinNotDeliverable);
        }
    }

    /// A canonical, private temporary parent, as the copy store requires.
    fn private_parent() -> (tempfile::TempDir, std::path::PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir()
            .expect("temporary directory");
        let path = directory.path().canonicalize().expect("canonical path");
        (directory, path)
    }

    /// WP12a phase 2 meets WP12d: a copy sealed through the copy store is
    /// what a delivery takes. This is the composition WP12f performs (see
    /// the module notes): the store's read-only descriptor (opened
    /// `O_NONBLOCK`, unlinked, exactly the sealed length) passes the twin
    /// check, and the quota stays with the lease, not the twin.
    #[tokio::test]
    async fn a_store_sealed_copy_is_what_its_delivery_takes() {
        use std::os::unix::fs::FileExt;
        let (_guard, parent) = private_parent();
        let store = CaptureStore::open(&parent).expect("store");
        let quota = CaptureQuota::new(QuotaLimits {
            process_bytes: 1024 * 1024,
            process_captures: 2,
            binding_captures: 1,
            free_space_floor: 0,
        });
        let bytes: Vec<u8> = (0..70_000).map(|index| (index * 13 + 5) as u8).collect();
        let transport = FakeTransport::new(
            CaptureProtocol::Sftp,
            FakeRemote::file(&bytes),
            FakeScript {
                chunk: 4096,
                ..FakeScript::default()
            },
        );
        let request = test_request(
            CaptureProtocol::Sftp,
            b"orders.parquet",
            test_limits(),
            None,
        );
        let harness = Harness::new(&transport, request.clone());
        let admission = CaptureAdmission::with_store(&request, store, quota.clone(), None)
            .await
            .expect("staged");
        let CapturedCopy { content, witness } = capture(
            &transport,
            request,
            harness.control.clone(),
            Arc::clone(&harness.authority),
            admission,
        )
        .await
        .result
        .expect("the file-backed capture seals");

        let (descriptor, lease) = content.into_delivery().expect("a file-backed copy");
        let delivery = CapturedCopyDelivery::seal(&witness, File::from(descriptor))
            .expect("the store's twin is deliverable");
        assert_eq!(
            delivery.provenance(),
            &provenance_of_sealed(&witness).unwrap()
        );
        assert_eq!(delivery.digest(), witness.sha256());
        let (twin, provenance) = delivery.into_parts();
        assert_eq!(provenance.size, bytes.len() as u64);
        assert_eq!(provenance.content_revision(), witness.revision());
        let mut read = vec![0; bytes.len()];
        twin.read_exact_at(&mut read, 0).unwrap();
        assert_eq!(read, bytes);
        assert!(twin.write_at(b"x", 0).is_err());
        drop(twin);
        assert_eq!(
            quota.usage().live_bytes,
            bytes.len() as u64,
            "the lease, not the twin, holds the quota"
        );
        drop(lease);
        assert_eq!(quota.usage().live_bytes, 0);
    }

    /// The test constructor holds a stated provenance to the same rules.
    #[test]
    fn a_test_delivery_needs_a_valid_provenance_and_a_matching_twin() {
        use prisena_format_plugin_contract::captured_copy::{
            CapturedCopyCheck, CapturedCopyLengthBasis, CapturedCopyModifiedTime,
            CapturedCopyProtocol, CapturedCopyTimePrecision,
        };
        let provenance = CapturedCopyProvenance {
            protocol: CapturedCopyProtocol::Sftp,
            endpoint_display: "sftp://files.example:2222".into(),
            path_display: "sftp://files.example:2222/data/orders.parquet".into(),
            size: 4,
            content_sha256: [1; 32],
            server_modified: CapturedCopyModifiedTime {
                unix_seconds: 1_793_000_000,
                nanoseconds: 0,
                precision: CapturedCopyTimePrecision::Seconds,
            },
            capture_started_unix_millis: 1,
            capture_completed_unix_millis: 2,
            checks: vec![
                CapturedCopyCheck::SizeAndModifiedTimeUnchanged,
                CapturedCopyCheck::OpenHandleAgreed,
                CapturedCopyCheck::EndOfFileAtSize,
            ],
            length_basis: CapturedCopyLengthBasis::Exact,
        };
        let delivery = CapturedCopyDelivery::for_tests(twin(b"copy"), provenance.clone()).unwrap();
        assert_eq!(delivery.digest(), &[1; 32]);
        let local = CapturedCopyProvenance {
            path_display: "/private/var/folders/xy/T/copy".into(),
            ..provenance.clone()
        };
        assert_eq!(
            CapturedCopyDelivery::for_tests(twin(b"copy"), local)
                .unwrap_err()
                .detail(),
            CaptureDetail::Provenance(
                prisena_format_plugin_contract::captured_copy::CapturedCopyProvenanceError::PathDisplay
            )
        );
        assert_eq!(
            CapturedCopyDelivery::for_tests(twin(b"copy!"), provenance)
                .unwrap_err()
                .detail(),
            CaptureDetail::TwinNotDeliverable
        );
    }

    struct Answer(CaptureAuthorityState);

    impl CaptureAuthorityOracle for Answer {
        fn state(&self, retained: &BindingRevision) -> CaptureAuthorityState {
            assert_eq!(retained, &test_binding(CaptureProtocol::Ftps));
            self.0
        }
    }

    /// F3: the fence asks the Host about exactly the retained authority.
    #[test]
    fn a_fence_asks_about_its_retained_capture_authority() {
        for state in [
            CaptureAuthorityState::Current,
            CaptureAuthorityState::Revoked,
            CaptureAuthorityState::Changed,
        ] {
            let fence = CapturedCopyDeliveryFence::new(
                test_binding(CaptureProtocol::Ftps),
                Arc::new(Answer(state)),
            );
            assert_eq!(fence.state(), state);
            assert_eq!(fence.retained(), &test_binding(CaptureProtocol::Ftps));
            assert_eq!(
                format!("{fence:?}"),
                "CapturedCopyDeliveryFence([REDACTED])"
            );
        }
    }
}
