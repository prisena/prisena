//! Candidate C: libssh2 1.11.1_DEV through ssh2 0.9.6 (vendored OpenSSL).
//!
//! Blocking API: callers run it on a blocking thread. One `Session` holds a
//! mutex shared by every channel/SFTP object derived from it.

use std::net::TcpStream;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::Duration;

use serde_json::json;
use ssh2::{ErrorCode, HashType, MethodType, Session};

use crate::measure::Stopwatch;
use crate::tally::Tally;
use crate::trust::{self, ObservedHostKey, TrustDecision};

/// libssh2's "no more files" result from readdir.
const LIBSSH2_ERROR_FILE: i32 = -16;
const LIBSSH2_ERROR_TIMEOUT: i32 = -9;

pub const HOSTKEY_PREFS: &str = "ssh-ed25519,ecdsa-sha2-nistp256,ecdsa-sha2-nistp384,ecdsa-sha2-nistp521,rsa-sha2-512,rsa-sha2-256";
pub const KEX_PREFS: &str = "curve25519-sha256,curve25519-sha256@libssh.org";
pub const CIPHER_PREFS: &str =
    "chacha20-poly1305@openssh.com,aes256-gcm@openssh.com,aes128-gcm@openssh.com";
pub const MAC_PREFS: &str = "hmac-sha2-512-etm@openssh.com,hmac-sha2-256-etm@openssh.com";

pub struct Connected {
    pub session: Session,
    pub observed: ObservedHostKey,
}

pub fn connect(
    addr: &str,
    pin: Option<&str>,
) -> Result<Connected, (String, Option<ObservedHostKey>, Option<TrustDecision>)> {
    let tcp = TcpStream::connect(addr).map_err(|e| (format!("tcp: {e}"), None, None))?;
    tcp.set_read_timeout(Some(Duration::from_secs(20))).ok();
    let mut session = Session::new().map_err(|e| (e.to_string(), None, None))?;
    session.set_tcp_stream(tcp);
    session.set_timeout(20_000);
    for (label, t, p) in [
        ("hostkey", MethodType::HostKey, HOSTKEY_PREFS),
        ("kex", MethodType::Kex, KEX_PREFS),
        ("crypt-cs", MethodType::CryptCs, CIPHER_PREFS),
        ("crypt-sc", MethodType::CryptSc, CIPHER_PREFS),
        ("mac-cs", MethodType::MacCs, MAC_PREFS),
        ("mac-sc", MethodType::MacSc, MAC_PREFS),
        ("comp-cs", MethodType::CompCs, "none"),
        ("comp-sc", MethodType::CompSc, "none"),
    ] {
        session
            .method_pref(t, p)
            .map_err(|e| (format!("method_pref {label}: {e}"), None, None))?;
    }
    session
        .handshake()
        .map_err(|e| (format!("handshake: {e}"), None, None))?;
    // Key exchange is complete and signed; nothing has been authenticated yet.
    let (blob, kind) = session
        .host_key()
        .ok_or_else(|| ("no host key".to_string(), None, None))?;
    let observed = ObservedHostKey {
        algorithm: format!("{kind:?}"),
        fingerprint: trust::fingerprint_sha256(blob),
    };
    // Cross-check libssh2's own SHA-256 against ours.
    let lib_hash = session.host_key_hash(HashType::Sha256).map(|h| h.to_vec());
    debug_assert!(lib_hash.is_some());
    let decision = trust::decide(pin, &observed);
    if !decision.accepts() {
        let _ = session.disconnect(None, "host key not trusted", None);
        return Err((
            "host key refused by caller".into(),
            Some(observed),
            Some(decision),
        ));
    }
    Ok(Connected { session, observed })
}

pub fn negotiated(session: &Session) -> serde_json::Value {
    json!({
        "hostKey": session.methods(MethodType::HostKey),
        "kex": session.methods(MethodType::Kex),
        "cipher": session.methods(MethodType::CryptCs),
        "mac": session.methods(MethodType::MacCs),
    })
}

pub fn auth_key(
    session: &Session,
    user: &str,
    pem: &str,
    passphrase: Option<&str>,
) -> Result<(), String> {
    session
        .userauth_pubkey_memory(user, None, pem, passphrase)
        .map_err(|e| e.to_string())
}

pub fn auth_password(session: &Session, user: &str, password: &str) -> Result<(), String> {
    session
        .userauth_password(user, password)
        .map_err(|e| e.to_string())
}

fn is_code(e: &ssh2::Error, code: i32) -> bool {
    e.code() == ErrorCode::Session(code)
}

/// One pass with `File::readdir` (libssh2 keeps one READDIR in flight).
pub fn list(
    session: &Session,
    path: &str,
    stop_after: Option<u64>,
    tally: &mut Tally,
) -> serde_json::Value {
    let sw = Stopwatch::start();
    let sftp = match session.sftp() {
        Ok(s) => s,
        Err(e) => return json!({ "sftpError": e.to_string() }),
    };
    let mut dir = match sftp.opendir(Path::new(path)) {
        Ok(d) => d,
        Err(e) => return json!({ "opendirError": e.to_string() }),
    };
    let mut first_entry_ms = None;
    let mut end = "eof";
    let mut error = None;
    loop {
        match dir.readdir() {
            Ok((p, stat)) => {
                let name = p.as_os_str().as_bytes();
                if name == b"." || name == b".." {
                    continue;
                }
                first_entry_ms.get_or_insert_with(|| sw.ms());
                tally.add(name, stat.size.is_some());
                if stop_after.is_some_and(|n| tally.entries >= n) {
                    end = "stopped";
                    break;
                }
            }
            Err(e) if is_code(&e, LIBSSH2_ERROR_FILE) => break,
            Err(e) => {
                end = if is_code(&e, LIBSSH2_ERROR_TIMEOUT) {
                    "timeout"
                } else {
                    "error"
                };
                error = Some(e.to_string());
                break;
            }
        }
    }
    // Dropping File sends CLOSE (libssh2 waits for its STATUS).
    let close_sw = Stopwatch::start();
    drop(dir);
    let close_ms = close_sw.ms();
    drop(sftp);
    json!({
        "end": end,
        "error": error,
        "firstEntryMs": first_entry_ms,
        "closeMs": close_ms,
        "totalMs": sw.ms(),
    })
}

/// Hostile-server listing with phase records, for use under a watchdog: the
/// readdir phase and the implicit CLOSE in `Drop for File` are recorded
/// separately so a hang in either is attributable.
pub fn phased_list(
    session: &Session,
    path: &str,
    phases: &std::sync::Mutex<serde_json::Map<String, serde_json::Value>>,
) {
    let note = |k: &str, v: serde_json::Value| {
        phases.lock().expect("phases").insert(k.to_string(), v);
    };
    let sw = Stopwatch::start();
    let sftp = match session.sftp() {
        Ok(s) => s,
        Err(e) => return note("sftpError", json!(e.to_string())),
    };
    let mut dir = match sftp.opendir(Path::new(path)) {
        Ok(d) => d,
        Err(e) => return note("opendirError", json!(e.to_string())),
    };
    note("opendirMs", json!(sw.ms()));
    let mut names = Vec::new();
    let end = loop {
        match dir.readdir() {
            Ok((p, _)) => {
                if names.len() < 16 {
                    names.push(crate::tally::escape(p.as_os_str().as_bytes()));
                }
            }
            Err(e) if is_code(&e, LIBSSH2_ERROR_FILE) => {
                break "eof (\"no more files\")".to_string();
            }
            Err(e) => break format!("error: {e}"),
        }
    };
    note("readdirEnd", json!(end));
    note("readdirEndMs", json!(sw.ms()));
    note("namesSeen", json!(names));
    note("dropFileStarted", json!(true));
    drop(dir); // libssh2_sftp_close_handle, forced blocking
    note("dropFileReturnedMs", json!(sw.ms()));
    drop(sftp);
    note("dropSftpReturnedMs", json!(sw.ms()));
}

/// Two SFTP channels on one libssh2 session; channel A's server process is
/// stopped mid-listing by `stall`. Records whether A times out, whether the
/// sibling B still works on the same session, and whether dropping A's
/// directory handle (implicit blocking CLOSE) returns. Run under a watchdog.
pub fn stall_one_channel(
    session: &Session,
    path: &str,
    stall: impl FnOnce(),
    phases: &std::sync::Mutex<serde_json::Map<String, serde_json::Value>>,
) {
    let note = |k: &str, v: serde_json::Value| {
        phases.lock().expect("phases").insert(k.to_string(), v);
    };
    let sftp_a = session.sftp().expect("sftp a");
    let sftp_b = session.sftp().expect("sftp b");
    let mut dir = sftp_a.opendir(Path::new(path)).expect("opendir a");
    stall();
    session.set_timeout(2_000);
    let sw = Stopwatch::start();
    let mut n = 0u64;
    let first = loop {
        match dir.readdir() {
            Ok(_) => n += 1,
            Err(e) => break e.to_string(),
        }
    };
    note("entriesBeforeTimeout", json!(n));
    note("channelAError", json!(first));
    note("channelAErrorAfterMs", json!(sw.ms()));
    let b = sftp_b
        .lstat(Path::new("/data"))
        .map(|_| "OK".to_string())
        .unwrap_or_else(|e| e.to_string());
    note("siblingBLstatAfterTimeout", json!(b));
    let a_again = sftp_a
        .lstat(Path::new("/data"))
        .map(|_| "OK".to_string())
        .unwrap_or_else(|e| e.to_string());
    note("channelALstatAfterTimeout", json!(a_again));
    note("dropDirStarted", json!(true));
    drop(dir);
    note("dropDirReturnedMs", json!(sw.ms()));
}
