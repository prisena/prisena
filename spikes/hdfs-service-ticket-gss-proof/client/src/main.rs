use hdfs_native::{ClientBuilder, HdfsError, ProofFault, ServiceTicketProof, WriteOptions};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::ffi::{CString, c_char, c_void};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::time::{Duration, Instant};

const NN: &str = "nn/localhost@PRISENA.GSS.PROOF";
const DN: &str = "dn/localhost@PRISENA.GSS.PROOF";
const MAX_BUNDLE: usize = 32784;
const PATH: &str = "/prisena-tests/service-ticket-gss/proof.parquet";

#[repr(C)]
#[derive(Default)]
struct BridgeError {
    stage: i32,
    code: i32,
    detail: i64,
}

unsafe extern "C" {
    fn bridge_host_acquire(
        profile: *const c_char,
        keytab: *const c_char,
        principal: *const c_char,
        nn: *const c_char,
        dn: *const c_char,
        minimum: u32,
        bundle: *mut *mut u8,
        length: *mut usize,
        error: *mut BridgeError,
    ) -> i32;
    fn bridge_bundle_free(bundle: *mut u8, length: usize);
    fn bridge_worker_import(
        profile: *const c_char,
        bundle: *const u8,
        length: usize,
        principal: *const c_char,
        nn: *const c_char,
        dn: *const c_char,
        minimum: u32,
        diagnostic: i32,
        worker: *mut *mut c_void,
        error: *mut BridgeError,
    ) -> i32;
    fn bridge_worker_gss_cred(worker: *mut c_void, index: usize) -> *mut c_void;
    fn bridge_worker_expiry(worker: *mut c_void, index: usize) -> i64;
    fn bridge_worker_enctype(worker: *mut c_void, index: usize) -> i32;
    fn bridge_worker_explicit_gss_profile(worker: *mut c_void) -> i32;
    fn bridge_worker_service_only_inventory(worker: *mut c_void) -> i32;
    fn bridge_gss_init_address() -> usize;
    fn bridge_gss_context_enctype(context: *mut c_void, enctype: *mut i32) -> i32;
    fn bridge_worker_free(worker: *mut c_void);
    fn dup2(old: i32, new: i32) -> i32;
    #[cfg(proof_confinement)]
    fn proof_validate_empty_environment(error: *mut c_char, capacity: usize) -> i32;
    #[cfg(proof_confinement)]
    fn proof_enter_sandbox(
        scope: *const c_char,
        mit: *const c_char,
        bridge: *const c_char,
        error: *mut c_char,
        capacity: usize,
    ) -> i32;
}

struct WorkerOwner(*mut c_void);
// The bridge's immutable caches/credentials are retained by every context Arc.
// MIT serializes credential/context mutation; only final Drop destroys caches.
unsafe impl Send for WorkerOwner {}
unsafe impl Sync for WorkerOwner {}
impl Drop for WorkerOwner {
    fn drop(&mut self) {
        unsafe { bridge_worker_free(self.0) };
    }
}

fn emit(value: Value) {
    println!("{value}");
}
fn c(value: &str) -> Result<CString, &'static str> {
    if value.is_empty() || value.len() > 4096 {
        return Err("argument bound refused");
    }
    CString::new(value).map_err(|_| "NUL argument refused")
}

fn classify(error: &HdfsError) -> Value {
    match error {
        HdfsError::GSSAPIError(major, minor, _) => {
            json!({"kind":"GSSAPIError","major":major.bits(),"minor":minor})
        }
        HdfsError::RPCError(class, _) | HdfsError::FatalRPCError(class, _) => {
            let short = class.rsplit('.').next().unwrap_or_default();
            let kind = match short {
                "AccessControlException"
                | "InvalidToken"
                | "SaslException"
                | "FileNotFoundException" => short,
                _ => "unclassified",
            };
            json!({"kind":"RPCError","class":kind})
        }
        HdfsError::SASLError(message) => {
            // Only our fixed proof strings are exposed, never a peer payload.
            let known = [
                "GSS context flags refused",
                "actual GSS identity, flags or enctype refused",
                "actual GSS enctype inquiry failed",
                "NameNode advertised GSS identity refused",
                "actual GSS unwrap integrity, sequence or confidentiality refused",
                "peer does not offer actual SASL privacy",
                "proof credential owner retired",
            ];
            json!({"kind":"SASLError","tag":known.into_iter().find(|s| *s == message).unwrap_or("unclassified")})
        }
        HdfsError::IOError(error) => {
            json!({"kind":"IOError","ioKind":format!("{:?}",error.kind()),"osCode":error.raw_os_error()})
        }
        HdfsError::DataTransferError(_) => json!({"kind":"DataTransferError"}),
        HdfsError::OperationFailed(_) => json!({"kind":"OperationFailed"}),
        HdfsError::FileNotFound(_) => json!({"kind":"FileNotFound"}),
        _ => json!({"kind":"otherRejectedOperation"}),
    }
}

fn host(args: &[String]) -> Result<bool, &'static str> {
    if args.len() != 8 {
        return Err(
            "host HOST_PROFILE KEYTAB PRINCIPAL WORKER_PROFILE ORACLE OP CONFINED requires seven arguments",
        );
    }
    let (profile, keytab, principal, worker_profile, oracle, operation, confined) = (
        &args[1], &args[2], &args[3], &args[4], &args[5], &args[6], &args[7],
    );
    if ![
        "ranges",
        "seed",
        "tamper-nn",
        "tamper-dn",
        "replay-nn",
        "replay-dn",
        "invalid-token",
        "open-only",
        "expired",
    ]
    .contains(&operation.as_str())
    {
        return Err("unknown finite operation");
    }
    for path in [profile, keytab, worker_profile, oracle] {
        if !Path::new(path)
            .canonicalize()
            .map_err(|_| "owned input missing")?
            .starts_with("/private/tmp")
        {
            return Err("only owned temporary fixture inputs accepted");
        }
    }
    let (profile_c, keytab_c, principal_c, nn, dn) =
        (c(profile)?, c(keytab)?, c(principal)?, c(NN)?, c(DN)?);
    let mut bundle = std::ptr::null_mut();
    let mut length = 0;
    let mut error = BridgeError::default();
    let result = unsafe {
        bridge_host_acquire(
            profile_c.as_ptr(),
            keytab_c.as_ptr(),
            principal_c.as_ptr(),
            nn.as_ptr(),
            dn.as_ptr(),
            30,
            &mut bundle,
            &mut length,
            &mut error,
        )
    };
    if result != 0 {
        emit(
            json!({"event":"hostAcquisitionRejected","stage":error.stage,"code":error.code,"detail":error.detail}),
        );
        return Ok(false);
    }
    if bundle.is_null() || length == 0 || length > MAX_BUNDLE {
        unsafe { bridge_bundle_free(bundle, length) };
        return Err("native bridge bundle bound refused");
    }
    let (mut parent, child) = UnixStream::pair().map_err(|_| "private IPC failed")?;
    parent
        .set_write_timeout(Some(Duration::from_secs(15)))
        .map_err(|_| "IPC timeout setup failed")?;
    let fd = child.as_raw_fd();
    let mut command = Command::new(std::env::current_exe().map_err(|_| "executable missing")?);
    command
        .args([
            "worker",
            principal,
            worker_profile,
            oracle,
            operation,
            confined,
        ])
        .env_clear()
        .current_dir("/");
    unsafe {
        command.pre_exec(move || {
            if dup2(fd, 198) == -1 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    let spawned = command.spawn();
    drop(child);
    let mut process = match spawned {
        Ok(process) => process,
        Err(_) => {
            unsafe { bridge_bundle_free(bundle, length) };
            return Err("empty-environment child spawn failed");
        }
    };
    let write_result = parent
        .write_all(&(length as u32).to_be_bytes())
        .and_then(|_| parent.write_all(unsafe { std::slice::from_raw_parts(bundle, length) }));
    unsafe { bridge_bundle_free(bundle, length) };
    drop(parent);
    if write_result.is_err() {
        let _ = process.kill();
        let _ = process.wait();
        return Err("private credential transfer failed");
    }
    let started = Instant::now();
    loop {
        if let Some(status) = process.try_wait().map_err(|_| "child observation failed")? {
            emit(
                json!({"event":"hostChildTerminal","success":status.success(),"exitCode":status.code(),"credentialBytesLogged":false}),
            );
            return Ok(status.success());
        }
        if started.elapsed() > Duration::from_secs(if operation == "expired" { 70 } else { 35 }) {
            let _ = process.kill();
            let _ = process.wait();
            emit(json!({"event":"childDeadlineExceeded","applicationAcceptance":false}));
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

async fn operate(operation: &str, principal: &str, oracle: &str) -> Result<Value, HdfsError> {
    let client = ClientBuilder::new()
        .with_url("hdfs://localhost:19100")
        .with_config_dir("/private/tmp/prisena-hdfs-proof-no-config")
        .with_config([
            ("hadoop.security.authentication", "kerberos"),
            ("hadoop.rpc.protection", "privacy"),
            ("dfs.data.transfer.protection", "privacy"),
            ("dfs.client.use.datanode.hostname", "true"),
            ("dfs.client.failover.max.attempts", "0"),
        ])
        .build()?;
    if operation == "seed" {
        if principal != "hadoop@PRISENA.GSS.PROOF" {
            return Err(HdfsError::InvalidArgument("fixture admin required".into()));
        }
        let source = std::fs::read(oracle)?;
        if source.len() != 346300
            || format!("{:x}", Sha256::digest(&source))
                != "78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588"
        {
            return Err(HdfsError::InvalidArgument("fixture oracle refused".into()));
        }
        client
            .mkdirs("/prisena-tests/service-ticket-gss", 0o755, true)
            .await?;
        let mut writer = client
            .create(
                PATH,
                WriteOptions::default()
                    .block_size(65536)
                    .replication(1)
                    .permission(0o640),
            )
            .await?;
        writer.write_bytes(source.into()).await?;
        writer.close().await?;
        client
            .set_owner(PATH, Some("hadoop"), Some("users"))
            .await?;
        client.set_permission(PATH, 0o640).await?;
        return Ok(
            json!({"operation":"ownedFixtureAdminSeed","fixtureBytes":346300,"permission":"0640","applicationReadOnlyPath":false}),
        );
    }
    let reader = client.read(PATH).await?;
    if reader.file_length() != 346300 {
        return Err(HdfsError::InvalidArgument(
            "remote length differs from independent oracle".into(),
        ));
    }
    if operation == "open-only" {
        return Ok(
            json!({"operation":"openOnly","length":reader.file_length(),"payloadReturnedBytes":0}),
        );
    }
    let expected = File::open(oracle)?;
    let mut returned = 0;
    use std::os::unix::fs::FileExt;
    for (offset, length) in [(0, 4), (65520, 32), (131056, 64), (346292, 8)] {
        let mut bytes = vec![0; length];
        expected.read_exact_at(&mut bytes, offset as u64)?;
        let actual = reader.read_range(offset, length).await?;
        if actual.as_ref() != bytes {
            return Err(HdfsError::InvalidArgument("remote range mismatch".into()));
        }
        returned += actual.len();
    }
    Ok(
        json!({"operation":"nativeProtectedRanges","rangeCount":4,"returnedBytes":returned,"oracleEqual":true,
        "actualWireSourceBytesAccounted":false,"fullFileStagingFallback":false}),
    )
}

fn worker(args: &[String]) -> Result<bool, &'static str> {
    if args.len() != 6 {
        return Err("worker arguments refused");
    }
    let (principal, profile, oracle, operation, confined) =
        (&args[1], &args[2], &args[3], &args[4], args[5] == "true");
    #[cfg(target_os = "macos")]
    unsafe {
        std::env::remove_var("__CF_USER_TEXT_ENCODING");
    }
    if std::env::vars_os().next().is_some() {
        return Err("Worker environment is not empty");
    }
    if confined {
        #[cfg(proof_confinement)]
        {
            let mut error = [0 as c_char; 1024];
            if unsafe { proof_validate_empty_environment(error.as_mut_ptr(), error.len()) } != 0 {
                return Err("native empty environment validation failed");
            }
            let scope = c(Path::new(profile)
                .parent()
                .and_then(Path::to_str)
                .ok_or("worker scope missing")?)?;
            let mit = c(env!("PROOF_MIT_PREFIX"))?;
            let bridge = c(env!("PROOF_BRIDGE_DIR"))?;
            if unsafe {
                proof_enter_sandbox(
                    scope.as_ptr(),
                    mit.as_ptr(),
                    bridge.as_ptr(),
                    error.as_mut_ptr(),
                    error.len(),
                )
            } != 0
            {
                return Err("proof confinement refused");
            }
        }
        #[cfg(not(proof_confinement))]
        {
            return Err("binary has no compiled confinement helper");
        }
    }
    let mut input = unsafe { File::from_raw_fd(198) };
    let mut prefix = [0; 4];
    input
        .read_exact(&mut prefix)
        .map_err(|_| "private frame header missing")?;
    let length = u32::from_be_bytes(prefix) as usize;
    if length == 0 || length > MAX_BUNDLE {
        return Err("private bundle frame exceeds bound");
    }
    let mut bundle = vec![0; length];
    input
        .read_exact(&mut bundle)
        .map_err(|_| "private bundle frame truncated")?;
    drop(input);
    if operation == "expired" {
        std::thread::sleep(Duration::from_secs(50));
    }
    let (profile_c, principal_c, nn, dn) = (c(profile)?, c(principal)?, c(NN)?, c(DN)?);
    let mut raw = std::ptr::null_mut();
    let mut error = BridgeError::default();
    let imported = unsafe {
        bridge_worker_import(
            profile_c.as_ptr(),
            bundle.as_ptr(),
            bundle.len(),
            principal_c.as_ptr(),
            nn.as_ptr(),
            dn.as_ptr(),
            30,
            0,
            &mut raw,
            &mut error,
        )
    };
    bundle.fill(0);
    if imported != 0 {
        emit(
            json!({"event":"workerCredentialImportRejected","stage":error.stage,"code":error.code,"detail":error.detail,"confined":confined}),
        );
        return Ok(false);
    }
    let owner = Arc::new(WorkerOwner(raw));
    let expires = unsafe { bridge_worker_expiry(raw, 0).min(bridge_worker_expiry(raw, 1)) };
    emit(
        json!({"event":"workerCredentialImported","confined":confined,"environmentCount":0,"expiresAt":expires,
        "serviceOnlyInventory":unsafe{bridge_worker_service_only_inventory(raw)}==1,
        "explicitSealedProfile":unsafe{bridge_worker_explicit_gss_profile(raw)}==1,
        "ticketSessionEnctypes":[unsafe{bridge_worker_enctype(raw,0)},unsafe{bridge_worker_enctype(raw,1)}],
        "applicationAcceptance":false,"actualFourLaneWorkerProtocolProven":false}),
    );
    let proof = unsafe {
        ServiceTicketProof::install(
            format!("{}/lib/libgssapi_krb5.dylib", env!("PROOF_MIT_PREFIX")),
            bridge_gss_init_address(),
            principal.clone(),
            [NN.into(), DN.into()],
            [
                bridge_worker_gss_cred(raw, 0) as usize,
                bridge_worker_gss_cred(raw, 1) as usize,
            ],
            bridge_gss_context_enctype,
            owner.clone(),
            expires,
            match operation.as_str() {
                "tamper-nn" => ProofFault::TamperNameNode,
                "tamper-dn" => ProofFault::TamperDataNode,
                "replay-nn" => ProofFault::ReplayNameNode,
                "replay-dn" => ProofFault::ReplayDataNode,
                _ => ProofFault::None,
            },
            operation == "invalid-token",
        )
    }
    .map_err(|_| "explicit GSS client construction refused")?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|_| "runtime creation failed")?;
    let result = runtime.block_on(async {
        tokio::time::timeout(
            Duration::from_secs(25),
            operate(operation, principal, oracle),
        )
        .await
    });
    let passed = match result {
        Ok(Ok(value)) => {
            emit(json!({"event":"operationSucceeded","result":value}));
            true
        }
        Ok(Err(error)) => {
            emit(json!({"event":"operationRejected","error":classify(&error)}));
            false
        }
        Err(_) => {
            emit(json!({"event":"operationDeadlineExceeded","quiescenceProven":false}));
            false
        }
    };
    if let Ok((contexts, wraps, unwraps)) = proof.evidence() {
        let contexts: Vec<_> = contexts
            .into_iter()
            .map(|entry| {
                json!({"leg":format!("{:?}",entry.leg),"initiator":entry.initiator,
            "acceptor":entry.acceptor,"flags":entry.flags,"actualGssEnctype":entry.enctype})
            })
            .collect();
        emit(
            json!({"event":"actualProtectionEvidence","contexts":contexts,"encryptedWrapRecords":wraps,
            "authenticatedEncryptedUnwrapRecords":unwraps,"protectedRecordFailureMajor":proof.last_record_error(),"runtimeAliveTasks":runtime.metrics().num_alive_tasks(),
            "sourceQuiescenceProven":false,"jobAccountZeroProven":false,"applicationAcceptance":false}),
        );
    }
    proof
        .retire()
        .map_err(|_| "proof owner retirement failed")?;
    runtime.shutdown_timeout(Duration::from_secs(2));
    drop(proof);
    drop(owner);
    Ok(passed)
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("host") => host(&args),
        Some("worker") => worker(&args),
        _ => Err("host or worker mode required"),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(2),
        Err(message) => {
            emit(
                json!({"event":"proofInputOrSetupRejected","message":message,"applicationAcceptance":false}),
            );
            ExitCode::from(64)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_errors_exclude_peer_text_and_credential_paths() {
        let marker = "synthetic-private-token-keytab-and-peer-text";
        let errors = [
            HdfsError::SASLError(marker.into()),
            HdfsError::RPCError(marker.into(), marker.into()),
            HdfsError::OperationFailed(marker.into()),
            HdfsError::IOError(std::io::Error::other(marker)),
        ];
        for error in errors {
            assert!(!classify(&error).to_string().contains(marker));
        }
    }

    #[test]
    fn native_string_inputs_refuse_nul_and_unbounded_values() {
        assert!(c("principal\0other").is_err());
        assert!(c(&"a".repeat(4097)).is_err());
        assert!(c("").is_err());
    }
}
