//! The normal fixture drives the actual application authentication leaf.
//!
//! It owns the exact keytab descriptor/copy and externally driven numeric TCP
//! IO. ServiceSet retains checked service credentials and their original local
//! payments through the last NN/DN read. This remains one test process, not an
//! application vault importer, Reader role or production cancellation proof.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use krb5::Principal;
use krb5::checked::{CheckedServiceCredential, CheckedTime};
use krb5::host::{CredentialFacts, HostFailure};
use prisena_hdfs_auth::{AcquisitionLimits, AuthFailure, AuthServiceSet, confirm_keytab, prepare};
use prisena_hdfs_contract::{
    DataNodeMappingInput, EndpointInput, HdfsConnectionConfigV1, ServiceBindingInput,
};
use zeroize::Zeroizing;

use crate::error::{Error, Result};
use crate::host_io::{Funding, NumericHostIo, Permit};

pub const REALM: &str = "PRISENA.DUAL.NORMAL";
const MAX_RAW_KEYTAB_BYTES: usize = 45 * 1024;
const KEYTAB_PATH: &str = "/state/fixture/coexist.keytab";

pub struct CredentialEvidence {
    pub ticket_enctype: i32,
    pub ticket_bytes: usize,
    pub session_key_enctype: i32,
    pub session_key_bytes: usize,
    pub client_identity_bound: bool,
    pub reported_server_identity_bound: bool,
    pub ticket_server_identity_bound: bool,
    pub valid_at_acquisition: bool,
}

pub struct AuthEvidence {
    pub keytab_file_bytes: u64,
    pub keytab_entry_count: usize,
    pub keytab_selected_ordinal: usize,
    pub selected_binding_count: usize,
    pub unique_service_count: usize,
    pub keytab_kvno: u32,
    pub keytab_key_enctype: i32,
    pub keytab_key_bytes: usize,
    pub keytab_identity_bound: bool,
    pub keytab_file_identity_stable: bool,
    pub tgt: CredentialEvidence,
    pub nn: CredentialEvidence,
    pub dn: CredentialEvidence,
    pub host_io_exchanges: usize,
    pub host_io_bytes: u64,
}

pub struct Auth<'config> {
    services: AuthServiceSet<'config, Permit>,
    pub evidence: AuthEvidence,
    _funding: Funding,
}

impl Auth<'_> {
    /// Keeps only this finite fixture's reservation ledger for post-owner checks.
    pub fn funding_observer(&self) -> Funding {
        self._funding.clone()
    }

    /// Independent selected GSS/control reservation, acquired before context
    /// creation and retained by the NN/DN owner through its last buffer Drop.
    /// This source-based 4 MiB enclosure does not pay returned file/range data,
    /// allocator overhead, process RSS or application-wide Reader accounts.
    pub fn connection_payment(&self) -> Result<Permit> {
        self._funding
            .reserve_bytes(4 * 1024 * 1024)
            .map_err(host_error)
    }

    pub fn nn(&self) -> Result<&CheckedServiceCredential> {
        self.services.credential(0).ok_or(Error("auth-nn-member"))
    }

    pub fn dn(&self) -> Result<&CheckedServiceCredential> {
        self.services.credential(1).ok_or(Error("auth-dn-member"))
    }
}

pub fn now() -> Result<i64> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error("auth-clock-before-epoch"))?;
    i64::try_from(elapsed.as_secs()).map_err(|_| Error("auth-clock-range"))
}

fn host_error(failure: HostFailure) -> Error {
    Error(match failure {
        HostFailure::Policy => "auth-host-policy",
        HostFailure::Canceled => "auth-host-canceled",
        HostFailure::Deadline => "auth-host-deadline",
        HostFailure::Clock => "auth-host-clock",
        HostFailure::Budget => "auth-host-budget",
        HostFailure::Transport => "auth-host-transport",
        HostFailure::Protocol => "auth-host-protocol",
        HostFailure::AlreadyStarted => "auth-host-started",
    })
}

// Fixed wrapper categories only; never peer/provider text, identities or secrets.
fn auth_error(failure: AuthFailure) -> Error {
    match failure {
        AuthFailure::Provider(provider) => host_error(provider),
        AuthFailure::KeytabFormat => Error("auth-keytab-format"),
        AuthFailure::IdentityShape => Error("auth-identity-shape"),
        AuthFailure::ClientNameType => Error("auth-client-name-type"),
        AuthFailure::ClientMissing => Error("auth-client-missing"),
        AuthFailure::CurrentVersionMissing => Error("auth-current-version-missing"),
        AuthFailure::CurrentKeyMissing => Error("auth-current-key-missing"),
        AuthFailure::CurrentKeyAmbiguous => Error("auth-current-key-ambiguous"),
        AuthFailure::CurrentKeyShape => Error("auth-current-key-shape"),
        AuthFailure::ServiceCount => Error("auth-service-count"),
        AuthFailure::ServiceNotConfigured => Error("auth-service-not-configured"),
        AuthFailure::PreparationFunding => Error("auth-preparation-funding"),
        AuthFailure::OperationLimits => Error("auth-operation-limits"),
        AuthFailure::AlreadyStarted => Error("auth-already-started"),
    }
}

/// Non-secret explicit fixture configuration. These constructors grant no IO authority.
pub fn configuration() -> Result<HdfsConnectionConfigV1> {
    HdfsConnectionConfigV1::new(
        REALM,
        "coexist@PRISENA.DUAL.NORMAL",
        &[EndpointInput {
            host: "127.0.0.1",
            port: 61189,
        }],
        ServiceBindingInput {
            endpoint: EndpointInput {
                host: "127.0.0.1",
                port: 19100,
            },
            principal: "nn/localhost@PRISENA.DUAL.NORMAL",
        },
        &[DataNodeMappingInput {
            advertised: EndpointInput {
                host: "127.0.0.1",
                port: 19966,
            },
            connect: EndpointInput {
                host: "127.0.0.1",
                port: 19968,
            },
            principal: "dn/localhost@PRISENA.DUAL.NORMAL",
        }],
    )
    .map_err(|_| Error("auth-fixture-configuration"))
}

pub fn acquire<'config>(
    keytab_path: &Path,
    config: &'config HdfsConnectionConfigV1,
) -> Result<Auth<'config>> {
    // One original Host-operation deadline includes this fixture's local input
    // preparation and all actual AS/TGS exchanges. No retry or refresh resets it.
    let deadline = Instant::now() + Duration::from_secs(15);
    if keytab_path != Path::new(KEYTAB_PATH) {
        return Err(Error("auth-keytab-path"));
    }
    let funding = Funding::new();
    let before = keytab_metadata(keytab_path)?;
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(keytab_path)
        .map_err(|_| Error("auth-keytab-open"))?;
    let opened = file.metadata().map_err(|_| Error("auth-keytab-stat"))?;
    if !same_file_identity(&before, &opened) {
        return Err(Error("auth-keytab-changed"));
    }
    let size = usize::try_from(opened.len()).map_err(|_| Error("auth-keytab-size"))?;
    let input_payment = funding.reserve_bytes(size).map_err(host_error)?;
    let mut bytes = Zeroizing::new(Vec::new());
    bytes
        .try_reserve_exact(size)
        .map_err(|_| Error("auth-keytab-allocation"))?;
    if bytes.capacity() > size {
        return Err(Error("auth-keytab-allocation"));
    }
    bytes.resize(size, 0);
    file.read_exact(&mut bytes)
        .map_err(|_| Error("auth-keytab-read"))?;
    let mut trailing = [0u8; 1];
    if file
        .read(&mut trailing)
        .map_err(|_| Error("auth-keytab-read"))?
        != 0
    {
        return Err(Error("auth-keytab-complete-input"));
    }
    ensure_stable_file(keytab_path, &file, &before)?;
    // Use the same public admission and acquisition surface as the native app.
    // The finite fixture grants exactly its predeclared NN and DN service subset.
    let confirmed = confirm_keytab(config.client_principal(), &bytes).map_err(auth_error)?;
    let selected = [config.namenode(), config.datanode_mappings()[0].service()];
    let mut prepared = prepare(config, &bytes, &selected, &funding).map_err(auth_error)?;
    let confirmation = prepared.key_confirmation();
    if confirmation != confirmed {
        return Err(Error("auth-key-confirmation-drift"));
    }
    let selected_binding_count = prepared.selected_count();
    let unique_service_count = prepared.unique_service_count();
    let io = NumericHostIo::new(deadline, funding.clone());
    let mut acquisition = prepared
        .begin(
            &io,
            &funding,
            AcquisitionLimits {
                deadline,
                max_exchanges: 8,
                max_logical_bytes: 1024 * 1024,
                lifetime: Duration::from_secs(300),
            },
        )
        .map_err(auth_error)?;
    // The fixture owns both runtime and acquisition outside the borrowed run
    // future. The adapter never calls a provider KdcClient blocking facade.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(|_| Error("auth-host-runtime"))?;
    let result = runtime.block_on(acquisition.run());
    io.cancel();
    let acquired = result.map_err(auth_error)?;
    drop(acquisition);
    drop(runtime);
    let (host_io_exchanges, host_io_bytes) = io.counts();
    let progress = acquired.progress();
    if acquired.len() != 2
        || selected_binding_count != 2
        || unique_service_count != 2
        || acquired.key_confirmation() != confirmation
        || acquired.binding(0) != Some(selected[0])
        || acquired.binding(1) != Some(selected[1])
        || host_io_exchanges == 0
        || host_io_exchanges != progress.exchanges
        || host_io_exchanges > 8
        || host_io_bytes == 0
        || host_io_bytes > 2 * 1024 * 1024
        || progress.request_bytes == 0
        || progress.reply_bytes == 0
        || progress
            .request_bytes
            .checked_add(progress.reply_bytes)
            .and_then(|logical| logical.checked_add((host_io_exchanges as u64) * 8))
            != Some(host_io_bytes)
    {
        return Err(Error("auth-host-io-evidence"));
    }
    let acquired_at = CheckedTime::new(now()?, 0).map_err(|_| Error("auth-clock-range"))?;
    let nn = acquired.credential(0).ok_or(Error("auth-nn-member"))?;
    let dn = acquired.credential(1).ok_or(Error("auth-dn-member"))?;
    for (credential, expected) in [(nn, selected[0].principal()), (dn, selected[1].principal())] {
        credential
            .validate_at(acquired_at)
            .map_err(|_| Error("auth-service-time"))?;
        if !same_principal(credential.client(), config.client_principal())
            || !same_principal(credential.service(), expected)
        {
            return Err(Error("auth-service-identity"));
        }
    }
    // Facts are actual provider-observed Ticket/session dimensions. Successful
    // HostAcquisition has already checked the private TGT identity, complete
    // Ticket service, all reply identities/flags and issuer validity before
    // publishing this exact set; no raw credential getter is needed here.
    let tgt_evidence = credential_evidence(acquired.tgt_facts(), acquired_at.seconds())?;
    let nn_evidence = credential_evidence(
        acquired.facts(0).ok_or(Error("auth-nn-facts"))?,
        acquired_at.seconds(),
    )?;
    let dn_evidence = credential_evidence(
        acquired.facts(1).ok_or(Error("auth-dn-facts"))?,
        acquired_at.seconds(),
    )?;
    ensure_stable_file(keytab_path, &file, &before)?;
    if Instant::now() >= deadline {
        return Err(Error("auth-host-deadline"));
    }
    // The last borrowed keytab use is above; no selected key view escapes.
    drop(prepared);
    drop(bytes);
    drop(input_payment);
    drop(file);
    Ok(Auth {
        services: acquired,
        evidence: AuthEvidence {
            keytab_file_bytes: opened.len(),
            keytab_entry_count: confirmation.inventory_entries,
            keytab_selected_ordinal: confirmation.selected_ordinal,
            selected_binding_count,
            unique_service_count,
            keytab_kvno: confirmation.current_kvno,
            keytab_key_enctype: confirmation.enctype,
            keytab_key_bytes: confirmation.key_bytes,
            keytab_identity_bound: true,
            keytab_file_identity_stable: true,
            tgt: tgt_evidence,
            nn: nn_evidence,
            dn: dn_evidence,
            host_io_exchanges,
            host_io_bytes,
        },
        _funding: funding,
    })
}

fn same_principal(actual: &Principal, expected: &prisena_hdfs_contract::Principal) -> bool {
    actual.realm == expected.realm()
        && actual.components.len() == expected.components().len()
        && actual
            .components
            .iter()
            .map(String::as_str)
            .eq(expected.components())
}

fn credential_evidence(facts: CredentialFacts, acquired_at: i64) -> Result<CredentialEvidence> {
    if facts.ticket_enctype != 20
        || facts.session_key_enctype != 20
        || facts.session_key_bytes != 32
        || facts.ticket_bytes == 0
        || facts.ticket_bytes > 16 * 1024
        || facts.endtime <= acquired_at
    {
        return Err(Error("auth-checked-facts"));
    }
    Ok(CredentialEvidence {
        ticket_enctype: facts.ticket_enctype,
        ticket_bytes: facts.ticket_bytes,
        session_key_enctype: facts.session_key_enctype,
        session_key_bytes: facts.session_key_bytes,
        client_identity_bound: true,
        reported_server_identity_bound: true,
        ticket_server_identity_bound: true,
        valid_at_acquisition: true,
    })
}

fn keytab_metadata(path: &Path) -> Result<Metadata> {
    let metadata = fs::symlink_metadata(path).map_err(|_| Error("auth-keytab-stat"))?;
    if !metadata.file_type().is_file()
        || metadata.file_type().is_symlink()
        || metadata.mode() & 0o7777 != 0o600
        || metadata.uid() != 0
        || metadata.len() < 2
        || metadata.len() > MAX_RAW_KEYTAB_BYTES as u64
    {
        return Err(Error("auth-keytab-file-policy"));
    }
    Ok(metadata)
}

fn ensure_stable_file(path: &Path, file: &File, before: &Metadata) -> Result<()> {
    let current = file.metadata().map_err(|_| Error("auth-keytab-stat"))?;
    let named = keytab_metadata(path)?;
    if !same_file_identity(before, &current) || !same_file_identity(before, &named) {
        return Err(Error("auth-keytab-changed"));
    }
    Ok(())
}

fn same_file_identity(before: &Metadata, after: &Metadata) -> bool {
    before.dev() == after.dev()
        && before.ino() == after.ino()
        && before.mode() == after.mode()
        && before.uid() == after.uid()
        && before.gid() == after.gid()
        && before.nlink() == after.nlink()
        && before.len() == after.len()
        && before.mtime() == after.mtime()
        && before.mtime_nsec() == after.mtime_nsec()
        && before.ctime() == after.ctime()
        && before.ctime_nsec() == after.ctime_nsec()
}
