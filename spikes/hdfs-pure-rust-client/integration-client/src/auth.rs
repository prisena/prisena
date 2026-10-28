//! Owned normal-fixture KDC acquisition in the Rust integration process.
//!
//! This is the test Host and Rust consumer in one process. It does not establish
//! production Reader isolation, vault import, zeroization, or generic file
//! admission. The fixture owns and keeps the private keytab stable throughout
//! acquisition. The upstream file loader reopens the path and is not a
//! race-resistant importer for adversarial files.

use std::fs::{self, Metadata};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use krb5::{Credentials, KdcClient, Keytab, Krb5Conf, Principal};

use crate::error::{Error, Result};

pub const REALM: &str = "PRISENA.DUAL.NORMAL";

const KEYTAB_PATH: &str = "/state/fixture/coexist.keytab";
const MAX_KEYTAB_BYTES: u64 = 64 * 1024;
const MAX_TICKET_BYTES: usize = 16 * 1024;
const EXPECTED_KVNO: u32 = 1;
const ENCTYPE: i32 = 20;
const KEY_BYTES: usize = 32;

// Fixed text has no includes or environment/system-profile entry point.
// DNS is disabled both initially and in the profile remembered by KdcClient
// for an unexpected other realm. Only this numeric KDC endpoint is configured.
const PROFILE: &str = "\
[libdefaults]\n\
dns_lookup_kdc = false\n\
dns_fallback = false\n\
dns_uri_lookup = false\n\
[realms]\n\
PRISENA.DUAL.NORMAL = {\n\
  kdc = 127.0.0.1:61189\n\
}\n";

/// Only actual, non-secret credential metadata is retained as evidence.
/// This type intentionally has no Debug or Clone implementation.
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

/// These are observations of the loaded key and returned credentials, rather
/// than a claim about KDC packet counts or production credential confinement.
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
}

/// Service credentials only are returned to the Rust HDFS consumer.
/// The TGT and keytab remain local to acquire and never enter the GSS mechanism.
pub struct Auth {
    pub nn: Credentials,
    pub dn: Credentials,
    pub evidence: AuthEvidence,
}

pub fn now() -> Result<i64> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error("auth-clock-before-epoch"))?;
    i64::try_from(elapsed.as_secs()).map_err(|_| Error("auth-clock-range"))
}

pub fn acquire(keytab_path: &Path) -> Result<Auth> {
    if keytab_path != Path::new(KEYTAB_PATH) {
        return Err(Error("auth-keytab-path"));
    }
    let before = keytab_metadata(keytab_path)?;
    let keytab = Keytab::load(keytab_path).map_err(|_| Error("auth-keytab-load"))?;
    let after = keytab_metadata(keytab_path)?;
    let keytab_file_identity_stable = same_file_identity(&before, &after);
    if !keytab_file_identity_stable {
        return Err(Error("auth-keytab-changed"));
    }

    // The fixture creates exactly one client key with ktadd -norandkey after
    // addprinc -randkey. Unexpected identities, versions or algorithms refuse.
    let keys = keytab.keys();
    if keys.len() != 1 {
        return Err(Error("auth-keytab-inventory"));
    }
    let key = keys.first().ok_or(Error("auth-keytab-inventory"))?;
    let keytab_identity_bound = key.principal == "coexist" && key.realm == REALM;
    if !keytab_identity_bound
        || key.kvno != EXPECTED_KVNO
        || key.enctype.etype() != ENCTYPE
        || key.key.len() != KEY_BYTES
    {
        return Err(Error("auth-keytab-key-policy"));
    }
    let keytab_file_bytes = after.len();
    let keytab_entry_count = keys.len();
    let keytab_kvno = key.kvno;
    let keytab_key_enctype = key.enctype.etype();
    let keytab_key_bytes = key.key.len();

    let profile = Krb5Conf::parse(PROFILE).map_err(|_| Error("auth-profile-parse"))?;
    let kdc = KdcClient::from_config(&profile, REALM)
        .map_err(|_| Error("auth-profile-client"))?
        .with_udp(false)
        .with_enctypes(&[ENCTYPE])
        .with_spake_groups(&[])
        .with_timeout(Duration::from_secs(3))
        .with_lifetime(Duration::from_secs(300))
        .with_renew_lifetime(None)
        .with_forwardable(false)
        .with_proxiable(false);
    let client = Principal::parse("coexist@PRISENA.DUAL.NORMAL")
        .map_err(|_| Error("auth-client-principal"))?;
    let nn_service = Principal::parse("nn/localhost@PRISENA.DUAL.NORMAL")
        .map_err(|_| Error("auth-nn-principal"))?;
    let dn_service = Principal::parse("dn/localhost@PRISENA.DUAL.NORMAL")
        .map_err(|_| Error("auth-dn-principal"))?;

    let tgt = kdc
        .login_with_keytab(&client, &keytab)
        .map_err(|_| Error("auth-as-exchange"))?;
    let tgt_evidence = admit_credential(&tgt, &["krbtgt", REALM], now()?)?;
    // Ordinary Drop does not guarantee erasure. No cache is written.
    drop(keytab);

    // The public API supports canonicalization and referrals. The fixed
    // DNS-off profile has no other realm endpoint; every returned actual
    // Ticket identity is independently checked below. This normal fixture
    // does not claim strict one-request TGS behavior.
    let nn = kdc
        .service_ticket(&tgt, &nn_service)
        .map_err(|_| Error("auth-nn-tgs-exchange"))?;
    let nn_evidence = admit_credential(&nn, &["nn", "localhost"], now()?)?;
    let dn = kdc
        .service_ticket(&tgt, &dn_service)
        .map_err(|_| Error("auth-dn-tgs-exchange"))?;
    let dn_evidence = admit_credential(&dn, &["dn", "localhost"], now()?)?;
    drop(tgt);
    let final_metadata = keytab_metadata(keytab_path)?;
    if !same_file_identity(&before, &final_metadata) {
        return Err(Error("auth-keytab-changed"));
    }

    Ok(Auth {
        nn,
        dn,
        evidence: AuthEvidence {
            keytab_file_bytes,
            keytab_entry_count,
            keytab_kvno,
            keytab_key_enctype,
            keytab_key_bytes,
            keytab_identity_bound,
            keytab_file_identity_stable,
            tgt: tgt_evidence,
            nn: nn_evidence,
            dn: dn_evidence,
        },
    })
}

fn keytab_metadata(path: &Path) -> Result<Metadata> {
    let metadata = fs::symlink_metadata(path).map_err(|_| Error("auth-keytab-stat"))?;
    if !metadata.file_type().is_file()
        || metadata.file_type().is_symlink()
        || metadata.mode() & 0o7777 != 0o600
        || metadata.uid() != 0
        || metadata.len() < 2
        || metadata.len() > MAX_KEYTAB_BYTES
    {
        return Err(Error("auth-keytab-file-policy"));
    }
    Ok(metadata)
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

fn principal_matches(principal: &Principal, components: &[&str]) -> bool {
    principal.realm == REALM
        && principal.components.len() == components.len()
        && principal
            .components
            .iter()
            .zip(components)
            .all(|(actual, expected)| actual.as_str() == *expected)
}

fn admit_credential(
    credential: &Credentials,
    expected_service: &[&str],
    acquired_at: i64,
) -> Result<CredentialEvidence> {
    if credential.ticket.is_empty() || credential.ticket.len() > MAX_TICKET_BYTES {
        return Err(Error("auth-ticket-bytes"));
    }
    let actual_ticket_server = credential
        .ticket_server()
        .ok_or(Error("auth-ticket-server-decode"))?;
    let client_identity_bound = principal_matches(&credential.client, &["coexist"]);
    let reported_server_identity_bound = principal_matches(&credential.server, expected_service);
    let ticket_server_identity_bound = principal_matches(&actual_ticket_server, expected_service);
    if !client_identity_bound || !reported_server_identity_bound || !ticket_server_identity_bound {
        return Err(Error("auth-ticket-identity"));
    }
    let ticket_enctype = credential.ticket_enctype;
    let session_key_enctype = credential.session_key.enctype();
    let session_key_bytes = credential.session_key.bytes().len();
    if ticket_enctype != ENCTYPE || session_key_enctype != ENCTYPE || session_key_bytes != KEY_BYTES
    {
        return Err(Error("auth-ticket-algorithm"));
    }
    let valid_from = credential.starttime.unwrap_or(credential.authtime);
    let valid_at_acquisition = acquired_at >= 0
        && credential.authtime >= 0
        && credential.authtime <= acquired_at
        && valid_from >= credential.authtime
        && valid_from <= acquired_at
        && acquired_at < credential.endtime
        && valid_from < credential.endtime
        && !credential.is_invalid();
    if !valid_at_acquisition {
        return Err(Error("auth-ticket-time"));
    }

    Ok(CredentialEvidence {
        ticket_enctype,
        ticket_bytes: credential.ticket.len(),
        session_key_enctype,
        session_key_bytes,
        client_identity_bound,
        reported_server_identity_bound,
        ticket_server_identity_bound,
        valid_at_acquisition,
    })
}
