//! Scenario dispatcher. Every scenario prints one JSON object; `run.sh`
//! stores it under `results/`. Evidence classes are labelled in the output:
//! `measured` values come from this run against the container.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use crate::env::Harness;
use crate::measure::{self, Stopwatch};
use crate::mini::wire::{self, Limits};
use crate::mini::{Engine, ListOptions, RusshPipe};
use crate::tally::{Tally, escape};
use crate::transport::{self, AuthOutcome, Credential, TransportLimits};
use crate::{alloc_track, server};

pub const NAMES: &[&str] = &[
    "auth",
    "hostkey-change",
    "list",
    "behaviors",
    "cancel",
    "channels",
    "evil",
    "cleanup",
];

pub async fn run(name: &str, args: &[String]) -> Value {
    let h = Harness::from_env();
    match name {
        "auth" => auth(&h).await,
        "hostkey-change" => hostkey_change(&h).await,
        "list" => list(&h, args).await,
        "behaviors" => behaviors(&h, args).await,
        "cancel" => cancel(&h).await,
        "channels" => channels(&h).await,
        "evil" => evil(&h, args).await,
        "cleanup" => cleanup(&h).await,
        other => json!({ "error": format!("unknown scenario {other}"), "known": NAMES }),
    }
}

/// serde's externally tagged `Result` shape (`{"Ok": ..}` / `{"Err": ..}`),
/// spelled out so the lane-B build (whose graph has no `serde` facade
/// enabling `serde_core/result`) serializes the same JSON.
fn result_json<T: Into<Value>, E: Into<Value>>(r: Result<T, E>) -> Value {
    match r {
        Ok(v) => json!({ "Ok": v.into() }),
        Err(e) => json!({ "Err": e.into() }),
    }
}

fn arg<'a>(args: &'a [String], key: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == key)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn deadline(secs: u64) -> Instant {
    Instant::now() + Duration::from_secs(secs)
}

fn pin(h: &Harness) -> String {
    // The pinned value is the fingerprint the user confirmed out of band; the
    // harness's out-of-band truth is ssh-keygen's output for the ed25519 key.
    h.expected_host_fingerprints()[0].clone()
}

fn password(h: &Harness) -> Credential {
    Credential::Password(h.password())
}

async fn browse_session(
    h: &Harness,
    limits: TransportLimits,
) -> russh::client::Handle<transport::PinningHandler> {
    transport::connect_authenticated(&h.addr, &pin(h), &h.user, &password(h), limits).await
}

async fn mini_engine(
    handle: &russh::client::Handle<transport::PinningHandler>,
    limits: Limits,
) -> Engine<RusshPipe> {
    let ch = transport::open_sftp_channel(handle)
        .await
        .expect("sftp channel");
    Engine::start(RusshPipe { ch }, limits, deadline(10))
        .await
        .expect("sftp start")
}

// ---------------------------------------------------------------------------
// 1. Authentication surface and host-key trust (D6)

async fn auth(h: &Harness) -> Value {
    let expected = h.expected_host_fingerprints();
    let limits = TransportLimits::default();
    let mut out = serde_json::Map::new();

    // Ambient decoys: run.sh points HOME at a decoy tree whose ~/.ssh/config,
    // known_hosts and id_ed25519 would change behaviour if read, and points
    // SSH_AUTH_SOCK at the listener below, which counts connections.
    let agent_path = std::env::var("SSH_AUTH_SOCK").ok();
    let agent = agent_path.as_ref().map(|p| {
        let _ = std::fs::remove_file(p);
        tokio::net::UnixListener::bind(p).expect("decoy agent socket")
    });
    let agent_hits = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    if let Some(listener) = agent {
        let hits = agent_hits.clone();
        tokio::spawn(async move {
            while listener.accept().await.is_ok() {
                hits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        });
    }

    // russh: first contact is refused and reports the key for confirmation.
    let first = transport::connect(&h.addr, None, limits).await;
    let first_json = match &first {
        Ok(_) => json!({ "unexpected": "connected without a pin" }),
        Err(f) => json!({
            "error": f.error,
            "decision": f.decision.as_ref().map(|d| d.as_str()),
            "observedAlgorithm": f.observed.as_ref().map(|o| o.algorithm.clone()),
            "observedFingerprintMatchesOutOfBand": f.observed.as_ref().map(|o| expected.contains(&o.fingerprint)),
        }),
    };
    out.insert("russhFirstContact".into(), first_json);
    let observed_fp = first
        .err()
        .and_then(|f| f.observed)
        .map(|o| o.fingerprint)
        .expect("observed key");

    // Pinned: accepted. Then each in-memory credential.
    let pinned = transport::connect(&h.addr, Some(&observed_fp), limits)
        .await
        .expect("pinned connect");
    out.insert(
        "russhPinned".into(),
        json!({ "decision": pinned.decision.as_str(), "observedAlgorithm": pinned.observed.algorithm }),
    );
    drop(pinned);
    let mut creds = Vec::new();
    for key in ["id_ed25519", "id_ecdsa", "id_rsa"] {
        let cred = Credential::Key {
            openssh_text: h.private_key(key),
            passphrase: Some(h.passphrase()),
        };
        let mut c = transport::connect(&h.addr, Some(&observed_fp), limits)
            .await
            .expect("pinned connect");
        let r = transport::authenticate(&mut c.handle, &h.user, &cred)
            .await
            .map(|o| o.label());
        creds.push(json!({ "credential": format!("{key} (OpenSSH format, passphrase)"), "result": format!("{r:?}") }));
        let _ = c
            .handle
            .disconnect(russh::Disconnect::ByApplication, "", "")
            .await;
    }
    {
        let wrong = Credential::Key {
            openssh_text: h.private_key("id_ed25519"),
            passphrase: Some(zeroize::Zeroizing::new("not-the-passphrase".into())),
        };
        let mut c = transport::connect(&h.addr, Some(&observed_fp), limits)
            .await
            .expect("pinned connect");
        let r = transport::authenticate(&mut c.handle, &h.user, &wrong)
            .await
            .map(|o| o.label());
        creds.push(
            json!({ "credential": "id_ed25519 wrong passphrase", "result": format!("{r:?}") }),
        );
        let missing = Credential::Key {
            openssh_text: h.private_key("id_ed25519"),
            passphrase: None,
        };
        let r = transport::authenticate(&mut c.handle, &h.user, &missing)
            .await
            .map(|o| o.label());
        creds.push(
            json!({ "credential": "id_ed25519 passphrase withheld", "result": format!("{r:?}") }),
        );
    }
    for (label, cred) in [
        ("password", password(h)),
        (
            "wrong password",
            Credential::Password(zeroize::Zeroizing::new("wrong".into())),
        ),
    ] {
        let mut c = transport::connect(&h.addr, Some(&observed_fp), limits)
            .await
            .expect("pinned connect");
        let r = transport::authenticate(&mut c.handle, &h.user, &cred)
            .await
            .map(|o| o.label());
        creds.push(json!({ "credential": label, "result": format!("{r:?}") }));
    }
    out.insert("russhCredentials".into(), json!(creds));

    // Weak-only server (HostKeyAlgorithms ssh-rsa): hardened lists refuse it.
    let weak = transport::connect(&h.weak_addr, None, limits).await;
    out.insert(
        "russhWeakServerHardened".into(),
        json!({ "connected": weak.is_ok(), "error": weak.as_ref().err().map(|e| e.error.clone()) }),
    );
    let weak_default =
        transport::connect_with(&h.weak_addr, None, russh::client::Config::default()).await;
    out.insert(
        "russhWeakServerLibraryDefaults".into(),
        json!({
            "reachedHostKeyCheck": weak_default.as_ref().err().and_then(|e| e.observed.as_ref()).is_some(),
            "observedAlgorithm": weak_default.as_ref().err().and_then(|e| e.observed.as_ref()).map(|o| o.algorithm.clone()),
            "matchesWeakKey": weak_default.as_ref().err().and_then(|e| e.observed.as_ref()).map(|o| o.fingerprint == h.weak_host_fingerprint()),
        }),
    );

    out.insert(
        "ambientDecoys".into(),
        json!({
            // The decoy tree's location is per-run and machine-specific; only
            // whether HOME pointed at it is reported.
            "homeIsDecoyTree": std::env::var("HOME").is_ok_and(|h| h.ends_with("/decoy-home")),
            "decoyFilesPresent": std::env::var("HOME").is_ok_and(|h| {
                ["config", "known_hosts", "id_ed25519"]
                    .iter()
                    .all(|f| std::path::Path::new(&h).join(".ssh").join(f).is_file())
            }),
            "agentSocketConfigured": agent_path.is_some(),
            "agentConnectionsDuringRussh": agent_hits.load(std::sync::atomic::Ordering::SeqCst),
        }),
    );

    #[cfg(feature = "ssh2-candidate")]
    {
        let addr = h.addr.clone();
        let weak_addr = h.weak_addr.clone();
        let user = h.user.clone();
        let keys: Vec<(String, zeroize::Zeroizing<String>)> = ["id_ed25519", "id_ecdsa", "id_rsa"]
            .iter()
            .map(|k| (k.to_string(), h.private_key(k)))
            .collect();
        let pass = h.passphrase();
        let pw = h.password();
        let expected2 = expected.clone();
        let v = tokio::task::spawn_blocking(move || {
            use crate::cand_ssh2 as c2;
            let first = c2::connect(&addr, None);
            let observed = first.as_ref().err().and_then(|e| e.1.clone()).expect("ssh2 observed key");
            let mut creds = Vec::new();
            for (name, pem) in &keys {
                let c = c2::connect(&addr, Some(&observed.fingerprint)).map_err(|e| e.0).expect("ssh2 pinned");
                let r = c2::auth_key(&c.session, &user, pem, Some(pass.as_str()));
                creds.push(json!({ "credential": format!("{name} (OpenSSH format, passphrase)"), "result": format!("{r:?}") }));
            }
            let c = c2::connect(&addr, Some(&observed.fingerprint)).map_err(|e| e.0).expect("ssh2 pinned");
            let wrong = c2::auth_key(&c.session, &user, &keys[0].1, Some("not-the-passphrase"));
            creds.push(json!({ "credential": "id_ed25519 wrong passphrase", "result": format!("{wrong:?}") }));
            let c = c2::connect(&addr, Some(&observed.fingerprint)).map_err(|e| e.0).expect("ssh2 pinned");
            let mut negotiated = c2::negotiated(&c.session);
            negotiated["pinnedObservedAlgorithm"] = json!(c.observed.algorithm.clone());
            let r = c2::auth_password(&c.session, &user, pw.as_str());
            creds.push(json!({ "credential": "password", "result": format!("{r:?}") }));
            let weak = c2::connect(&weak_addr, None);
            json!({
                "firstContact": {
                    "decision": first.as_ref().err().and_then(|e| e.2.as_ref()).map(|d| d.as_str()),
                    "observedAlgorithm": observed.algorithm,
                    "observedFingerprintMatchesOutOfBand": expected2.contains(&observed.fingerprint),
                },
                "negotiated": negotiated,
                "credentials": creds,
                "weakServerHardened": { "connected": weak.is_ok(), "error": weak.err().map(|e| e.0) },
            })
        })
        .await
        .expect("ssh2 auth thread");
        out.insert("ssh2".into(), v);
        out.insert(
            "ambientDecoysAfterSsh2".into(),
            json!({ "agentConnectionsTotal": agent_hits.load(std::sync::atomic::Ordering::SeqCst) }),
        );
    }
    Value::Object(out)
}

/// Rotates the server's host keys (destructive for later runs; run last).
async fn hostkey_change(h: &Harness) -> Value {
    let old = pin(h);
    let before = transport::connect(&h.addr, Some(&old), TransportLimits::default()).await;
    let before_ok = before.is_ok();
    drop(before);
    let new_fps = server::rotate_host_keys(h);
    let after = transport::connect(&h.addr, Some(&old), TransportLimits::default()).await;
    let after_json = match &after {
        Ok(_) => json!({ "unexpected": "connected with a stale pin" }),
        Err(f) => json!({
            "error": f.error,
            "decision": f.decision.as_ref().map(|d| d.as_str()),
            "observedIsNewKey": f.observed.as_ref().map(|o| new_fps.contains(&o.fingerprint)),
        }),
    };
    #[cfg(feature = "ssh2-candidate")]
    let ssh2 = {
        let addr = h.addr.clone();
        let old2 = old.clone();
        let new2 = new_fps.clone();
        tokio::task::spawn_blocking(
            move || match crate::cand_ssh2::connect(&addr, Some(&old2)) {
                Ok(_) => json!({ "unexpected": "connected with a stale pin" }),
                Err((e, obs, dec)) => json!({
                    "error": e,
                    "decision": dec.map(|d| d.as_str()),
                    "observedIsNewKey": obs.map(|o| new2.contains(&o.fingerprint)),
                }),
            },
        )
        .await
        .expect("ssh2 thread")
    };
    #[cfg(not(feature = "ssh2-candidate"))]
    let ssh2 = Value::Null;
    json!({ "pinnedBeforeRotation": before_ok, "russhAfterRotation": after_json, "ssh2AfterRotation": ssh2 })
}

// ---------------------------------------------------------------------------
// 2. One measured listing pass per process

async fn list(h: &Harness, args: &[String]) -> Value {
    let engine = arg(args, "--engine").unwrap_or("mini").to_string();
    let dir = arg(args, "--dir").unwrap_or("/data/d100k").to_string();
    let readahead: u32 = arg(args, "--readahead")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let stop_after: Option<u64> = arg(args, "--stop-after").and_then(|v| v.parse().ok());
    let before = measure::resources();
    let mut tally = Tally::default();
    alloc_track::reset_peaks();
    let sw = Stopwatch::start();
    let engine_report = match engine.as_str() {
        "mini" => {
            let handle = browse_session(h, TransportLimits::default()).await;
            let mut e = mini_engine(&handle, Limits::default()).await;
            let t = Stopwatch::start();
            let opts = ListOptions {
                readahead,
                deadline: deadline(600),
                stop_after_entries: stop_after,
            };
            let rep = e
                .list_dir(dir.as_bytes(), opts, |n, a| tally.add(n, a.size.is_some()))
                .await;
            let pass_ms = t.ms();
            let during = server::probe(h);
            let stats = e.stats.clone();
            let retire = e.retire(Duration::from_secs(3)).await;
            let _ = handle
                .disconnect(russh::Disconnect::ByApplication, "", "")
                .await;
            json!({
                "report": rep.map(|r| r.to_json()).unwrap_or_else(|e| json!({ "error": e.to_string() })),
                "passMs": pass_ms,
                "engineStats": format!("{stats:?}"),
                "serverAfterPass": during,
                "channelRetire": retire.to_json(),
            })
        }
        #[cfg(feature = "russh-sftp-candidate")]
        "russh-sftp" => {
            let handle = browse_session(h, TransportLimits::default()).await;
            let s = crate::cand_russh_sftp::start(&handle, 60).await;
            let rep =
                crate::cand_russh_sftp::list(&s, &dir, readahead as usize, stop_after, &mut tally)
                    .await;
            let during = server::probe(h);
            let _ = s.close_session();
            drop(s);
            let _ = handle
                .disconnect(russh::Disconnect::ByApplication, "", "")
                .await;
            json!({ "report": rep, "serverAfterPass": during })
        }
        #[cfg(feature = "openssh-sftp-candidate")]
        "openssh-sftp" => {
            let handle = browse_session(h, TransportLimits::default()).await;
            match crate::cand_openssh_sftp::start(&handle).await {
                Ok(sftp) => {
                    let rep = crate::cand_openssh_sftp::list(&sftp, &dir, &mut tally).await;
                    let during = server::probe(h);
                    let close = sftp.close().await.map_err(|e| e.to_string());
                    let _ = handle
                        .disconnect(russh::Disconnect::ByApplication, "", "")
                        .await;
                    json!({ "report": rep, "serverAfterPass": during, "close": format!("{close:?}") })
                }
                Err(e) => json!({ "startError": e }),
            }
        }
        #[cfg(feature = "ssh2-candidate")]
        "ssh2" => {
            let addr = h.addr.clone();
            let p = pin(h);
            let user = h.user.clone();
            let pw = h.password();
            let (rep, t) = tokio::task::spawn_blocking(move || {
                let mut t = Tally::default();
                let c = crate::cand_ssh2::connect(&addr, Some(&p))
                    .map_err(|e| e.0)
                    .expect("ssh2 connect");
                crate::cand_ssh2::auth_password(&c.session, &user, pw.as_str()).expect("ssh2 auth");
                let r = crate::cand_ssh2::list(&c.session, &dir, stop_after, &mut t);
                let _ = c.session.disconnect(None, "done", None);
                (r, t)
            })
            .await
            .expect("ssh2 thread");
            tally = t;
            json!({ "report": rep })
        }
        other => json!({ "error": format!("unknown engine {other}") }),
    };
    let wall_ms = sw.ms();
    tokio::time::sleep(Duration::from_millis(300)).await;
    json!({
        "evidence": "measured",
        "engine": engine,
        "dir": arg(args, "--dir").unwrap_or("/data/d100k"),
        "readahead": readahead,
        "stopAfter": stop_after,
        "wallMs": wall_ms,
        "tally": tally.to_json(),
        "engineReport": engine_report,
        "clientBefore": before,
        "clientAfter": measure::resources(),
        "serverAfterDisconnect": server::probe(h),
    })
}

// ---------------------------------------------------------------------------
// 3. OpenSSH behaviours: lstat-skip EOF, NO_SUCH_FILE ambiguity, raw names

async fn behaviors(h: &Harness, args: &[String]) -> Value {
    let engine = arg(args, "--engine").unwrap_or("mini").to_string();
    let deep = std::fs::read_to_string(h.secrets.join("deep_path"))
        .unwrap_or_default()
        .trim()
        .to_string();
    let probes: Vec<(&str, String)> = vec![
        ("existing", "/data/lookup/regular.txt".into()),
        ("ENOENT leaf", "/data/lookup/missing".into()),
        (
            "ENOTDIR parent is a file",
            "/data/lookup/regular.txt/child".into(),
        ),
        (
            "ELOOP parent is a symlink loop",
            "/data/lookup/loop/child".into(),
        ),
        ("EACCES parent not searchable", "/data/noexec/f00".into()),
    ];
    let truth_noexec = server::readdir_count(h, "/data/noexec");
    let truth_deep = server::readdir_count(h, &deep);
    let truth_nonutf8 = server::readdir_count(h, "/data/nonutf8");
    let v = match engine.as_str() {
        "mini" => {
            let handle = browse_session(h, TransportLimits::default()).await;
            let mut e = mini_engine(&handle, Limits::default()).await;
            let mut listings = serde_json::Map::new();
            for (label, dir) in [
                ("noexec", "/data/noexec".to_string()),
                ("deep", deep.clone()),
                ("nonutf8", "/data/nonutf8".into()),
            ] {
                let mut names = Vec::new();
                let opts = ListOptions {
                    readahead: 2,
                    deadline: deadline(30),
                    stop_after_entries: None,
                };
                let rep = e
                    .list_dir(dir.as_bytes(), opts, |n, a| {
                        names.push((n.to_vec(), a.size))
                    })
                    .await
                    .expect("list");
                let mut lstat_by_raw_name = Vec::new();
                if label == "nonutf8" {
                    for (n, _) in &names {
                        let mut p = dir.as_bytes().to_vec();
                        p.push(b'/');
                        p.extend_from_slice(n);
                        let r = e.lstat(&p, deadline(10)).await.expect("lstat");
                        lstat_by_raw_name.push(json!({
                            "name": escape(n),
                            "lstat": r.map(|_| "OK".to_string()).unwrap_or_else(|s| s.code_name().to_string()),
                        }));
                    }
                }
                listings.insert(
                    label.into(),
                    json!({
                        "report": rep.to_json(),
                        "names": names.iter().map(|(n, s)| json!({ "name": escape(n), "size": s })).collect::<Vec<_>>(),
                        "lstatByRawName": lstat_by_raw_name,
                    }),
                );
            }
            let mut lookups = Vec::new();
            for (label, p) in &probes {
                let r = e.lstat(p.as_bytes(), deadline(10)).await.expect("lstat");
                lookups.push(json!({
                    "case": label,
                    "path": p,
                    "status": r.map(|_| "OK".to_string()).unwrap_or_else(|s| s.code_name().to_string()),
                }));
            }
            let realpath = e.realpath(b".", deadline(10)).await.expect("realpath");
            let limits = e.openssh_limits(deadline(10)).await.expect("limits");
            let ext: Vec<String> = e.extensions.iter().map(|(n, _)| escape(n)).collect();
            let _ = e.retire(Duration::from_secs(3)).await;
            json!({
                "listings": listings,
                "lstatStatusMapping": lookups,
                "realpathDot": result_json(realpath.map(|p| escape(&p)).map_err(|s| s.code_name())),
                "opensshLimits": limits,
                "serverExtensions": ext,
            })
        }
        #[cfg(feature = "russh-sftp-candidate")]
        "russh-sftp" => {
            let handle = browse_session(h, TransportLimits::default()).await;
            let s = crate::cand_russh_sftp::start(&handle, 30).await;
            let mut noexec = Tally::default();
            let noexec_rep =
                crate::cand_russh_sftp::list(&s, "/data/noexec", 2, None, &mut noexec).await;
            let non_utf8 = crate::cand_russh_sftp::non_utf8(&s, "/data/nonutf8").await;
            let handles = crate::cand_russh_sftp::many_handles(&s, "/data/small", 130).await;
            let probe = || server::probe(h);
            let drop_future = crate::cand_russh_sftp::drop_future(&s, "/data/d100k", probe).await;
            json!({
                "noexec": { "report": noexec_rep, "tally": noexec.to_json() },
                "nonUtf8": non_utf8,
                "handles130": handles,
                "dropFuture": drop_future,
            })
        }
        #[cfg(feature = "ssh2-candidate")]
        "ssh2" => {
            let addr = h.addr.clone();
            let p = pin(h);
            let user = h.user.clone();
            let pw = h.password();
            tokio::task::spawn_blocking(move || {
                use std::os::unix::ffi::OsStrExt;
                let c = crate::cand_ssh2::connect(&addr, Some(&p)).map_err(|e| e.0).expect("ssh2 connect");
                crate::cand_ssh2::auth_password(&c.session, &user, pw.as_str()).expect("ssh2 auth");
                let sftp = c.session.sftp().expect("sftp");
                let mut names = Vec::new();
                let mut dir = sftp.opendir(std::path::Path::new("/data/nonutf8")).expect("opendir");
                while let Ok((pth, _)) = dir.readdir() {
                    names.push(pth.as_os_str().as_bytes().to_vec());
                }
                drop(dir);
                names.retain(|n| n != b"." && n != b"..");
                let lst: Vec<Value> = names
                    .iter()
                    .map(|n| {
                        let mut p = b"/data/nonutf8/".to_vec();
                        p.extend_from_slice(n);
                        let path = std::path::Path::new(std::ffi::OsStr::from_bytes(&p));
                        json!({ "name": escape(n), "lstat": sftp.lstat(path).map(|_| "OK".to_string()).unwrap_or_else(|e| e.to_string()) })
                    })
                    .collect();
                let mut t = Tally::default();
                let noexec = crate::cand_ssh2::list(&c.session, "/data/noexec", None, &mut t);
                json!({ "nonUtf8": lst, "noexec": { "report": noexec, "tally": t.to_json() } })
            })
            .await
            .expect("ssh2 thread")
        }
        other => json!({ "error": format!("unknown engine {other}") }),
    };
    json!({
        "evidence": "measured",
        "engine": engine,
        "groundTruthReaddirOnly": { "noexec": truth_noexec, "deep": truth_deep, "nonutf8": truth_nonutf8 },
        "result": v,
    })
}

// ---------------------------------------------------------------------------
// 4. Cancellation settle and dropped-future settle (owned codec)

async fn cancel(h: &Harness) -> Value {
    let handle = browse_session(h, TransportLimits::default()).await;
    let mut e = mini_engine(&handle, Limits::default()).await;
    let baseline = server::probe(h);
    // (a) explicit cancel after 5,000 entries with 8 READDIRs in flight.
    let opts = ListOptions {
        readahead: 8,
        deadline: deadline(60),
        stop_after_entries: Some(5_000),
    };
    let t = Stopwatch::start();
    let rep = e
        .list_dir(b"/data/d1m", opts, |_, _| {})
        .await
        .expect("list");
    let settle_ms = t.ms();
    let after_cancel = server::probe(h);
    let reusable = e.lstat(b"/data", deadline(5)).await.map(|r| r.is_ok());
    // (b) drop the listing future mid-pass, then settle explicitly.
    let opts = ListOptions {
        readahead: 8,
        deadline: deadline(60),
        stop_after_entries: None,
    };
    let dropped = tokio::time::timeout(
        Duration::from_millis(40),
        e.list_dir(b"/data/d1m", opts, |_, _| {}),
    )
    .await
    .is_err();
    let outstanding_after_drop = e.outstanding();
    let handles_after_drop = e.open_handles();
    let during_drop = server::probe(h);
    let t = Stopwatch::start();
    let settled = e.close_all_handles(deadline(30)).await.map(|v| v.len());
    let settle_drop_ms = t.ms();
    let after_settle = server::probe(h);
    let retire = e.retire(Duration::from_secs(3)).await;
    let _ = handle
        .disconnect(russh::Disconnect::ByApplication, "", "")
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    json!({
        "evidence": "measured",
        "baselineServer": baseline,
        "explicitCancel": {
            "report": rep.to_json(),
            "settleMs": settle_ms,
            "serverAfterCancel": after_cancel,
            "dataFdsAfterCancel": server::data_fds(&after_cancel),
            "channelReusableLstat": format!("{reusable:?}"),
        },
        "droppedFuture": {
            "dropped": dropped,
            "outstandingAfterDrop": outstanding_after_drop,
            "openHandlesAfterDrop": handles_after_drop,
            "dataFdsDuringDrop": server::data_fds(&during_drop),
            "serverDuringDrop": during_drop,
            "settledHandles": format!("{settled:?}"),
            "settleMs": settle_drop_ms,
            "dataFdsAfterSettle": server::data_fds(&after_settle),
        },
        "channelRetire": retire.to_json(),
        "serverAfterDisconnect": server::probe(h),
    })
}

// ---------------------------------------------------------------------------
// 5. Channels: browse/read separation, stalled-channel retirement, and the
//    shared-session backpressure that couples channels.

async fn channels(h: &Harness) -> Value {
    let handle = browse_session(h, TransportLimits::default()).await;
    let mut out = serde_json::Map::new();

    // (a) Browse and read on separate channels of one connection, concurrently.
    {
        let mut browse = mini_engine(&handle, Limits::default()).await;
        let mut read = mini_engine(
            &handle,
            Limits {
                max_outstanding: 64,
                ..Limits::default()
            },
        )
        .await;
        let servers = server::sftp_server_count(&server::probe(h));
        let mut tally = Tally::default();
        let browse_fut = async {
            let opts = ListOptions {
                readahead: 4,
                deadline: deadline(120),
                stop_after_entries: None,
            };
            let t = Stopwatch::start();
            let r = browse
                .list_dir(b"/data/d100k", opts, |n, a| tally.add(n, a.size.is_some()))
                .await;
            (r.map(|r| r.to_json()).map_err(|e| e.to_string()), t.ms())
        };
        let read_fut = async {
            let t = Stopwatch::start();
            let f = read
                .open_read(b"/data/big.bin", deadline(10))
                .await
                .expect("open")
                .expect("open status");
            let (chunk, depth) = (32 * 1024u32, 16usize);
            let mut q = std::collections::VecDeque::new();
            let (mut off, mut got, mut eof) = (0u64, 0u64, false);
            while !eof || !q.is_empty() {
                while !eof && q.len() < depth {
                    q.push_back(read.send_read(f, off, chunk).await.expect("send read"));
                    off += chunk as u64;
                }
                let Some(id) = q.pop_front() else { break };
                match read
                    .await_read(id, chunk, deadline(60))
                    .await
                    .expect("read")
                {
                    Ok(d) => got += d.len() as u64,
                    Err(s) if s.code == wire::FX_EOF => eof = true,
                    Err(s) => panic!("read status {}", s.code_name()),
                }
            }
            let close = read.close(f, deadline(10)).await.map(|s| s.code_name());
            (got, format!("{close:?}"), t.ms())
        };
        let ((browse_rep, browse_ms), (bytes, close, read_ms)) = tokio::join!(browse_fut, read_fut);
        out.insert(
            "separateChannels".into(),
            json!({
                "sftpServerProcessesWithBothOpen": servers,
                "browse": { "report": result_json(browse_rep), "ms": browse_ms, "tally": tally.to_json() },
                "read": { "bytes": bytes, "close": close, "ms": read_ms },
            }),
        );
        browse.retire(Duration::from_secs(3)).await;
        read.retire(Duration::from_secs(3)).await;
    }

    // (b) A stalled channel times out and is retired; its sibling keeps working.
    {
        let before = server::sftp_server_pids(h);
        let mut a = mini_engine(&handle, Limits::default()).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        let with_a = server::sftp_server_pids(h);
        let a_pid = with_a
            .iter()
            .copied()
            .find(|p| !before.contains(p))
            .expect("channel A sftp-server pid");
        let mut b = mini_engine(&handle, Limits::default()).await;
        server::signal(h, a_pid, "STOP");
        let t = Stopwatch::start();
        let a_result = a.lstat(b"/data", deadline(2)).await;
        let a_err_ms = t.ms();
        let retire = a.retire(Duration::from_secs(3)).await;
        let b_lstat = b.lstat(b"/data", deadline(5)).await.map(|r| r.is_ok());
        let mut small = Tally::default();
        let b_list = b
            .list_dir(
                b"/data/small",
                ListOptions {
                    readahead: 2,
                    deadline: deadline(10),
                    stop_after_entries: None,
                },
                |n, at| small.add(n, at.size.is_some()),
            )
            .await
            .map(|r| r.to_json());
        let while_stopped = server::probe(h);
        server::signal(h, a_pid, "CONT");
        tokio::time::sleep(Duration::from_millis(800)).await;
        let after_cont = server::probe(h);
        let b_retire = b.retire(Duration::from_secs(3)).await;
        out.insert(
            "stalledChannelRetire".into(),
            json!({
                "channelAError": format!("{:?}", a_result.err()),
                "channelAErrorAfterMs": a_err_ms,
                "retireA": retire.to_json(),
                "siblingBLstatOk": format!("{b_lstat:?}"),
                "siblingBListSmall": result_json(b_list.map_err(|e| e.to_string())),
                "serverWhileAStopped": while_stopped,
                "serverAfterAContinued": after_cont,
                "retireB": b_retire.to_json(),
            }),
        );
    }

    // (c) Backpressure coupling: one channel whose replies are not consumed
    //     fills russh's per-channel queue and stalls the whole connection.
    {
        let mut r = mini_engine(
            &handle,
            Limits {
                max_outstanding: 512,
                ..Limits::default()
            },
        )
        .await;
        let mut b = mini_engine(&handle, Limits::default()).await;
        let f = r
            .open_read(b"/data/big.bin", deadline(10))
            .await
            .expect("open")
            .expect("open status");
        let chunk = 32 * 1024u32;
        let mut ids = Vec::new();
        for i in 0..256u64 {
            ids.push(
                r.send_read(f, i * chunk as u64, chunk)
                    .await
                    .expect("send read"),
            );
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        let t = Stopwatch::start();
        let b_first = b.realpath(b".", deadline(3)).await;
        let b_first_ms = t.ms();
        let blocked = matches!(b_first, Err(crate::mini::EngineError::Deadline));
        let t = Stopwatch::start();
        let mut drained = 0u64;
        for id in ids {
            if let Ok(Ok(d)) = r.await_read(id, chunk, deadline(30)).await {
                drained += d.len() as u64;
            }
        }
        let drain_ms = t.ms();
        let t = Stopwatch::start();
        let b_late = b.drain_all(deadline(5)).await.map_err(|e| e.to_string());
        let b_late_ms = t.ms();
        let b_after = b.realpath(b".", deadline(5)).await.map(|r| r.is_ok());
        let _ = r.close(f, deadline(5)).await;
        out.insert(
            "sharedSessionBackpressure".into(),
            json!({
                "channelBufferMessages": TransportLimits::default().channel_buffer_messages,
                "unconsumedReadsOnR": 256,
                "unconsumedBytesRequested": 256u64 * chunk as u64,
                "siblingRealpathBlocked": blocked,
                "siblingRealpathResult": format!("{:?}", b_first.err()),
                "siblingWaitMs": b_first_ms,
                "drainedBytesOnR": drained,
                "drainMs": drain_ms,
                "siblingLateReplyCollected": format!("{b_late:?}"),
                "siblingLateReplyMs": b_late_ms,
                "siblingUsableAfterDrain": format!("{b_after:?}"),
            }),
        );
        r.retire(Duration::from_secs(3)).await;
        b.retire(Duration::from_secs(3)).await;
    }
    let _ = handle
        .disconnect(russh::Disconnect::ByApplication, "", "")
        .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    out.insert("serverAfterDisconnect".into(), server::probe(h));

    // (d) The same stall against libssh2: two SFTP channels on one Session.
    #[cfg(feature = "ssh2-candidate")]
    {
        let before = server::sftp_server_pids(h);
        let stopped = std::sync::Arc::new(std::sync::Mutex::new(None::<u64>));
        let phases = std::sync::Arc::new(std::sync::Mutex::new(serde_json::Map::new()));
        let (tx, rx) = std::sync::mpsc::channel();
        {
            let (h2, stopped2, phases2) = (h.clone(), stopped.clone(), phases.clone());
            let (addr, p, user, pw) = (h.addr.clone(), pin(h), h.user.clone(), h.password());
            std::thread::spawn(move || {
                let c = crate::cand_ssh2::connect(&addr, Some(&p))
                    .map_err(|e| e.0)
                    .expect("ssh2 connect");
                crate::cand_ssh2::auth_password(&c.session, &user, pw.as_str()).expect("ssh2 auth");
                let stall = || {
                    std::thread::sleep(Duration::from_millis(200));
                    let mut new: Vec<u64> = server::sftp_server_pids(&h2)
                        .into_iter()
                        .filter(|p| !before.contains(p))
                        .collect();
                    new.sort();
                    if let Some(a) = new.first().copied() {
                        server::signal(&h2, a, "STOP");
                        *stopped2.lock().expect("pid") = Some(a);
                    }
                };
                crate::cand_ssh2::stall_one_channel(&c.session, "/data/d100k", stall, &phases2);
                let _ = tx.send(());
            });
        }
        let finished =
            tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(40)).is_ok())
                .await
                .expect("watchdog");
        let cpu = if finished {
            Value::Null
        } else {
            let (c0, t0) = (measure::cpu_seconds(), Stopwatch::start());
            tokio::time::sleep(Duration::from_secs(3)).await;
            json!((measure::cpu_seconds() - c0) / (t0.ms() / 1000.0) * 100.0)
        };
        let pid = *stopped.lock().expect("pid");
        if let Some(pid) = pid {
            server::signal(h, pid, "CONT");
        }
        let phases = phases.lock().expect("phases").clone();
        out.insert(
            "ssh2StalledChannel".into(),
            json!({
                "stoppedServerPid": pid,
                "finishedWithinWatchdog": finished,
                "watchdogSeconds": 40,
                "cpuPercentWhileHung": cpu,
                "phases": phases,
            }),
        );
    }
    out.insert("evidence".into(), json!("measured"));
    Value::Object(out)
}

// ---------------------------------------------------------------------------
// 6. Hostile SFTP servers (ForceCommand fixture behind real sshd)

async fn evil(h: &Harness, args: &[String]) -> Value {
    let engine = arg(args, "--engine").unwrap_or("mini").to_string();
    let user = arg(args, "--user").unwrap_or("evilbig").to_string();
    alloc_track::reset_peaks();
    let rss0 = measure::current_rss_bytes();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let peak_rss = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(rss0));
    let sampler = {
        let stop = stop.clone();
        let peak = peak_rss.clone();
        std::thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                peak.fetch_max(
                    measure::current_rss_bytes(),
                    std::sync::atomic::Ordering::SeqCst,
                );
                std::thread::sleep(Duration::from_millis(100));
            }
        })
    };
    let sw = Stopwatch::start();
    let outcome = match engine.as_str() {
        "mini" => {
            let handle = transport::connect_authenticated(
                &h.addr,
                &pin(h),
                &user,
                &password(h),
                TransportLimits::default(),
            )
            .await;
            let mut e = mini_engine(&handle, Limits::default()).await;
            let mut names = Vec::new();
            let opts = ListOptions {
                readahead: 2,
                deadline: deadline(20),
                stop_after_entries: None,
            };
            let r = e.list_dir(b"/x", opts, |n, _| names.push(escape(n))).await;
            let out = json!({
                "result": result_json(r.map(|r| r.to_json()).map_err(|e| e.to_string())),
                "names": names,
                "poisoned": e.is_poisoned(),
            });
            let _ = e.retire(Duration::from_secs(2)).await;
            out
        }
        #[cfg(feature = "russh-sftp-candidate")]
        "russh-sftp" => {
            let handle = transport::connect_authenticated(
                &h.addr,
                &pin(h),
                &user,
                &password(h),
                TransportLimits::default(),
            )
            .await;
            let s = crate::cand_russh_sftp::start(&handle, 20).await;
            let mut tally = Tally::default();
            let r = crate::cand_russh_sftp::list(&s, "/x", 2, None, &mut tally).await;
            json!({ "result": r, "tally": tally.to_json() })
        }
        #[cfg(feature = "openssh-sftp-candidate")]
        "openssh-sftp" => {
            let handle = transport::connect_authenticated(
                &h.addr,
                &pin(h),
                &user,
                &password(h),
                TransportLimits::default(),
            )
            .await;
            match crate::cand_openssh_sftp::start(&handle).await {
                Ok(sftp) => {
                    let mut tally = Tally::default();
                    let r = tokio::time::timeout(
                        Duration::from_secs(20),
                        crate::cand_openssh_sftp::list(&sftp, "/x", &mut tally),
                    )
                    .await;
                    json!({ "result": result_json(r.map_err(|_| "timeout (20 s)")), "tally": tally.to_json() })
                }
                Err(e) => json!({ "startError": e }),
            }
        }
        #[cfg(feature = "ssh2-candidate")]
        "ssh2" => {
            // A plain thread under a watchdog: a hung blocking call must not
            // keep the scenario (or the runtime's blocking pool) alive.
            let addr = h.addr.clone();
            let p = pin(h);
            let pw = h.password();
            let phases = std::sync::Arc::new(std::sync::Mutex::new(serde_json::Map::new()));
            let phases2 = phases.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let c = crate::cand_ssh2::connect(&addr, Some(&p))
                    .map_err(|e| e.0)
                    .expect("ssh2 connect");
                crate::cand_ssh2::auth_password(&c.session, &user, pw.as_str()).expect("ssh2 auth");
                c.session.set_timeout(20_000);
                crate::cand_ssh2::phased_list(&c.session, "/x", &phases2);
                let _ = tx.send(());
            });
            let finished = tokio::task::spawn_blocking(move || {
                rx.recv_timeout(Duration::from_secs(70)).is_ok()
            })
            .await
            .expect("watchdog");
            let cpu = if finished {
                Value::Null
            } else {
                let (c0, t0) = (measure::cpu_seconds(), Stopwatch::start());
                tokio::time::sleep(Duration::from_secs(3)).await;
                json!({ "cpuPercentOverThreeSeconds": (measure::cpu_seconds() - c0) / (t0.ms() / 1000.0) * 100.0 })
            };
            let phases = phases.lock().expect("phases").clone();
            json!({
                "finishedWithinWatchdog": finished,
                "watchdogSeconds": 70,
                "phases": phases,
                "whileHung": cpu,
            })
        }
        other => json!({ "error": format!("unknown engine {other}") }),
    };
    let elapsed = sw.ms();
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    let _ = sampler.join();
    let a = alloc_track::snapshot();
    json!({
        "evidence": "measured",
        "engine": engine,
        "fixtureUser": arg(args, "--user").unwrap_or("evilbig"),
        "outcome": outcome,
        "elapsedMs": elapsed,
        "rustLargestSingleAllocationBytes": a.max_single_request,
        "rustPeakLiveBytes": a.peak_live_bytes,
        "rssBeforeBytes": rss0,
        "rssPeakSampledBytes": peak_rss.load(std::sync::atomic::Ordering::SeqCst),
        "maxRssBytes": measure::max_rss_bytes(),
    })
}

// ---------------------------------------------------------------------------
// 7. Connection-level cleanup: tasks, threads, descriptors, server processes

async fn cleanup(h: &Harness) -> Value {
    tokio::time::sleep(Duration::from_millis(200)).await;
    let client_before = measure::resources();
    let server_before = server::probe(h);
    let handle = browse_session(h, TransportLimits::default()).await;
    let mut a = mini_engine(&handle, Limits::default()).await;
    let mut b = mini_engine(&handle, Limits::default()).await;
    let opts = ListOptions {
        readahead: 4,
        deadline: deadline(30),
        stop_after_entries: None,
    };
    let _ = a.list_dir(b"/data/small", opts, |_, _| {}).await;
    let _ = b.lstat(b"/data", deadline(5)).await;
    let client_open = measure::resources();
    let server_open = server::probe(h);
    // A: graceful EOF-first retirement. B: CLOSE sent together with EOF.
    let ra = a.retire(Duration::from_secs(3)).await;
    let rb = b.retire_close_first(Duration::from_secs(3)).await;
    let server_channels_closed = server::probe(h);
    let _ = handle
        .disconnect(russh::Disconnect::ByApplication, "", "")
        .await;
    drop(handle);
    tokio::time::sleep(Duration::from_millis(500)).await;
    #[cfg(feature = "russh-sftp-candidate")]
    let russh_sftp = {
        let handle = browse_session(h, TransportLimits::default()).await;
        let tasks_conn = measure::tokio_alive_tasks();
        let s = crate::cand_russh_sftp::start(&handle, 10).await;
        let tasks_open = measure::tokio_alive_tasks();
        let _ = s.close_session();
        drop(s);
        let _ = handle
            .disconnect(russh::Disconnect::ByApplication, "", "")
            .await;
        drop(handle);
        tokio::time::sleep(Duration::from_millis(500)).await;
        json!({
            "tokioTasksWithConnection": tasks_conn,
            "tokioTasksWithSftpSession": tasks_open,
            "tokioTasksAfterClose": measure::tokio_alive_tasks(),
        })
    };
    #[cfg(not(feature = "russh-sftp-candidate"))]
    let russh_sftp = Value::Null;
    json!({
        "evidence": "measured",
        "clientBefore": client_before,
        "clientWithTwoChannels": client_open,
        "clientAfterDisconnect": measure::resources(),
        "serverBefore": server_before,
        "serverWithTwoChannels": server_open,
        "retireGracefulEofFirst": ra.to_json(),
        "retireClientCloseFirst": rb.to_json(),
        "serverAfterChannelRetire": server_channels_closed,
        "serverAfterDisconnect": server::probe(h),
        "russhSftpBackgroundTasks": russh_sftp,
    })
}

#[allow(dead_code)]
fn _assert_auth_outcome_is_used(o: AuthOutcome) -> String {
    o.label()
}
