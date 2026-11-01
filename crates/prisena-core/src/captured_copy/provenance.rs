//! From a sealed capture to the provenance its Worker receives (ADR-0242
//! items 4, 5, 7 and 9; WP12d).
//!
//! The private wire states a copy's provenance as the contract's
//! `CapturedCopyProvenance`, whose rules are stricter than what the kernel
//! needs to seal: a modified time a copy can state (seconds or finer, SFTP v3
//! whole seconds in 32 bits), SFTP's exact size, and a fixed check vocabulary.
//! Two functions keep the two sides in step:
//!
//! - `representable_before_transfer` applies the contract's per-protocol
//!   rules to an observation. The admission calls it beside the profile
//!   check, before any data byte, so every capture the kernel admits can
//!   state its provenance (item 7: "every refusal below happens before any
//!   data byte is read").
//! - `provenance_of_sealed` is the only production path from a sealed
//!   witness to a provenance. Its check mapping is many-to-one and needs
//!   every kernel check behind each contract check.

use prisena_format_plugin_contract::captured_copy::{
    CapturedCopyCheck, CapturedCopyLengthBasis, CapturedCopyModifiedTime, CapturedCopyProtocol,
    CapturedCopyProvenance, CapturedCopyTimePrecision, optional_checks, required_checks,
    validate_length_basis, validate_server_modified,
};

use crate::workspace_browser::wire::{BrowserModifiedTime, BrowserTimePrecision};

use super::CaptureProtocol;
use super::failure::{AdmissionRefusal, CaptureDetail, CaptureFailure, CaptureFailureCode};
use super::witness::{
    CaptureCheck, CaptureChecks, CaptureObservation, CaptureWitness, LengthBasis, SizeBasis,
    UniqueCheck,
};

/// The contract's name for a kernel protocol.
pub(crate) const fn contract_protocol(protocol: CaptureProtocol) -> CapturedCopyProtocol {
    match protocol {
        CaptureProtocol::Sftp => CapturedCopyProtocol::Sftp,
        CaptureProtocol::Ftps => CapturedCopyProtocol::Ftps,
    }
}

/// Each contract check and the kernel checks it stands for, per protocol.
/// The mapping is many-to-one: a contract check is stated only when every
/// kernel check behind it passed. Together the sources are exactly the
/// kernel's required set (`CaptureChecks::required`), so `HandleClosed`,
/// `BinaryType`, `SizeWhenOffered` and `PinnedDataChannel` are preconditions
/// of the check they sit under even though the contract names none of them.
/// FTPS's optional `UniqueFactUnchanged` comes from `UniqueCheck::Matched`.
pub(crate) const CHECK_SOURCES: &[(CaptureProtocol, CapturedCopyCheck, &[CaptureCheck])] = &[
    (
        CaptureProtocol::Sftp,
        CapturedCopyCheck::SizeAndModifiedTimeUnchanged,
        &[CaptureCheck::NameBefore, CaptureCheck::NameAfter],
    ),
    (
        CaptureProtocol::Sftp,
        CapturedCopyCheck::OpenHandleAgreed,
        &[
            CaptureCheck::HandleBefore,
            CaptureCheck::PeriodicHandle,
            CaptureCheck::HandleAfter,
            CaptureCheck::HandleClosed,
        ],
    ),
    (
        CaptureProtocol::Sftp,
        CapturedCopyCheck::EndOfFileAtSize,
        &[CaptureCheck::EndOfFileAtSize],
    ),
    (
        CaptureProtocol::Ftps,
        CapturedCopyCheck::SizeAndModifiedTimeUnchanged,
        &[CaptureCheck::NameBefore, CaptureCheck::NameAfter],
    ),
    (
        CaptureProtocol::Ftps,
        CapturedCopyCheck::AuthenticatedStreamEnd,
        &[
            CaptureCheck::BinaryType,
            CaptureCheck::SizeWhenOffered,
            CaptureCheck::PinnedDataChannel,
            CaptureCheck::AuthenticatedStreamEnd,
        ],
    ),
];

/// The contract checks a capture's kernel checks and `unique` comparison
/// state, in ascending order. Fails with the first missing kernel check
/// behind a required contract check. Kernel checks outside the mapping (a
/// transport may claim more than its protocol requires) add nothing.
pub(crate) fn contract_checks(
    protocol: CaptureProtocol,
    checks: CaptureChecks,
    unique: UniqueCheck,
) -> Result<Vec<CapturedCopyCheck>, CaptureCheck> {
    let mut stated = Vec::new();
    for (owner, check, sources) in CHECK_SOURCES {
        if *owner != protocol {
            continue;
        }
        if let Some(missing) = sources.iter().find(|source| !checks.contains(**source)) {
            return Err(*missing);
        }
        stated.push(*check);
    }
    if protocol == CaptureProtocol::Ftps && unique == UniqueCheck::Matched {
        stated.push(CapturedCopyCheck::UniqueFactUnchanged);
    }
    stated.sort();
    debug_assert!(
        required_checks(contract_protocol(protocol))
            .iter()
            .all(|check| stated.contains(check))
            && stated.iter().all(|check| {
                required_checks(contract_protocol(protocol)).contains(check)
                    || optional_checks(contract_protocol(protocol)).contains(check)
            })
    );
    Ok(stated)
}

/// The contract's form of a modified time, or `None` for a precision no copy
/// can state (`Minutes`, `Unknown`).
pub(crate) fn contract_modified(
    modified: &BrowserModifiedTime,
) -> Option<CapturedCopyModifiedTime> {
    let precision = match modified.precision {
        BrowserTimePrecision::Seconds => CapturedCopyTimePrecision::Seconds,
        BrowserTimePrecision::Milliseconds => CapturedCopyTimePrecision::Milliseconds,
        BrowserTimePrecision::Nanoseconds => CapturedCopyTimePrecision::Nanoseconds,
        BrowserTimePrecision::Minutes | BrowserTimePrecision::Unknown => return None,
    };
    Some(CapturedCopyModifiedTime {
        unix_seconds: modified.unix_seconds,
        nanoseconds: modified.nanoseconds,
        precision,
    })
}

/// Whether a copy admitted on `observation` could state its provenance over
/// `protocol` (ADR-0242 item 7, before any data byte): SFTP reports an exact
/// size, and the modified time has a precision a copy can state, within the
/// contract's range for the protocol. The admission runs this after the
/// profile check (`CaptureObservation::admissible`), which already refused a
/// missing size or modified time. The checks need no observation: the
/// kernel's required set is exactly the mapping's sources (`CHECK_SOURCES`).
pub(crate) fn representable_before_transfer(
    protocol: CaptureProtocol,
    observation: &CaptureObservation,
) -> Result<(), CaptureFailure> {
    let refuse = |code, reason| Err(CaptureFailure::new(code, CaptureDetail::Admission(reason)));
    let contract = contract_protocol(protocol);
    if let Some(size) = observation.size {
        let basis = match size.basis {
            SizeBasis::Exact => CapturedCopyLengthBasis::Exact,
            SizeBasis::Approximate => CapturedCopyLengthBasis::StreamEnd,
        };
        if validate_length_basis(contract, basis).is_err() {
            return refuse(
                CaptureFailureCode::SizeUnavailable,
                AdmissionRefusal::SizeInexact,
            );
        }
    }
    if let Some(modified) = observation.modified.as_ref()
        && contract_modified(modified)
            .is_none_or(|modified| validate_server_modified(contract, &modified).is_err())
    {
        return refuse(
            CaptureFailureCode::WitnessUnavailable,
            AdmissionRefusal::ModifiedPrecision,
        );
    }
    Ok(())
}

/// The provenance of one sealed capture: the only production path from the
/// kernel's witness to the private wire (ADR-0242 items 5 and 9).
///
/// | Witness | Provenance |
/// | --- | --- |
/// | `protocol` | `protocol` |
/// | `endpoint` | `endpoint_display` (one rule on both sides) |
/// | `endpoint` + `target.locator`, lossy UTF-8 | `path_display` |
/// | `length`, `basis`, `sha256` | `size`, `length_basis`, `content_sha256` |
/// | `before.modified` (equal to `after`) | `server_modified` |
/// | started and finished times | `capture_*_unix_millis` |
/// | checks and `unique` via `CHECK_SOURCES` | `checks` |
///
/// Counters, revalidations, data connections and the listing comparison
/// are not provenance. A refusal is an internal fault (`protocol`): the
/// admission refused anything a sealed witness could not state.
pub(crate) fn provenance_of_sealed(
    witness: &CaptureWitness,
) -> Result<CapturedCopyProvenance, CaptureFailure> {
    let protocol = witness.protocol();
    let fault = |detail| Err(CaptureFailure::new(CaptureFailureCode::Protocol, detail));
    let checks = match contract_checks(protocol, witness.checks(), witness.unique()) {
        Ok(checks) => checks,
        Err(missing) => return fault(CaptureDetail::MissingCheck(missing)),
    };
    let Some(server_modified) = witness
        .before()
        .modified
        .as_ref()
        .and_then(contract_modified)
    else {
        return fault(CaptureDetail::Admission(
            AdmissionRefusal::ModifiedPrecision,
        ));
    };
    let provenance = CapturedCopyProvenance {
        protocol: contract_protocol(protocol),
        endpoint_display: witness.endpoint().to_owned(),
        path_display: format!(
            "{}{}",
            witness.endpoint(),
            String::from_utf8_lossy(witness.target().locator())
        ),
        size: witness.length(),
        content_sha256: *witness.sha256(),
        server_modified,
        capture_started_unix_millis: witness.started_at_unix_ms(),
        capture_completed_unix_millis: witness.finished_at_unix_ms(),
        checks,
        length_basis: match witness.basis() {
            LengthBasis::Exact => CapturedCopyLengthBasis::Exact,
            LengthBasis::StreamEnd => CapturedCopyLengthBasis::StreamEnd,
        },
    };
    match provenance.validate() {
        Ok(()) => Ok(provenance),
        Err(error) => fault(CaptureDetail::Provenance(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::captured_copy::tests_support::{
        FakeEvent, FakeRemote, FakeScript, FakeSize, FakeTransport, Harness, test_limits,
        test_request,
    };
    use crate::captured_copy::{
        CaptureAdmission, CaptureQuota, CaptureStore, CapturedCopy, ObservedKind, ObservedSize,
        ObservedUnique, QuotaLimits,
    };

    fn content(length: usize) -> Vec<u8> {
        (0..length).map(|index| (index * 7 + 3) as u8).collect()
    }

    async fn sealed(protocol: CaptureProtocol, remote: FakeRemote) -> CapturedCopy {
        let transport = FakeTransport::new(
            protocol,
            remote,
            FakeScript {
                chunk: 64,
                ..FakeScript::default()
            },
        );
        let request = test_request(protocol, b"orders.parquet", test_limits(), None);
        Harness::new(&transport, request)
            .run(&transport)
            .await
            .result
            .expect("the fake capture seals")
    }

    /// F1: every capture the kernel seals converts, through the one mapping,
    /// into a provenance its Worker accepts, naming the same copy.
    #[tokio::test]
    async fn every_sealed_capture_converts_to_a_provenance_its_worker_accepts() {
        let bytes = content(700);
        let cases = [
            (CaptureProtocol::Sftp, FakeRemote::file(&bytes), false),
            (CaptureProtocol::Ftps, FakeRemote::file(&bytes), false),
            (
                CaptureProtocol::Ftps,
                FakeRemote {
                    unique: Some(b"801g2".to_vec()),
                    ..FakeRemote::file(&bytes)
                },
                true,
            ),
            (
                CaptureProtocol::Ftps,
                FakeRemote {
                    size: FakeSize::Approximate,
                    ..FakeRemote::file(&bytes)
                },
                false,
            ),
        ];
        for (protocol, remote, unique) in cases {
            let approximate = remote.size == FakeSize::Approximate;
            let copy = sealed(protocol, remote).await;
            let witness = &copy.witness;
            let provenance = provenance_of_sealed(witness).unwrap();
            provenance.validate().unwrap();
            assert_eq!(provenance.content_revision(), witness.revision());
            assert_eq!(provenance.content_sha256, *witness.sha256());
            assert_eq!(provenance.size, 700);
            assert_eq!(provenance.protocol, contract_protocol(protocol));
            assert_eq!(provenance.endpoint_display, witness.endpoint());
            assert_eq!(
                provenance.path_display,
                format!("{}/data/orders.parquet", witness.endpoint())
            );
            assert_eq!(
                provenance.length_basis,
                if approximate {
                    CapturedCopyLengthBasis::StreamEnd
                } else {
                    CapturedCopyLengthBasis::Exact
                }
            );
            assert_eq!(
                provenance.server_modified,
                contract_modified(witness.before().modified.as_ref().unwrap()).unwrap()
            );
            assert_eq!(
                provenance.capture_started_unix_millis,
                witness.started_at_unix_ms()
            );
            assert_eq!(
                provenance.capture_completed_unix_millis,
                witness.finished_at_unix_ms()
            );
            let mut expected = required_checks(contract_protocol(protocol)).to_vec();
            if unique {
                expected.push(CapturedCopyCheck::UniqueFactUnchanged);
            }
            assert_eq!(provenance.checks, expected);
        }
    }

    /// F1: the check mapping is many-to-one, its sources are exactly the
    /// kernel's required set, and each contract check needs every source.
    #[test]
    fn the_check_mapping_is_many_to_one_and_needs_every_source() {
        for protocol in [CaptureProtocol::Sftp, CaptureProtocol::Ftps] {
            let sources = CHECK_SOURCES
                .iter()
                .filter(|(owner, _, _)| *owner == protocol)
                .flat_map(|(_, _, sources)| sources.iter().copied())
                .fold(CaptureChecks::default(), CaptureChecks::with);
            assert_eq!(sources, CaptureChecks::required(protocol), "{protocol:?}");
            let mapped = CHECK_SOURCES
                .iter()
                .filter(|(owner, _, _)| *owner == protocol)
                .map(|(_, check, _)| *check)
                .collect::<Vec<_>>();
            assert_eq!(mapped, required_checks(contract_protocol(protocol)));
            let required = CaptureChecks::required(protocol);
            assert_eq!(
                contract_checks(protocol, required, UniqueCheck::NotOffered).unwrap(),
                required_checks(contract_protocol(protocol))
            );
            // Dropping any one source refuses, naming it.
            for missing in required.iter() {
                let checks = required
                    .iter()
                    .filter(|check| *check != missing)
                    .fold(CaptureChecks::default(), CaptureChecks::with);
                assert_eq!(
                    contract_checks(protocol, checks, UniqueCheck::NotOffered),
                    Err(missing),
                    "{protocol:?} without {missing:?}"
                );
            }
            // A claimed check outside the protocol's set adds nothing.
            let everything = CaptureCheck::ALL
                .into_iter()
                .fold(CaptureChecks::default(), CaptureChecks::with);
            assert_eq!(
                contract_checks(protocol, everything, UniqueCheck::NotOffered).unwrap(),
                required_checks(contract_protocol(protocol))
            );
        }
        // The contract names none of these four; each is a precondition of
        // the check it sits under.
        for (protocol, hidden, under) in [
            (
                CaptureProtocol::Sftp,
                CaptureCheck::HandleClosed,
                CapturedCopyCheck::OpenHandleAgreed,
            ),
            (
                CaptureProtocol::Ftps,
                CaptureCheck::BinaryType,
                CapturedCopyCheck::AuthenticatedStreamEnd,
            ),
            (
                CaptureProtocol::Ftps,
                CaptureCheck::SizeWhenOffered,
                CapturedCopyCheck::AuthenticatedStreamEnd,
            ),
            (
                CaptureProtocol::Ftps,
                CaptureCheck::PinnedDataChannel,
                CapturedCopyCheck::AuthenticatedStreamEnd,
            ),
        ] {
            assert!(CHECK_SOURCES.iter().any(|(owner, check, sources)| {
                *owner == protocol && *check == under && sources.contains(&hidden)
            }));
        }
        let ftps = CaptureChecks::required(CaptureProtocol::Ftps);
        assert_eq!(
            contract_checks(CaptureProtocol::Ftps, ftps, UniqueCheck::Matched).unwrap(),
            [
                CapturedCopyCheck::SizeAndModifiedTimeUnchanged,
                CapturedCopyCheck::AuthenticatedStreamEnd,
                CapturedCopyCheck::UniqueFactUnchanged,
            ]
        );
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

    fn observation(
        basis: SizeBasis,
        precision: BrowserTimePrecision,
        unix_seconds: i64,
    ) -> CaptureObservation {
        CaptureObservation {
            kind: ObservedKind::RegularFile,
            size: Some(ObservedSize { bytes: 10, basis }),
            modified: Some(BrowserModifiedTime {
                unix_seconds,
                nanoseconds: 0,
                precision,
            }),
            unique: Some(ObservedUnique::new(b"unique")),
        }
    }

    /// F1: what no provenance can state is refused by the admission, before
    /// any data byte, never after the transfer: by both admissions' `check`
    /// (the in-memory one and the copy store's, WP12a phase 2) and by
    /// `admit`, which reserves nothing for a refused observation.
    #[tokio::test]
    async fn observations_no_provenance_can_state_are_refused_before_any_data_byte() {
        use BrowserTimePrecision::{Milliseconds, Minutes, Nanoseconds, Seconds, Unknown};
        let refused = |code, reason| CaptureFailure::new(code, CaptureDetail::Admission(reason));
        let precision = refused(
            CaptureFailureCode::WitnessUnavailable,
            AdmissionRefusal::ModifiedPrecision,
        );
        let inexact = refused(
            CaptureFailureCode::SizeUnavailable,
            AdmissionRefusal::SizeInexact,
        );
        let time = 1_793_000_000;
        let (_guard, parent) = private_parent();
        let store = CaptureStore::open(&parent).expect("store");
        let quota = CaptureQuota::new(QuotaLimits {
            process_bytes: 1024 * 1024,
            process_captures: 2,
            binding_captures: 1,
            free_space_floor: 0,
        });
        for (protocol, observed, outcome) in [
            (
                CaptureProtocol::Sftp,
                observation(SizeBasis::Exact, Seconds, time),
                Ok(()),
            ),
            (
                CaptureProtocol::Sftp,
                observation(SizeBasis::Exact, Minutes, time),
                Err(precision),
            ),
            (
                CaptureProtocol::Sftp,
                observation(SizeBasis::Exact, Unknown, time),
                Err(precision),
            ),
            (
                CaptureProtocol::Sftp,
                observation(SizeBasis::Exact, Milliseconds, time),
                Err(precision),
            ),
            (
                CaptureProtocol::Sftp,
                observation(SizeBasis::Exact, Seconds, i64::from(u32::MAX) + 1),
                Err(precision),
            ),
            (
                CaptureProtocol::Sftp,
                observation(SizeBasis::Approximate, Seconds, time),
                Err(inexact),
            ),
            (
                CaptureProtocol::Ftps,
                observation(SizeBasis::Approximate, Nanoseconds, time),
                Ok(()),
            ),
            (
                CaptureProtocol::Ftps,
                observation(SizeBasis::Exact, Milliseconds, -1),
                Ok(()),
            ),
            (
                CaptureProtocol::Ftps,
                observation(SizeBasis::Exact, Minutes, time),
                Err(precision),
            ),
            (
                CaptureProtocol::Ftps,
                observation(SizeBasis::Exact, Unknown, time),
                Err(precision),
            ),
            (
                CaptureProtocol::Ftps,
                observation(SizeBasis::Exact, Seconds, 253_402_300_800),
                Err(precision),
            ),
        ] {
            assert_eq!(
                representable_before_transfer(protocol, &observed),
                outcome,
                "{protocol:?} {observed:?}"
            );
            let request = test_request(protocol, b"orders.parquet", test_limits(), None);
            let mut admission = CaptureAdmission::in_memory(&request, None);
            assert_eq!(
                admission.check(&observed).map(|_| ()),
                outcome,
                "the in-memory admission applies it"
            );
            let mut stored =
                CaptureAdmission::with_store(&request, store.clone(), quota.clone(), None)
                    .await
                    .expect("staged");
            assert_eq!(
                stored.check(&observed).map(|_| ()),
                outcome,
                "the copy store's admission applies it"
            );
            if let Err(failure) = outcome {
                let stored =
                    CaptureAdmission::with_store(&request, store.clone(), quota.clone(), None)
                        .await
                        .expect("staged");
                assert_eq!(stored.admit(&observed).map(|_| ()), Err(failure));
                assert_eq!(quota.usage().live_bytes, 0, "nothing was reserved");
            }
        }
    }

    /// F1 end to end: a capture of a file whose time no copy can state ends
    /// before any data byte is requested.
    #[tokio::test]
    async fn a_capture_of_an_unstateable_time_requests_no_data() {
        let bytes = content(100);
        let transport = FakeTransport::new(
            CaptureProtocol::Ftps,
            FakeRemote {
                modified: Some(BrowserModifiedTime {
                    unix_seconds: 1_793_000_000,
                    nanoseconds: 0,
                    precision: BrowserTimePrecision::Minutes,
                }),
                ..FakeRemote::file(&bytes)
            },
            FakeScript::default(),
        );
        let request = test_request(
            CaptureProtocol::Ftps,
            b"orders.parquet",
            test_limits(),
            None,
        );
        let failure = Harness::new(&transport, request)
            .run(&transport)
            .await
            .result
            .unwrap_err();
        assert_eq!(failure.code(), CaptureFailureCode::WitnessUnavailable);
        assert_eq!(
            failure.detail(),
            CaptureDetail::Admission(AdmissionRefusal::ModifiedPrecision)
        );
        assert!(
            !transport
                .events()
                .iter()
                .any(|event| matches!(event, FakeEvent::Requested { .. }))
        );
    }

    /// F5: the kernel's endpoint rule is the contract's, on a shared corpus.
    #[test]
    fn the_kernel_and_the_contract_share_one_endpoint_rule() {
        use crate::captured_copy::MAX_CAPTURE_ENDPOINT_BYTES;
        use prisena_format_plugin_contract::captured_copy::{
            MAX_CAPTURED_COPY_ENDPOINT_DISPLAY_BYTES, valid_endpoint_display,
        };
        const _: () =
            assert!(MAX_CAPTURE_ENDPOINT_BYTES == MAX_CAPTURED_COPY_ENDPOINT_DISPLAY_BYTES);
        let widest = format!("sftp://{}", "h".repeat(MAX_CAPTURE_ENDPOINT_BYTES - 7));
        for protocol in [CaptureProtocol::Sftp, CaptureProtocol::Ftps] {
            assert_eq!(protocol.scheme(), contract_protocol(protocol).scheme());
            for endpoint in [
                widest.clone(),
                format!("{widest}h"),
                "sftp://files.example:2222".into(),
                "ftps://[fd00::1]:990".into(),
                "sftp://fd00::1:22".into(),
                "sftp://user@files.example:22".into(),
                "sftp://files.example:22/data".into(),
                "sftp://".into(),
                "files.example:22".into(),
            ] {
                let mut binding = crate::captured_copy::tests_support::test_binding(protocol);
                binding.endpoint = endpoint.clone();
                let kernel = crate::captured_copy::CaptureRequest::new(
                    crate::workspace_browser::contract::OperationId(9),
                    protocol,
                    binding,
                    "mount-1".into(),
                    crate::captured_copy::CaptureTarget::new(b"/data", b"a.parquet").unwrap(),
                    None,
                    test_limits(),
                )
                .is_ok();
                assert_eq!(
                    kernel,
                    valid_endpoint_display(contract_protocol(protocol), &endpoint),
                    "{protocol:?} {endpoint}"
                );
            }
        }
    }
}
