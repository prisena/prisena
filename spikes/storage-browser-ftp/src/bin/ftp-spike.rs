//! WP11a-0 harness CLI: throwaway certificates, the functional matrix against
//! the containerised servers, and single performance passes. Driven by
//! `harness/run.py`; see README.md.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use prisena_storage_browser_ftp_spike::client::{
    CancelToken, ControlState, Credentials, Endpoint, Listing, PassReport, PassivePolicy, Secret,
    Session, TlsMode,
};
use prisena_storage_browser_ftp_spike::limits::{Limits, PassBudget};
use prisena_storage_browser_ftp_spike::meter::{self, CountingAlloc};
use prisena_storage_browser_ftp_spike::mlsd::Entry;
use prisena_storage_browser_ftp_spike::relay::{DataFault, Relay};
use prisena_storage_browser_ftp_spike::supp;
use prisena_storage_browser_ftp_spike::tls::{
    Trust, certificates_from_pem, client_config, client_config_with, hex, parse_hex32, sha256,
};
use rustls::pki_types::ServerName;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[derive(Deserialize, Clone)]
struct ServerConfig {
    name: String,
    explicit: u16,
    implicit: Option<u16>,
    plain: Option<u16>,
    passive: [u16; 2],
    implicit_passive: Option<[u16; 2]>,
    mlsd: bool,
}

#[derive(Deserialize)]
struct Config {
    tls_dir: PathBuf,
    server_name: String,
    user: String,
    password_file: PathBuf,
    small_manifest: PathBuf,
    servers: Vec<ServerConfig>,
}

struct Ctx {
    config: Config,
    password: String,
    roots: Trust,
    other_roots: Trust,
    pin: [u8; 32],
    limits: Limits,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime");
    let code = match args.get(1).map(String::as_str) {
        Some("gen-certs") => gen_certs(Path::new(arg(&args, "--out"))),
        Some("matrix") => {
            let ctx = load(Path::new(arg(&args, "--config")));
            let report = runtime.block_on(matrix(&ctx));
            write_json(Path::new(arg(&args, "--out")), &report);
            0
        }
        Some("perf") => {
            let ctx = load(Path::new(arg(&args, "--config")));
            let line = runtime.block_on(perf(
                &ctx,
                arg(&args, "--server"),
                arg(&args, "--path"),
                arg(&args, "--route"),
            ));
            println!("{line}");
            0
        }
        Some("relay") => runtime.block_on(relay(
            arg(&args, "--control-ports"),
            arg(&args, "--data-ports"),
            arg(&args, "--hold-ms"),
        )),
        _ => {
            eprintln!(
                "usage: ftp-spike gen-certs --out DIR | matrix --config F --out F | perf --config F --server S --path P --route R | relay --control-ports P,P --data-ports LOW-HIGH --hold-ms MS"
            );
            2
        }
    };
    drop(runtime);
    std::process::exit(code);
}

/// Standalone truncation relay for the formal Driver harness: `[::1]` ports
/// forward to the same ports on 127.0.0.1 and drop a data connection's final
/// alert-sized record (the server's close_notify). Prints `ready`, runs
/// until stdin closes, then prints the dropped records as one JSON line.
async fn relay(control_ports: &str, data_ports: &str, hold_ms: &str) -> i32 {
    let control: Vec<u16> = control_ports
        .split(',')
        .map(|port| port.parse().expect("control port"))
        .collect();
    let (low, high) = data_ports.split_once('-').expect("LOW-HIGH");
    let range = low.parse::<u16>().expect("low port")..=high.parse::<u16>().expect("high port");
    let hold = Duration::from_millis(hold_ms.parse().expect("hold milliseconds"));
    let relay = match Relay::start(
        V6,
        V4,
        &control,
        range,
        DataFault::StripCloseNotify { hold },
    )
    .await
    {
        Ok(relay) => relay,
        Err(error) => {
            eprintln!("relay failed: {error}");
            return 1;
        }
    };
    println!("ready");
    let _ = tokio::task::spawn_blocking(|| {
        let mut line = String::new();
        while std::io::stdin()
            .read_line(&mut line)
            .is_ok_and(|read| read > 0)
        {
            line.clear();
        }
    })
    .await;
    let dropped: Vec<Value> = relay
        .dropped_records()
        .into_iter()
        .map(|(kind, len, trigger)| json!({ "type": kind, "len": len, "trigger": trigger }))
        .collect();
    println!(
        "{}",
        json!({
            "dropped_records": dropped,
            "control_connections": relay
                .stats
                .control_connections
                .load(std::sync::atomic::Ordering::Relaxed),
            "data_connections": relay
                .stats
                .data_connections
                .load(std::sync::atomic::Ordering::Relaxed),
        })
    );
    0
}

fn arg<'a>(args: &'a [String], name: &str) -> &'a str {
    args.iter()
        .position(|value| value == name)
        .and_then(|index| args.get(index + 1))
        .map(String::as_str)
        .unwrap_or_else(|| panic!("missing {name}"))
}

fn write_json(path: &Path, value: &Value) {
    std::fs::write(path, serde_json::to_vec_pretty(value).unwrap()).expect("write report");
}

fn gen_certs(out: &Path) -> i32 {
    std::fs::create_dir_all(out).expect("create tls dir");
    let ca_key = rcgen::KeyPair::generate().unwrap();
    let mut ca_params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
    ca_params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    ca_params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "Prisena WP11a-0 throwaway CA");
    let ca = ca_params.self_signed(&ca_key).unwrap();
    let issuer = rcgen::Issuer::new(ca_params, ca_key);
    let leaf_key = rcgen::KeyPair::generate().unwrap();
    let mut leaf_params = rcgen::CertificateParams::new(vec![
        "localhost".to_string(),
        "ftp-spike.test".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ])
    .unwrap();
    leaf_params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "localhost");
    let leaf = leaf_params.signed_by(&leaf_key, &issuer).unwrap();
    let other_key = rcgen::KeyPair::generate().unwrap();
    let mut other_params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
    other_params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    other_params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "Prisena WP11a-0 unrelated CA");
    let other = other_params.self_signed(&other_key).unwrap();
    let write = |name: &str, contents: String, mode: u32| {
        use std::os::unix::fs::PermissionsExt;
        let path = out.join(name);
        std::fs::write(&path, contents).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    write("ca.pem", ca.pem(), 0o644);
    write("other-ca.pem", other.pem(), 0o644);
    write("server.pem", leaf.pem(), 0o644);
    write("server.key", leaf_key.serialize_pem(), 0o600);
    write("leaf.sha256", hex(&sha256(leaf.der())), 0o644);
    0
}

fn load(path: &Path) -> Ctx {
    let config: Config = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let password = std::fs::read_to_string(&config.password_file)
        .unwrap()
        .trim()
        .to_string();
    let roots =
        certificates_from_pem(&std::fs::read(config.tls_dir.join("ca.pem")).unwrap()).unwrap();
    let other = certificates_from_pem(&std::fs::read(config.tls_dir.join("other-ca.pem")).unwrap())
        .unwrap();
    let pin =
        parse_hex32(&std::fs::read_to_string(config.tls_dir.join("leaf.sha256")).unwrap()).unwrap();
    Ctx {
        config,
        password,
        roots: Trust::Roots(roots),
        other_roots: Trust::Roots(other),
        pin,
        limits: Limits::default(),
    }
}

fn credentials(ctx: &Ctx) -> Credentials {
    Credentials {
        user: ctx.config.user.as_bytes().to_vec(),
        password: Secret::new(ctx.password.as_bytes().to_vec()),
    }
}

fn endpoint(ip: IpAddr, port: u16, name: &str, mode: TlsMode) -> Endpoint {
    Endpoint {
        addr: SocketAddr::new(ip, port),
        server_name: ServerName::try_from(name.to_string()).unwrap(),
        mode,
    }
}

const V4: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const V6: IpAddr = IpAddr::V6(Ipv6Addr::LOCALHOST);

struct HandOptions {
    ip: IpAddr,
    port: u16,
    mode: TlsMode,
    trust: Trust,
    server_name: String,
    resumption: bool,
    tls12_only: bool,
    passive: PassivePolicy,
}

impl HandOptions {
    fn new(ctx: &Ctx, port: u16, mode: TlsMode) -> Self {
        Self {
            ip: V4,
            port,
            mode,
            trust: ctx.roots.clone(),
            server_name: ctx.config.server_name.clone(),
            resumption: true,
            tls12_only: false,
            passive: PassivePolicy::EpsvThenPasv,
        }
    }
}

async fn hand_connect(ctx: &Ctx, options: &HandOptions) -> Result<Session, String> {
    let tls = client_config_with(&options.trust, options.resumption, options.tls12_only)
        .map_err(|error| error.to_string())?;
    Session::connect(
        &endpoint(options.ip, options.port, &options.server_name, options.mode),
        tls,
        &credentials(ctx),
        &ctx.limits,
        options.passive,
    )
    .await
    .map_err(|error| error.to_string())
}

fn listing_for(server: &ServerConfig) -> Listing {
    if server.mlsd {
        Listing::Mlsd
    } else {
        Listing::ListLinesOnly
    }
}

fn render_name(name: &[u8]) -> String {
    name.escape_ascii().to_string()
}

fn manifest(ctx: &Ctx) -> Vec<(Vec<u8>, String)> {
    let text = std::fs::read_to_string(&ctx.config.small_manifest).unwrap();
    text.lines()
        .filter_map(|line| {
            let (hex_name, kind) = line.split_once(' ')?;
            let bytes = (0..hex_name.len())
                .step_by(2)
                .map(|index| u8::from_str_radix(&hex_name[index..index + 2], 16).unwrap())
                .collect();
            Some((bytes, kind.to_string()))
        })
        .collect()
}

fn compare_with_manifest(ctx: &Ctx, listed: &[Vec<u8>]) -> Value {
    let truth = manifest(ctx);
    let truth_names: BTreeSet<&[u8]> = truth.iter().map(|(name, _)| name.as_slice()).collect();
    let listed_names: BTreeSet<&[u8]> = listed.iter().map(Vec::as_slice).collect();
    let missing: Vec<String> = truth
        .iter()
        .filter(|(name, _)| !listed_names.contains(name.as_slice()))
        .map(|(name, kind)| format!("{} ({kind})", render_name(name)))
        .collect();
    let extra: Vec<String> = listed_names
        .iter()
        .filter(|name| !truth_names.contains(*name))
        .map(|name| render_name(name))
        .collect();
    json!({
        "ground_truth_entries": truth.len(),
        "listed_entries": listed.len(),
        "missing_from_listing": missing,
        "not_in_ground_truth": extra,
    })
}

async fn hand_pass(
    session: &mut Session,
    listing: Listing,
    path: &str,
    budget: &PassBudget,
    cancel_after: Option<usize>,
) -> (Result<PassReport, String>, Vec<Vec<u8>>) {
    let cancel = CancelToken::default();
    let trigger = cancel.clone();
    let mut names = Vec::new();
    let mut seen = 0usize;
    let keep_names = cancel_after.is_none();
    let report = session
        .list_pass(
            listing,
            path.as_bytes(),
            budget,
            &cancel,
            &mut |batch: &[Entry]| {
                seen += batch.len();
                if keep_names && names.len() < 10_000 {
                    names.extend(batch.iter().map(|entry| entry.name.to_vec()));
                }
                if cancel_after.is_some_and(|limit| seen >= limit) {
                    trigger.cancel();
                }
            },
        )
        .await
        .map_err(|error| error.to_string());
    (report, names)
}

/// Connect, run one pass, then QUIT when the control state is known or
/// retire it otherwise.
async fn hand_scenario(
    ctx: &Ctx,
    options: &HandOptions,
    listing: Listing,
    path: &str,
    budget: &PassBudget,
    cancel_after: Option<usize>,
    compare: bool,
) -> Value {
    let started = Instant::now();
    let mut session =
        match tokio::time::timeout(Duration::from_secs(30), hand_connect(ctx, options)).await {
            Ok(Ok(session)) => session,
            Ok(Err(error)) => return json!({ "connect_error": error }),
            Err(_) => return json!({ "connect_error": "timeout" }),
        };
    let feat = match session.feat().await {
        Ok((_, mlst)) => json!({ "mlst_advertised": mlst }),
        Err(error) => json!({ "error": error.to_string() }),
    };
    let (report, names) = hand_pass(&mut session, listing, path, budget, cancel_after).await;
    let session_evidence = serde_json::to_value(&session.evidence).unwrap();
    let mut out = json!({
        "session": session_evidence,
        "feat": feat,
    });
    match report {
        Ok(report) => {
            let synced = report.control_state == ControlState::Synced;
            out["pass"] = serde_json::to_value(&report).unwrap();
            if compare {
                out["manifest"] = compare_with_manifest(ctx, &names);
            }
            out["teardown"] = if synced {
                json!({ "quit_reply": session.quit().await })
            } else {
                session.retire();
                json!("retired (control state unknown)")
            };
        }
        Err(error) => {
            out["pass_error"] = json!(error);
            session.retire();
        }
    }
    out["total_ms"] = json!(started.elapsed().as_secs_f64() * 1e3);
    out
}

async fn supp_connect(
    ctx: &Ctx,
    ip: IpAddr,
    port: u16,
    mode: TlsMode,
    trust: &Trust,
) -> Result<suppaftp::tokio::AsyncRustlsFtpStream, String> {
    supp::connect(
        SocketAddr::new(ip, port),
        mode,
        client_config(trust, true).map_err(|error| error.to_string())?,
        &ctx.config.server_name,
        &ctx.config.user,
        &ctx.password,
        &ctx.limits,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn supp_scenario(
    ctx: &Ctx,
    server: &ServerConfig,
    ip: IpAddr,
    port: u16,
    mode: TlsMode,
    path: &str,
    cancel_after: Option<usize>,
    compare: bool,
) -> Value {
    let mut ftp = match supp_connect(ctx, ip, port, mode, &ctx.roots).await {
        Ok(ftp) => ftp,
        Err(error) => return json!({ "connect_error": error }),
    };
    if !server.mlsd {
        return supp_list_scenario(ctx, ftp, path, cancel_after.map(|_| 512 * 1024)).await;
    }
    let cancel = CancelToken::default();
    let trigger = cancel.clone();
    let mut names: Vec<Vec<u8>> = Vec::new();
    let mut seen = 0usize;
    let report = supp::mlsd_stream(
        &mut ftp,
        path,
        &ctx.limits,
        &PassBudget::default(),
        &cancel,
        &mut |batch: &[Entry]| {
            seen += batch.len();
            if cancel_after.is_none() && names.len() < 10_000 {
                names.extend(batch.iter().map(|entry| entry.name.to_vec()));
            }
            if cancel_after.is_some_and(|limit| seen >= limit) {
                trigger.cancel();
            }
        },
    )
    .await;
    let mut out = json!({ "pass": serde_json::to_value(&report).unwrap() });
    if compare {
        out["manifest"] = compare_with_manifest(ctx, &names);
        let collected = supp::mlsd_collect(&mut ftp, path, Duration::from_secs(30)).await;
        out["library_mlsd_api"] = serde_json::to_value(&collected).unwrap();
    }
    if cancel_after.is_some() {
        // Is the reply stream still in step after the library's abort()?
        out["noop_after_abort"] =
            match tokio::time::timeout(ctx.limits.reply_timeout, ftp.noop()).await {
                Ok(Ok(())) => json!("200 (in step)"),
                Ok(Err(error)) => json!(supp::describe(&error)),
                Err(_) => json!("timeout"),
            };
    }
    out["quit"] = json!(supp::quit(ftp, &ctx.limits).await.err());
    out
}

/// Repeated cancellations: the order of the ABOR-related replies varies.
async fn cancel_sequences(
    ctx: &Ctx,
    server: &ServerConfig,
    path: &str,
    repetitions: usize,
) -> Value {
    let explicit = HandOptions::new(ctx, server.explicit, TlsMode::Explicit);
    let budget = if server.mlsd {
        PassBudget::default()
    } else {
        PassBudget {
            max_data_bytes: 512 * 1024,
            ..PassBudget::default()
        }
    };
    let mut hand = Vec::new();
    let mut library = Vec::new();
    for _ in 0..repetitions {
        let run = hand_scenario(
            ctx,
            &explicit,
            listing_for(server),
            path,
            &budget,
            server.mlsd.then_some(5000),
            false,
        )
        .await;
        let abort = &run["pass"]["abort"];
        hand.push(json!({
            "abort_replies": abort["abort_replies"].as_array().map(|replies| replies.iter().map(|reply| reply[0].clone()).collect::<Vec<_>>()),
            "sentinel_replies": abort["sentinel_replies"].as_array().map(|replies| replies.iter().map(|reply| reply[0].clone()).collect::<Vec<_>>()),
            "noop_synced": abort["noop_synced"].clone(),
            "settle_ms": abort["elapsed_ms"].clone(),
            "error": run["pass"]["error"].clone(),
            "teardown": run["teardown"].clone(),
        }));
        let run = supp_scenario(
            ctx,
            server,
            V4,
            server.explicit,
            TlsMode::Explicit,
            path,
            Some(5000),
            false,
        )
        .await;
        library.push(json!({
            "abort": run["pass"]["abort"]["result"].clone(),
            "list_abort": run["completion"].clone(),
            "noop_after_abort": run["noop_after_abort"].clone(),
            "quit_error": run["quit"].clone(),
        }));
    }
    json!({ "hand": hand, "suppaftp": library })
}

/// vsftpd has no MLSD: exercise LIST through `custom_data_command` (data
/// channel TLS, session reuse, close_notify, abort).
async fn supp_list_scenario(
    ctx: &Ctx,
    mut ftp: suppaftp::tokio::AsyncRustlsFtpStream,
    path: &str,
    abort_after_bytes: Option<usize>,
) -> Value {
    use suppaftp::tokio::{AsyncDataStream, TokioTlsStream};
    let started = Instant::now();
    let opened = ftp
        .custom_data_command(
            format!("LIST {path}"),
            &[suppaftp::Status::AboutToSend, suppaftp::Status::AlreadyOpen],
        )
        .await;
    let (_, mut transfer) = match opened {
        Ok(opened) => opened,
        Err(error) => return json!({ "open_error": supp::describe(&error) }),
    };
    let handshake = match transfer.get_mut() {
        AsyncDataStream::Ssl(stream) => stream
            .mut_ref()
            .get_ref()
            .1
            .handshake_kind()
            .map(|kind| format!("{kind:?}")),
        AsyncDataStream::Tcp(_) => None,
    };
    let mut buffer = vec![0u8; 64 * 1024];
    let mut bytes = 0usize;
    let end = loop {
        if abort_after_bytes.is_some_and(|limit| bytes >= limit) {
            break "stopped by client".to_string();
        }
        match transfer.read(&mut buffer).await {
            Ok(0) => break "TlsCloseNotify".to_string(),
            Ok(read) => bytes += read,
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                break "TlsUnauthenticatedEof".to_string();
            }
            Err(error) => break format!("error {}", error.kind()),
        }
    };
    let completion = if abort_after_bytes.is_some_and(|limit| bytes >= limit) {
        let abort_started = Instant::now();
        let result =
            tokio::time::timeout(ctx.limits.abort_drain_timeout, ftp.abort(transfer)).await;
        let abort_ms = abort_started.elapsed().as_secs_f64() * 1e3;
        let noop = match tokio::time::timeout(ctx.limits.reply_timeout, ftp.noop()).await {
            Ok(Ok(())) => "200 (in step)".to_string(),
            Ok(Err(error)) => supp::describe(&error),
            Err(_) => "timeout".to_string(),
        };
        json!({
            "abort": match result {
                Ok(Ok(())) => "ok".to_string(),
                Ok(Err(error)) => supp::describe(&error),
                Err(_) => "timeout".to_string(),
            },
            "abort_ms": abort_ms,
            "noop_after_abort": noop,
        })
    } else {
        match transfer.finish().await {
            Ok(()) => json!("ok (226/250, text not exposed)"),
            Err(error) => json!(supp::describe(&error)),
        }
    };
    let quit = supp::quit(ftp, &ctx.limits).await.err();
    json!({
        "command": format!("LIST {path}"),
        "data_tls_handshake": handshake,
        "data_end": end,
        "bytes": bytes,
        "completion": completion,
        "quit_error": quit,
        "elapsed_ms": started.elapsed().as_secs_f64() * 1e3,
    })
}

async fn relay_scenarios(ctx: &Ctx, server: &ServerConfig) -> Value {
    let mut out = json!({});
    let mut cases = vec![
        (
            "explicit",
            server.explicit,
            server.passive,
            TlsMode::Explicit,
            false,
        ),
        (
            "explicit_tls12",
            server.explicit,
            server.passive,
            TlsMode::Explicit,
            true,
        ),
    ];
    if let (Some(port), Some(passive)) = (server.implicit, server.implicit_passive) {
        cases.push(("implicit", port, passive, TlsMode::Implicit, false));
    }
    for (label, port, passive, mode, tls12_only) in cases {
        let relay = match Relay::start(
            V6,
            V4,
            &[port],
            passive[0]..=passive[1],
            DataFault::StripCloseNotify {
                hold: Duration::from_millis(300),
            },
        )
        .await
        {
            Ok(relay) => relay,
            Err(error) => {
                out[label] = json!({ "relay_error": error.to_string() });
                continue;
            }
        };
        let mut options = HandOptions::new(ctx, port, mode);
        options.ip = V6;
        options.tls12_only = tls12_only;
        let hand = hand_scenario(
            ctx,
            &options,
            listing_for(server),
            "/small",
            &PassBudget::default(),
            None,
            false,
        )
        .await;
        let hand_dropped = relay.dropped_records();
        let supp = if tls12_only {
            json!("not run (the suppaftp adapter uses the default TLS 1.3 configuration)")
        } else {
            supp_scenario(ctx, server, V6, port, mode, "/small", None, false).await
        };
        let all_dropped = relay.dropped_records();
        let render = |records: &[(u8, u16, &str)]| -> Vec<Value> {
            records
                .iter()
                .map(|(kind, len, trigger)| json!({ "type": kind, "len": len, "trigger": trigger }))
                .collect()
        };
        out[label] = json!({
            "hand": hand,
            "hand_dropped_records": render(&hand_dropped),
            "suppaftp": supp,
            "suppaftp_dropped_records": render(&all_dropped[hand_dropped.len()..]),
        });
        drop(relay);
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    out
}

async fn pasv_scenarios(ctx: &Ctx, server: &ServerConfig) -> Value {
    let mut options = HandOptions::new(ctx, server.explicit, TlsMode::Explicit);
    options.passive = PassivePolicy::PasvOnly;
    let hand = hand_scenario(
        ctx,
        &options,
        listing_for(server),
        "/small",
        &PassBudget::default(),
        None,
        false,
    )
    .await;
    let mut out = json!({ "hand_pasv_only": {
        "passive": hand["pass"]["passive"].clone(),
        "completeness": hand["pass"]["completeness"].clone(),
        "connect_error": hand.get("connect_error").cloned(),
    }});
    for workaround in [false, true] {
        let key = if workaround {
            "suppaftp_pasv_nat_workaround"
        } else {
            "suppaftp_pasv_default"
        };
        let mut ftp =
            match supp_connect(ctx, V4, server.explicit, TlsMode::Explicit, &ctx.roots).await {
                Ok(ftp) => ftp,
                Err(error) => {
                    out[key] = json!({ "connect_error": error });
                    continue;
                }
            };
        ftp.set_mode(suppaftp::Mode::Passive);
        ftp.set_passive_nat_workaround(workaround);
        let started = Instant::now();
        let attempt = if server.mlsd {
            tokio::time::timeout(Duration::from_secs(3), ftp.mlsd(Some("/small"))).await
        } else {
            tokio::time::timeout(Duration::from_secs(3), ftp.list(Some("/small"))).await
        };
        out[key] = json!({
            "result": match attempt {
                Ok(Ok(lines)) => format!("ok: {} lines", lines.len()),
                Ok(Err(error)) => supp::describe(&error),
                Err(_) => "no data connection within 3 s (dialled the advertised host)".to_string(),
            },
            "elapsed_ms": started.elapsed().as_secs_f64() * 1e3,
        });
    }
    out
}

async fn server_matrix(ctx: &Ctx, server: &ServerConfig) -> Value {
    let listing = listing_for(server);
    let explicit = HandOptions::new(ctx, server.explicit, TlsMode::Explicit);
    let mut out = json!({});
    out["hand_small"] = hand_scenario(
        ctx,
        &explicit,
        listing,
        "/small",
        &PassBudget::default(),
        None,
        server.mlsd,
    )
    .await;
    out["suppaftp_small"] = supp_scenario(
        ctx,
        server,
        V4,
        server.explicit,
        TlsMode::Explicit,
        "/small",
        None,
        server.mlsd,
    )
    .await;
    let mut no_reuse = HandOptions::new(ctx, server.explicit, TlsMode::Explicit);
    no_reuse.resumption = false;
    out["hand_small_without_session_resumption"] = hand_scenario(
        ctx,
        &no_reuse,
        listing,
        "/small",
        &PassBudget::default(),
        None,
        false,
    )
    .await;
    // TLS 1.2: session-ID/ticket resumption instead of TLS 1.3 PSK tickets.
    let mut tls12 = HandOptions::new(ctx, server.explicit, TlsMode::Explicit);
    tls12.tls12_only = true;
    out["hand_small_tls12"] = hand_scenario(
        ctx,
        &tls12,
        listing,
        "/small",
        &PassBudget::default(),
        None,
        false,
    )
    .await;
    tls12.resumption = false;
    out["hand_small_tls12_without_session_resumption"] = hand_scenario(
        ctx,
        &tls12,
        listing,
        "/small",
        &PassBudget::default(),
        None,
        false,
    )
    .await;
    if let Some(port) = server.implicit {
        out["hand_implicit_small"] = hand_scenario(
            ctx,
            &HandOptions::new(ctx, port, TlsMode::Implicit),
            listing,
            "/small",
            &PassBudget::default(),
            None,
            server.mlsd,
        )
        .await;
        out["suppaftp_implicit_small"] = supp_scenario(
            ctx,
            server,
            V4,
            port,
            TlsMode::Implicit,
            "/small",
            None,
            false,
        )
        .await;
    }
    out["relay_tls_truncation"] = relay_scenarios(ctx, server).await;
    out["pasv"] = pasv_scenarios(ctx, server).await;
    // Cancellation in the middle of a large listing. vsftpd cannot list the
    // one-million-entry directory at all (see `hand_list_n1m`), so it is
    // cancelled inside the 100k directory after 512 KiB.
    let (cancel_path, cancel_budget) = if server.mlsd {
        ("/n1m", PassBudget::default())
    } else {
        (
            "/n100k",
            PassBudget {
                max_data_bytes: 512 * 1024,
                ..PassBudget::default()
            },
        )
    };
    out["hand_cancel"] = hand_scenario(
        ctx,
        &explicit,
        listing,
        cancel_path,
        &cancel_budget,
        server.mlsd.then_some(5000),
        false,
    )
    .await;
    out["suppaftp_cancel"] = supp_scenario(
        ctx,
        server,
        V4,
        server.explicit,
        TlsMode::Explicit,
        cancel_path,
        Some(5000),
        false,
    )
    .await;
    out["cancel_repetitions"] = cancel_sequences(ctx, server, cancel_path, 5).await;
    if !server.mlsd {
        out["hand_list_n1m"] = hand_scenario(
            ctx,
            &explicit,
            listing,
            "/n1m",
            &PassBudget::default(),
            None,
            false,
        )
        .await;
    }
    if server.mlsd {
        out["hand_n100k"] = hand_scenario(
            ctx,
            &explicit,
            listing,
            "/n100k",
            &PassBudget::default(),
            None,
            false,
        )
        .await;
        out["suppaftp_n100k"] = supp_scenario(
            ctx,
            server,
            V4,
            server.explicit,
            TlsMode::Explicit,
            "/n100k",
            None,
            false,
        )
        .await;
    }
    out
}

async fn trust_matrix(ctx: &Ctx, server: &ServerConfig) -> Value {
    let base = HandOptions::new(ctx, server.explicit, TlsMode::Explicit);
    let mut out = json!({ "server": server.name });
    let cases = [
        (
            "unrelated_ca",
            ctx.other_roots.clone(),
            ctx.config.server_name.clone(),
        ),
        (
            "wrong_host_name",
            ctx.roots.clone(),
            "wrong.test".to_string(),
        ),
        (
            "pinned_leaf",
            Trust::PinnedLeafSha256(ctx.pin),
            ctx.config.server_name.clone(),
        ),
        (
            "wrong_pin",
            Trust::PinnedLeafSha256([0x5a; 32]),
            ctx.config.server_name.clone(),
        ),
    ];
    for (label, trust, name) in cases {
        let options = HandOptions {
            trust: trust.clone(),
            server_name: name,
            ..HandOptions::new(ctx, base.port, base.mode)
        };
        out[label] = match hand_connect(ctx, &options).await {
            Ok(session) => {
                let tls = serde_json::to_value(&session.evidence.control_tls).unwrap();
                let quit = session.quit().await;
                json!({ "hand": "connected", "control_tls": tls, "quit": quit })
            }
            Err(error) => json!({ "hand": error }),
        };
        if label == "unrelated_ca" {
            out[label]["suppaftp"] =
                match supp_connect(ctx, V4, server.explicit, TlsMode::Explicit, &trust).await {
                    Ok(ftp) => {
                        let _ = supp::quit(ftp, &ctx.limits).await;
                        json!("connected")
                    }
                    Err(error) => json!(error),
                };
        }
    }
    out
}

async fn auth_refused(ctx: &Ctx, port: u16) -> Value {
    let hand = match hand_connect(ctx, &HandOptions::new(ctx, port, TlsMode::Explicit)).await {
        Ok(session) => {
            session.retire();
            json!("connected (unexpected)")
        }
        Err(error) => json!(error),
    };
    let supp = match supp_connect(ctx, V4, port, TlsMode::Explicit, &ctx.roots).await {
        Ok(ftp) => {
            drop(ftp);
            json!("connected (unexpected)")
        }
        Err(error) => json!(error),
    };
    json!({ "hand": hand, "suppaftp": supp })
}

async fn matrix(ctx: &Ctx) -> Value {
    let sockets_before = meter::open_sockets().ok();
    let mut servers = json!({});
    for server in &ctx.config.servers {
        eprintln!("matrix: {}", server.name);
        servers[&server.name] = server_matrix(ctx, server).await;
    }
    let mut trust = json!({});
    let mut refused = json!(null);
    if let Some(server) = ctx.config.servers.iter().find(|server| server.mlsd) {
        trust = trust_matrix(ctx, server).await;
    }
    if let Some(port) = ctx.config.servers.iter().find_map(|server| server.plain) {
        refused = auth_refused(ctx, port).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    json!({
        "servers": servers,
        "trust": trust,
        "auth_tls_refused_by_tls_disabled_listener": refused,
        "client_sockets": { "before": sockets_before, "after": meter::open_sockets().ok() },
    })
}

async fn perf(ctx: &Ctx, server_name: &str, path: &str, route: &str) -> Value {
    let server = ctx
        .config
        .servers
        .iter()
        .find(|server| server.name == server_name)
        .expect("server")
        .clone();
    let budget = PassBudget::default();
    let mut out = json!({
        "server": server_name,
        "path": path,
        "route": route,
        "client_sockets_before": meter::open_sockets().ok(),
    });
    match route {
        "hand" | "hand-list" => {
            let options = HandOptions::new(ctx, server.explicit, TlsMode::Explicit);
            let mut session = hand_connect(ctx, &options).await.expect("connect");
            let listing = if route == "hand" {
                Listing::Mlsd
            } else {
                Listing::ListLinesOnly
            };
            let baseline = meter::reset_peak();
            let started = Instant::now();
            let mut entries = 0u64;
            let report = session
                .list_pass(
                    listing,
                    path.as_bytes(),
                    &budget,
                    &CancelToken::default(),
                    &mut |batch: &[Entry]| entries += batch.len() as u64,
                )
                .await
                .expect("pass");
            out["elapsed_ms"] = json!(started.elapsed().as_secs_f64() * 1e3);
            out["peak_heap_delta_bytes"] = json!(meter::peak_heap().saturating_sub(baseline));
            out["entries_delivered"] = json!(entries);
            out["lines"] = json!(report.lines);
            out["data_bytes"] = json!(report.data_bytes);
            out["completeness"] = serde_json::to_value(&report.completeness).unwrap();
            out["data_tls"] = serde_json::to_value(&report.data_tls).unwrap();
            out["first_batch_ms"] = json!(report.first_batch_ms);
            let _ = session.quit().await;
        }
        "supp-stream" => {
            let mut ftp = supp_connect(ctx, V4, server.explicit, TlsMode::Explicit, &ctx.roots)
                .await
                .expect("connect");
            let baseline = meter::reset_peak();
            let started = Instant::now();
            let mut entries = 0u64;
            let report = supp::mlsd_stream(
                &mut ftp,
                path,
                &ctx.limits,
                &budget,
                &CancelToken::default(),
                &mut |batch: &[Entry]| entries += batch.len() as u64,
            )
            .await;
            out["elapsed_ms"] = json!(started.elapsed().as_secs_f64() * 1e3);
            out["peak_heap_delta_bytes"] = json!(meter::peak_heap().saturating_sub(baseline));
            out["entries_delivered"] = json!(entries);
            out["data_bytes"] = json!(report.data_bytes);
            out["completeness"] = serde_json::to_value(&report.completeness).unwrap();
            let _ = supp::quit(ftp, &ctx.limits).await;
        }
        "supp-collect" => {
            let mut ftp = supp_connect(ctx, V4, server.explicit, TlsMode::Explicit, &ctx.roots)
                .await
                .expect("connect");
            let baseline = meter::reset_peak();
            let collected = supp::mlsd_collect(&mut ftp, path, Duration::from_secs(300)).await;
            out["elapsed_ms"] = json!(collected.elapsed_ms);
            out["peak_heap_delta_bytes"] = json!(meter::peak_heap().saturating_sub(baseline));
            out["lines"] = json!(collected.lines);
            out["error"] = json!(collected.error);
            out["decoded_bytes"] = json!(collected.decoded_bytes);
            let _ = supp::quit(ftp, &ctx.limits).await;
        }
        other => panic!("unknown route {other}"),
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    out["client_sockets_after"] = json!(meter::open_sockets().ok());
    out["live_heap_after_bytes"] = json!(meter::current_heap());
    out
}
