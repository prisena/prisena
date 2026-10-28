//! The normal fixture's explicit pure Rust checked Host acquisition adapter.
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

use keytab::{KeytabEntryView, KeytabV2, MAX_RAW_KEYTAB_BYTES, parse_keytab_v2};
use krb5::Principal;
use krb5::checked::{CheckedError, CheckedServiceCredential, CheckedTime};
use krb5::host::{
    AcquisitionRequest, ClientKey, CredentialFacts, FailureCheckpoint, FailureDiagnostic,
    HostAcquisition, HostFailure, ServiceSet,
};
use zeroize::Zeroizing;

use crate::error::{Error, Result};
use crate::host_io::{Funding, NumericHostIo, Permit};

pub const REALM: &str = "PRISENA.DUAL.NORMAL";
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

pub struct Auth {
    services: ServiceSet<Permit>,
    pub evidence: AuthEvidence,
    _funding: Funding,
}

impl Auth {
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
        self.services.get(0).ok_or(Error("auth-nn-member"))
    }

    pub fn dn(&self) -> Result<&CheckedServiceCredential> {
        self.services.get(1).ok_or(Error("auth-dn-member"))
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

// Only fixed selected-source categories cross this public diagnostic boundary.
// No peer bytes, provider error string, principal, token or key is formatted.
fn observed_host_error(failure: HostFailure, diagnostic: Option<FailureDiagnostic>) -> Error {
    if failure != HostFailure::Protocol {
        return host_error(failure);
    }
    let Some(diagnostic) = diagnostic else {
        return host_error(failure);
    };
    Error(match diagnostic.checkpoint {
        FailureCheckpoint::OuterReplyPreflight => match diagnostic.checked {
            Some(CheckedError::Encoding) => "auth-host-outer-encoding",
            Some(CheckedError::Identity) => "auth-host-outer-identity",
            Some(CheckedError::Algorithm) => "auth-host-outer-algorithm",
            Some(CheckedError::Bounds) => "auth-host-outer-bounds",
            Some(CheckedError::Flags) => "auth-host-outer-flags",
            Some(CheckedError::Service) => "auth-host-outer-service",
            _ => "auth-host-outer-policy",
        },
        FailureCheckpoint::DecryptedReplyPreflight => match diagnostic.checked {
            Some(CheckedError::Encoding) => "auth-host-inner-encoding",
            Some(CheckedError::Identity) => "auth-host-inner-identity",
            Some(CheckedError::Algorithm) => "auth-host-inner-algorithm",
            Some(CheckedError::Bounds) => "auth-host-inner-bounds",
            Some(CheckedError::Flags) => "auth-host-inner-flags",
            _ => "auth-host-inner-policy",
        },
        FailureCheckpoint::RequestDimensions => "auth-host-request-size",
        FailureCheckpoint::RequestPreflight => "auth-host-request-shape",
        FailureCheckpoint::AsProcessing => "auth-host-as-processing",
        FailureCheckpoint::TgsProcessing => "auth-host-tgs-processing",
        FailureCheckpoint::ReturnedTgt => "auth-host-tgt-admission",
        FailureCheckpoint::ReturnedService => "auth-host-service-admission",
        FailureCheckpoint::CheckedImport => "auth-host-checked-import",
        FailureCheckpoint::FinalAdmission => "auth-host-final-admission",
        _ => "auth-host-protocol",
    })
}

pub fn acquire(keytab_path: &Path) -> Result<Auth> {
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
    let keytab = parse_keytab_v2(&bytes).map_err(|_| Error("auth-keytab-parse"))?;
    let client = Principal::new(1, ["coexist"], REALM);
    let services = [
        Principal::new(2, ["nn", "localhost"], REALM),
        Principal::new(2, ["dn", "localhost"], REALM),
    ];
    let key = select_current_key(&keytab, &client)?;
    let keytab_entry_count = keytab.entry_count();
    let keytab_kvno = key.effective_kvno();
    let keytab_key_enctype = key.enctype_mit();
    let keytab_key_bytes = key.key_bytes().len();

    let io = NumericHostIo::new(deadline, funding.clone());
    let request = AcquisitionRequest {
        client_key: ClientKey {
            principal: &client,
            enctype: keytab_key_enctype,
            bytes: key.key_bytes(),
            kvno: keytab_kvno,
        },
        services: &services,
        deadline,
        max_exchanges: 8,
        max_logical_bytes: 1024 * 1024,
        lifetime: Duration::from_secs(300),
    };
    let mut acquisition = HostAcquisition::new(request, &io, &funding).map_err(host_error)?;
    // The fixture owns both runtime and acquisition outside the borrowed run
    // future. The adapter never calls a provider KdcClient blocking facade.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(|_| Error("auth-host-runtime"))?;
    let result = runtime.block_on(acquisition.run());
    io.cancel();
    let diagnostic = acquisition.failure_diagnostic();
    let acquired = result.map_err(|failure| observed_host_error(failure, diagnostic))?;
    drop(acquisition);
    drop(runtime);
    let (host_io_exchanges, host_io_bytes) = io.counts();
    let progress = acquired.progress();
    if acquired.len() != 2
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
    let nn = acquired.get(0).ok_or(Error("auth-nn-member"))?;
    let dn = acquired.get(1).ok_or(Error("auth-dn-member"))?;
    for (credential, expected) in [(nn, &services[0]), (dn, &services[1])] {
        credential
            .validate_at(acquired_at)
            .map_err(|_| Error("auth-service-time"))?;
        if !same_principal(credential.client(), &client)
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
        acquired.service_facts(0).ok_or(Error("auth-nn-facts"))?,
        acquired_at.seconds(),
    )?;
    let dn_evidence = credential_evidence(
        acquired.service_facts(1).ok_or(Error("auth-dn-facts"))?,
        acquired_at.seconds(),
    )?;
    ensure_stable_file(keytab_path, &file, &before)?;
    if Instant::now() >= deadline {
        return Err(Error("auth-host-deadline"));
    }
    // The last borrowed keytab use is above; no selected key view escapes.
    drop(bytes);
    drop(input_payment);
    drop(file);
    Ok(Auth {
        services: acquired,
        evidence: AuthEvidence {
            keytab_file_bytes: opened.len(),
            keytab_entry_count,
            keytab_kvno,
            keytab_key_enctype,
            keytab_key_bytes,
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

fn same_principal(actual: &Principal, expected: &Principal) -> bool {
    actual.realm == expected.realm && actual.components == expected.components
}

fn select_current_key<'a>(
    table: &KeytabV2<'a>,
    expected: &Principal,
) -> Result<KeytabEntryView<'a>> {
    let matches = |entry: &KeytabEntryView<'_>| {
        let principal = entry.principal();
        principal.realm() == expected.realm
            && principal.component_count() == expected.components.len()
            && expected
                .components
                .iter()
                .enumerate()
                .all(|(index, part)| principal.component(index) == Some(part.as_str()))
    };
    let mut current = 0;
    for ordinal in 0..table.entry_count() {
        let entry = table.entry(ordinal).ok_or(Error("auth-keytab-inventory"))?;
        if matches(&entry) {
            if entry.principal().name_type_bits() != 1 || entry.effective_kvno() == 0 {
                return Err(Error("auth-keytab-client-role"));
            }
            current = current.max(entry.effective_kvno());
        }
    }
    if current == 0 {
        return Err(Error("auth-keytab-client-missing"));
    }
    let mut selected = None;
    for ordinal in 0..table.entry_count() {
        let entry = table.entry(ordinal).ok_or(Error("auth-keytab-inventory"))?;
        if matches(&entry) && entry.effective_kvno() == current && entry.enctype_mit() == 20 {
            if selected.is_some()
                || entry.key_bytes().len() != 32
                || entry.residual_padding_bytes() != 0
            {
                return Err(Error("auth-keytab-current-key"));
            }
            selected = Some(entry);
        }
    }
    selected.ok_or(Error("auth-keytab-current-key"))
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
