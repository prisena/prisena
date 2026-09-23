//! Synthetic-only executable acceptance matrix. Never accepts a secret in argv.
use prisena_sqlcipher_credential_spike::{Vault, VaultError};
use rusqlite::{Connection, backup::Backup, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

type GateResult<T> = Result<T, String>;

#[derive(Serialize, Deserialize)]
struct ChildInput {
    password: Zeroizing<Vec<u8>>,
    binding: String,
    payload: Zeroizing<Vec<u8>>,
}

fn required(condition: bool, message: &str) -> GateResult<()> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

fn safe<T>(result: Result<T, VaultError>) -> GateResult<T> {
    result.map_err(|error| format!("vault: {error:?}"))
}

fn io<T>(result: std::io::Result<T>) -> GateResult<T> {
    result.map_err(|error| format!("io: {:?}", error.kind()))
}

fn sql<T>(result: rusqlite::Result<T>) -> GateResult<T> {
    // Do not print SQL, query arguments or provider diagnostics.
    result.map_err(|_| "SQL operation failed".to_owned())
}

fn sentinel(label: &str) -> GateResult<Zeroizing<Vec<u8>>> {
    let mut random = [0_u8; 24];
    getrandom::fill(&mut random).map_err(|_| "random source failed".to_owned())?;
    let mut value = Zeroizing::new(format!("SYNTHETIC_ONLY_{label}_").into_bytes());
    for byte in random {
        value.extend_from_slice(format!("{byte:02x}").as_bytes());
    }
    Ok(value)
}

fn request(password: &[u8], binding: &str, payload: &[u8]) -> ChildInput {
    ChildInput {
        password: Zeroizing::new(password.to_vec()),
        binding: binding.to_owned(),
        payload: Zeroizing::new(payload.to_vec()),
    }
}

fn spawn_child(mode: &str, path: &Path, input: &ChildInput) -> GateResult<Child> {
    let mut child = io(Command::new(io(std::env::current_exe())?)
        .args(["--child", mode])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn())?;
    let body = Zeroizing::new(serde_json::to_vec(input).map_err(|_| "input encoding failed")?);
    let mut stdin = child.stdin.take().ok_or("missing child input")?;
    io(stdin.write_all(&body))?;
    drop(stdin);
    Ok(child)
}

fn fresh_process_read(path: &Path, input: &ChildInput, success: bool) -> GateResult<()> {
    let output = io(spawn_child("read", path, input)?.wait_with_output())?;
    required(
        output.status.success() == success,
        "fresh-process read outcome differs",
    )?;
    if success {
        required(output.stdout == b"verified\n", "unexpected child output")?;
    } else {
        required(
            output.status.code() == Some(17) && output.stdout.is_empty(),
            "child crashed instead of rejecting input",
        )?;
    }
    Ok(())
}

fn active_child(mode: &str, path: &Path, input: &ChildInput) -> GateResult<Child> {
    let mut child = spawn_child(mode, path, input)?;
    let stdout = child.stdout.take().ok_or("missing child output")?;
    let mut line = String::new();
    io(BufReader::new(stdout).read_line(&mut line))?;
    if line != "ready\n" {
        let _ = child.kill();
        let _ = child.wait();
        return Err("crash fixture did not reach barrier".to_owned());
    }
    Ok(child)
}

fn kill_at_barrier(mut child: Child) -> GateResult<()> {
    io(child.kill())?;
    required(
        !io(child.wait())?.success(),
        "fixture did not terminate abnormally",
    )
}

fn scan(path: &Path, needles: &[&[u8]]) -> GateResult<usize> {
    let bytes = io(fs::read(path))?;
    for needle in needles {
        required(!needle.is_empty(), "empty scan needle")?;
        required(
            !bytes.windows(needle.len()).any(|w| w == *needle),
            "plaintext sentinel on disk",
        )?;
        let utf16: Vec<u8> = needle.iter().flat_map(|b| [*b, 0]).collect();
        required(
            !bytes.windows(utf16.len()).any(|w| w == utf16),
            "UTF-16 sentinel on disk",
        )?;
    }
    Ok(bytes.len())
}

fn integrity(connection: &Connection) -> GateResult<()> {
    let mut statement = sql(connection.prepare("PRAGMA cipher_integrity_check"))?;
    let mut rows = sql(statement.query([]))?;
    required(
        sql(rows.next())?.is_none(),
        "cipher integrity reported an error",
    )?;
    let result: String = sql(connection.query_row("PRAGMA integrity_check", [], |row| row.get(0)))?;
    required(result == "ok", "SQLite integrity reported an error")
}

fn child_main(mode: &str, path: &Path) -> GateResult<()> {
    let mut bytes = Zeroizing::new(Vec::new());
    io(std::io::stdin().take(1_048_577).read_to_end(&mut bytes))?;
    required(bytes.len() <= 1_048_576, "oversized fixture input")?;
    let input: ChildInput = serde_json::from_slice(&bytes).map_err(|_| "invalid fixture input")?;
    let vault = safe(Vault::open_existing(path, input.password))?;
    if mode == "read" {
        let result = safe(vault.read(&input.binding))?.ok_or("fixture binding absent")?;
        required(
            result.as_slice() == input.payload.as_slice(),
            "fixture mismatch",
        )?;
        integrity(vault.diagnostics())?;
        safe(vault.close())?;
        println!("verified");
        return Ok(());
    }
    required(
        matches!(mode, "crash-rollback" | "crash-commit"),
        "unknown child mode",
    )?;
    sql(vault
        .diagnostics()
        .execute_batch("PRAGMA journal_mode=DELETE; PRAGMA cache_size=2; BEGIN IMMEDIATE;"))?;
    let changed = sql(vault.diagnostics().execute(
        "UPDATE vault_credentials SET payload=?1 WHERE binding_id=?2",
        params![input.payload.as_slice(), input.binding],
    ))?;
    required(changed == 1, "crash fixture row missing")?;
    if mode == "crash-commit" {
        sql(vault.diagnostics().execute_batch("COMMIT"))?;
    }
    println!("ready");
    io(std::io::stdout().flush())?;
    // Parent kills this process. No Rust destructor or SQLite close is run.
    loop {
        std::thread::park_timeout(Duration::from_secs(30));
    }
}

fn validation(expected_version: Option<&str>) -> GateResult<Value> {
    let overall = Instant::now();
    let dir = io(tempfile::Builder::new()
        .prefix("prisena-sqlcipher-synthetic-")
        .tempdir())?;
    let root = dir.path();
    let path = root.join("credentials.db");
    let password = sentinel("MASTER")?;
    let wrong = sentinel("WRONG")?;
    let payload = sentinel("CREDENTIAL")?;
    let new_password = sentinel("NEW_MASTER")?;
    let mut cases = Vec::new();
    let mut pass = |name: &str| cases.push(json!({"case":name,"passed":true}));

    required(
        Vault::create(&root.join("empty.db"), Zeroizing::new(vec![])).is_err(),
        "empty password accepted",
    )?;
    let raw_key = Zeroizing::new(format!("x'{}'", "ab".repeat(32)).into_bytes());
    required(
        Vault::create(&root.join("raw.db"), raw_key).is_err(),
        "raw-key syntax accepted as master password",
    )?;
    required(
        !root.join("empty.db").exists() && !root.join("raw.db").exists(),
        "invalid password created files",
    )?;
    pass("empty_and_raw_key_passwords_rejected_without_file_creation");

    let start = Instant::now();
    let mut vault = safe(Vault::create(&path, password.clone()))?;
    let create_ms = start.elapsed().as_secs_f64() * 1000.0;
    let info = vault.cipher_info();
    if let Some(expected) = expected_version {
        required(
            info.version.split_whitespace().next() == Some(expected),
            "unexpected linked SQLCipher version",
        )?;
    }
    required(
        info.provider.to_lowercase().contains("openssl"),
        "expected OpenSSL provider",
    )?;
    let engine = json!({
        "cipher_version": info.version, "provider": info.provider,
        "provider_version": info.provider_version, "sqlite_version": info.sqlite_version,
        "cipher_status": info.cipher_status,
    });
    let options: Vec<String> = sql(vault.diagnostics().prepare("PRAGMA compile_options"))?
        .query_map([], |row| row.get(0))
        .map_err(|_| "compile options unavailable")?
        .collect::<rusqlite::Result<_>>()
        .map_err(|_| "compile options invalid")?;
    required(
        options
            .iter()
            .any(|o| o == "TEMP_STORE=2" || o == "TEMP_STORE=3"),
        "file temporary stores permitted by build",
    )?;
    let temp_store: i64 = sql(vault
        .diagnostics()
        .query_row("PRAGMA temp_store", [], |row| row.get(0)))?;
    let sync: i64 = sql(vault
        .diagnostics()
        .query_row("PRAGMA synchronous", [], |row| row.get(0)))?;
    required(
        temp_store == 2 && sync == 2,
        "unexpected persistence settings",
    )?;
    let settings = json!({"temp_store":temp_store,"synchronous":sync,"compile_options":options});
    pass("runtime_engine_provider_and_temp_store_verified");

    let mut cipher_settings = serde_json::Map::new();
    for (pragma, expected) in [
        ("kdf_iter", "256000"),
        ("cipher_kdf_algorithm", "PBKDF2_HMAC_SHA512"),
        ("cipher_hmac_algorithm", "HMAC_SHA512"),
        ("cipher_use_hmac", "1"),
        ("cipher_page_size", "4096"),
        ("cipher_memory_security", "1"),
    ] {
        let value: String =
            sql(vault
                .diagnostics()
                .query_row(&format!("PRAGMA {pragma}"), [], |row| row.get(0)))?;
        required(value == expected, "unexpected runtime cryptographic policy")?;
        cipher_settings.insert(pragma.to_owned(), json!(value));
    }
    pass("runtime_kdf_hmac_page_and_memory_policy_verified");

    safe(vault.insert("binding-1", &payload))?;
    required(
        safe(vault.read("binding-1"))?.as_deref().map(Vec::as_slice) == Some(payload.as_slice()),
        "readback mismatch",
    )?;
    required(
        vault.insert("binding-1", b"overwrite-attempt").is_err(),
        "duplicate overwrote record",
    )?;
    required(
        safe(vault.read("binding-1"))?.as_deref().map(Vec::as_slice) == Some(payload.as_slice()),
        "duplicate changed record",
    )?;
    required(
        vault.insert("bad/id", &payload).is_err(),
        "invalid binding accepted",
    )?;
    required(
        vault.insert("oversized", &vec![0_u8; 65_537]).is_err(),
        "oversized payload accepted",
    )?;
    required(
        safe(vault.read("missing"))?.is_none(),
        "missing record not absent",
    )?;
    safe(vault.insert("temporary", &payload))?;
    required(
        safe(vault.delete("temporary"))? && !safe(vault.delete("temporary"))?,
        "delete semantics differ",
    )?;
    integrity(vault.diagnostics())?;
    pass("bounded_crud_duplicate_and_integrity");
    safe(vault.close())?;
    let unchanged = io(fs::read(&path))?;
    required(
        Vault::create(&path, password.clone()).is_err(),
        "create overwrote vault",
    )?;
    required(
        Vault::open_existing(&path, wrong.clone()).is_err(),
        "wrong password accepted",
    )?;
    required(
        io(fs::read(&path))? == unchanged,
        "failed opening modified vault",
    )?;
    let missing_path = root.join("absent.db");
    required(
        Vault::open_existing(&missing_path, password.clone()).is_err() && !missing_path.exists(),
        "open created absent vault",
    )?;
    pass("wrong_password_existing_create_and_missing_open_preserve_files");

    fresh_process_read(&path, &request(&password, "binding-1", &payload), true)?;
    fresh_process_read(&path, &request(&wrong, "binding-1", &payload), false)?;
    pass("restart_in_fresh_process_and_wrong_password");

    let no_key = sql(Connection::open(&path))?;
    required(
        no_key
            .query_row("SELECT count(*) FROM sqlite_master", [], |row| {
                row.get::<_, i64>(0)
            })
            .is_err(),
        "unkeyed access succeeded",
    )?;
    drop(no_key);
    let plain_path = root.join("plaintext-negative-control.db");
    let plain = sql(Connection::open(&plain_path))?;
    sql(plain.execute_batch("CREATE TABLE sample(payload BLOB)"))?;
    sql(plain.execute("INSERT INTO sample VALUES (?1)", [payload.as_slice()]))?;
    drop(plain);
    let plain_bytes = io(fs::read(&plain_path))?;
    required(
        plain_bytes
            .windows(payload.len())
            .any(|w| w == payload.as_slice()),
        "plaintext control has no sentinel",
    )?;
    required(
        scan(&plain_path, &[&payload]).is_err(),
        "negative control did not detect plaintext",
    )?;
    required(
        Vault::open_existing(&plain_path, password.clone()).is_err(),
        "plaintext accepted as encrypted vault",
    )?;
    io(fs::remove_file(plain_path))?;
    pass("unkeyed_and_plaintext_paths_rejected_with_scanner_control");

    for (file, offset) in [
        ("tampered-header.db", 80_usize),
        ("tampered-data.db", 4_096 + 80),
    ] {
        let damaged_path = root.join(file);
        let mut damaged = io(fs::read(&path))?;
        required(damaged.len() > offset, "tamper fixture too small")?;
        damaged[offset] ^= 0x40;
        io(fs::write(&damaged_path, &damaged))?;
        let failed = match Vault::open_existing(&damaged_path, password.clone()) {
            Err(_) => true,
            Ok(opened) => {
                integrity(opened.diagnostics()).is_err() || opened.read("binding-1").is_err()
            }
        };
        required(failed, "tamper was not detected")?;
        required(
            io(fs::read(&damaged_path))? == damaged,
            "tamper handling rewrote file",
        )?;
    }
    let truncated = root.join("truncated.db");
    let original = io(fs::read(&path))?;
    io(fs::write(&truncated, &original[..original.len() / 2]))?;
    let failed = match Vault::open_existing(&truncated, password.clone()) {
        Err(_) => true,
        Ok(opened) => integrity(opened.diagnostics()).is_err() || opened.read("binding-1").is_err(),
    };
    required(failed, "truncation was not detected")?;
    required(
        io(fs::read(&truncated))? == original[..original.len() / 2],
        "truncation handling rewrote file",
    )?;
    pass("header_data_tampering_and_truncation_detected");

    let mut vault = safe(Vault::open_existing(&path, password.clone()))?;
    sql(vault
        .diagnostics()
        .execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0"))?;
    let wal_payload = sentinel("WAL_SECRET")?;
    safe(vault.insert("wal-binding", &wal_payload))?;
    let wal_path = PathBuf::from(format!("{}-wal", path.display()));
    let wal_bytes = scan(&wal_path, &[&password, &payload, &wal_payload])?;
    required(wal_bytes > 32, "WAL fixture missing data pages")?;
    let backup_path = root.join("encrypted-backup.db");
    let mut backup_vault = safe(Vault::create(&backup_path, password.clone()))?;
    {
        let backup = sql(Backup::new(
            vault.diagnostics(),
            backup_vault.diagnostics_mut(),
        ))?;
        sql(backup.run_to_completion(16, Duration::from_millis(1), None))?;
    }
    integrity(backup_vault.diagnostics())?;
    safe(backup_vault.close())?;
    fresh_process_read(
        &backup_path,
        &request(&password, "wal-binding", &wal_payload),
        true,
    )?;
    fresh_process_read(
        &backup_path,
        &request(&wrong, "wal-binding", &wal_payload),
        false,
    )?;
    scan(&backup_path, &[&password, &payload, &wal_payload])?;
    pass("active_wal_encrypted_backup_reopens_in_fresh_process");
    sql(vault
        .diagnostics()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode=DELETE"))?;

    let old_large = Zeroizing::new(
        payload
            .iter()
            .copied()
            .cycle()
            .take(32_768)
            .collect::<Vec<_>>(),
    );
    let new_large = Zeroizing::new(
        wal_payload
            .iter()
            .copied()
            .cycle()
            .take(32_768)
            .collect::<Vec<_>>(),
    );
    safe(vault.insert("crash-binding", &old_large))?;
    safe(vault.close())?;
    let before_crash = io(fs::read(&path))?;
    let crash = active_child(
        "crash-rollback",
        &path,
        &request(&password, "crash-binding", &new_large),
    )?;
    let journal = PathBuf::from(format!("{}-journal", path.display()));
    let journal_scan = scan(&journal, &[&password, &payload, &wal_payload]);
    let spilled = io(fs::read(&path)).map(|bytes| bytes != before_crash);
    // Always terminate the fixture, including on a failed assertion.
    kill_at_barrier(crash)?;
    let journal_bytes = journal_scan?;
    required(spilled?, "uncommitted pages did not spill to the main file")?;
    required(
        journal_bytes > 512,
        "rollback journal did not contain pages",
    )?;
    fresh_process_read(
        &path,
        &request(&password, "crash-binding", &old_large),
        true,
    )?;
    pass("SIGKILL_before_commit_recovers_previous_record_and_encrypted_journal");
    let crash = active_child(
        "crash-commit",
        &path,
        &request(&password, "crash-binding", &new_large),
    )?;
    kill_at_barrier(crash)?;
    fresh_process_read(
        &path,
        &request(&password, "crash-binding", &new_large),
        true,
    )?;
    pass("SIGKILL_after_commit_preserves_committed_record");

    // A second writer blocks the native rekey transaction. Older engines may
    // report success although the new password never commits to the file.
    let blocked_path = root.join("blocked-rekey.db");
    let mut blocker = safe(Vault::create(&blocked_path, password.clone()))?;
    safe(blocker.insert("blocked-binding", &payload))?;
    let mut attempted = safe(Vault::open_existing(&blocked_path, password.clone()))?;
    sql(blocker.diagnostics().execute_batch("BEGIN IMMEDIATE"))?;
    let rejected_blocked_rekey = attempted.rekey(new_password.clone()).is_err();
    safe(attempted.close())?;
    sql(blocker.diagnostics().execute_batch("ROLLBACK"))?;
    safe(blocker.close())?;
    fresh_process_read(
        &blocked_path,
        &request(&password, "blocked-binding", &payload),
        true,
    )?;
    fresh_process_read(
        &blocked_path,
        &request(&new_password, "blocked-binding", &payload),
        false,
    )?;

    let mut vault = safe(Vault::open_existing(&path, password.clone()))?;
    required(
        vault.rekey(Zeroizing::new(vec![])).is_err(),
        "empty replacement password accepted",
    )?;
    let rekey_start = Instant::now();
    safe(vault.rekey(new_password.clone()))?;
    let rekey_ms = rekey_start.elapsed().as_secs_f64() * 1000.0;
    safe(vault.close())?;
    fresh_process_read(&path, &request(&new_password, "binding-1", &payload), true)?;
    fresh_process_read(&path, &request(&password, "binding-1", &payload), false)?;
    fresh_process_read(
        &backup_path,
        &request(&password, "wal-binding", &wal_payload),
        true,
    )?;
    fresh_process_read(
        &backup_path,
        &request(&new_password, "wal-binding", &wal_payload),
        false,
    )?;
    pass("rekey_new_password_works_old_fails_and_backup_keeps_original_password");

    let mut unlock_ms = Vec::new();
    let mut insert_ms = Vec::new();
    for n in 0..5 {
        let start = Instant::now();
        let mut current = safe(Vault::open_existing(&path, new_password.clone()))?;
        unlock_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        let start = Instant::now();
        safe(current.insert(&format!("latency-{n}"), &payload))?;
        insert_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        safe(current.close())?;
    }
    pass("five_independent_unlock_and_durable_insert_samples");

    let mut scanned_files = 0;
    let mut scanned_bytes = 0;
    for entry in io(fs::read_dir(root))? {
        let entry = io(entry)?;
        if io(entry.file_type())?.is_file() {
            scanned_bytes += scan(
                &entry.path(),
                &[&password, &wrong, &new_password, &payload, &wal_payload],
            )?;
            scanned_files += 1;
        }
    }
    pass("all_remaining_synthetic_database_artifacts_free_of_secret_sentinels");
    cases.push(json!({"case":"blocked_rekey_reports_failure_and_keeps_original_password", "passed":rejected_blocked_rekey}));
    let database_bytes = io(fs::metadata(&path))?.len();
    let result = json!({
        "passed":rejected_blocked_rekey, "platform":std::env::consts::OS, "architecture":std::env::consts::ARCH,
        "engine":engine, "settings":settings, "cipher_settings":cipher_settings, "cases":cases,
        "timings_ms":{"create":create_ms,"rekey":rekey_ms,"unlock_samples":unlock_ms,"insert_samples":insert_ms},
        "artifacts":{"database_bytes":database_bytes,"active_wal_bytes":wal_bytes,"hot_journal_bytes":journal_bytes,
            "scanned_files":scanned_files,"scanned_bytes":scanned_bytes},
        "duration_seconds":overall.elapsed().as_secs_f64(),
        "limits":["synthetic data only", "no GUI or Worker integration", "no Windows runtime test", "no power-loss simulation", "no process-memory secrecy proof"]
    });
    // Explicit close checks cleanup, rather than ignoring a TempDir drop error.
    io(dir.close())?;
    Ok(result)
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.get(1).is_some_and(|arg| arg == "--child") {
        let result = match (args.get(2), args.get(3)) {
            (Some(mode), Some(path)) => child_main(mode, Path::new(path)),
            _ => Err("invalid fixture invocation".to_owned()),
        };
        if result.is_err() {
            std::process::exit(17);
        }
        return;
    }
    let expected = args.get(1).map(String::as_str);
    match validation(expected) {
        Ok(report) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&report).expect("report serializes")
            );
            if report["passed"] != true {
                std::process::exit(1);
            }
        }
        Err(error) => {
            eprintln!("{}", json!({"passed":false,"error":error}));
            std::process::exit(1);
        }
    }
}
