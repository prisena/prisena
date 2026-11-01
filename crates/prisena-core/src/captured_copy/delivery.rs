//! A captured copy sealed for its one delivery, and the fence that delivery
//! must pass (ADR-0242 items 3, 5 and 6; WP12d).
//!
//! `CapturedCopyDelivery` binds a copy's read-only twin to the provenance of
//! the same capture: it is formed only from the capture's sealed witness, is
//! not `Clone` and exposes no descriptor, and `DelegatedSource::captured_copy`
//! consumes it. `CapturedCopyDeliveryFence` carries the retained capture
//! authority, which must still be current and unrevoked whenever the copy is
//! about to be delivered; it never reaches the private wire.

use std::fmt;
use std::fs::File;
use std::sync::Arc;

use prisena_format_plugin_contract::captured_copy::CapturedCopyProvenance;
use prisena_format_plugin_host::captured_copy_descriptor_is_delivery_ready;

use crate::workspace_browser::contract::BindingRevision;

use super::failure::{CaptureDetail, CaptureFailure, CaptureFailureCode};
use super::provenance::provenance_of_sealed;
use super::witness::CaptureWitness;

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
    /// Seals one capture's twin for delivery. Only the copy store's seal
    /// calls it, after closing the copy's writable descriptor, with the
    /// witness of the same capture (WP12a; ADR-0242 item 6): it is private to
    /// the capture module, so no other code can pair a twin with a
    /// provenance. A refusal drops the twin, which frees the copy.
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
    use crate::captured_copy::{CaptureProtocol, CapturedCopy};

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
            CapturedCopyDelivery::seal(&copy.witness, twin(copy.content.bytes())).unwrap();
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
