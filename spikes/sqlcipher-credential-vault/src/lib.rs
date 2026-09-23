//! Isolated feasibility adapter; never use this spike with real credentials.
//!
//! The caller owns a private test directory and exclusive access to its files.
//! This is not a production filesystem, multi-process, backup, migration, or
//! credential-lifetime implementation. `diagnostics` deliberately exposes the
//! underlying connection for destructive synthetic-data tests only.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, OptionalExtension, ffi, params};
use zeroize::Zeroizing;

const APPLICATION_ID: i64 = 0x5052_5631;
const MAX_PASSWORD_BYTES: usize = 1024;
const MAX_BINDING_BYTES: usize = 128;
const MAX_PAYLOAD_BYTES: usize = 64 * 1024;

/// No inner error, path, SQL, parameter, or master password is retained.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VaultError {
    InvalidPassword,
    InvalidBinding,
    InvalidPayload,
    InvalidPath,
    AlreadyExists,
    Io,
    SqlCipherUnavailable,
    CipherInactive,
    UnlockFailed,
    InvalidSchema,
    DuplicateBinding,
    Database,
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "credential-vault proof failed: {self:?}")
    }
}

impl std::error::Error for VaultError {}

/// Non-secret runtime observations, safe for the proof report.
#[derive(Clone, Debug)]
pub struct CipherInfo {
    pub version: String,
    pub provider: String,
    pub provider_version: String,
    pub sqlite_version: String,
    pub cipher_status: Option<i64>,
}

// Intentionally no Debug: a keyed connection is a live secret-bearing owner.
pub struct Vault {
    connection: Connection,
    info: CipherInfo,
}

impl Vault {
    /// Reserve a missing path exclusively; never overwrite an existing file.
    /// An initialization failure may leave an empty/incomplete test file.
    pub fn create(path: &Path, password: Zeroizing<Vec<u8>>) -> Result<Self, VaultError> {
        validate_password(&password)?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                VaultError::AlreadyExists
            } else {
                VaultError::Io
            }
        })?;
        drop(file);
        let (mut connection, info) = open_keyed(path, password)?;
        let transaction = connection.transaction().map_err(|_| VaultError::Database)?;
        transaction
            .execute_batch(
                "CREATE TABLE vault_credentials (
                    binding_id TEXT NOT NULL PRIMARY KEY,
                    payload BLOB NOT NULL
                 ) STRICT;
                 PRAGMA application_id = 0x50525631;
                 PRAGMA user_version = 1;",
            )
            .map_err(|_| VaultError::Database)?;
        transaction.commit().map_err(|_| VaultError::Database)?;
        Ok(Self { connection, info })
    }

    /// Open only an existing, nonempty regular file, without SQLITE_OPEN_CREATE.
    pub fn open_existing(path: &Path, password: Zeroizing<Vec<u8>>) -> Result<Self, VaultError> {
        validate_password(&password)?;
        let metadata = fs::symlink_metadata(path).map_err(|_| VaultError::InvalidPath)?;
        if !metadata.file_type().is_file() {
            return Err(VaultError::InvalidPath);
        }
        if metadata.len() == 0 {
            return Err(VaultError::InvalidSchema);
        }
        let (connection, info) = open_keyed(path, password)?;
        validate_schema(&connection)?;
        Ok(Self { connection, info })
    }

    pub fn insert(&mut self, binding_id: &str, payload: &[u8]) -> Result<(), VaultError> {
        validate_binding(binding_id)?;
        if payload.is_empty() || payload.len() > MAX_PAYLOAD_BYTES {
            return Err(VaultError::InvalidPayload);
        }
        let transaction = self
            .connection
            .transaction()
            .map_err(|_| VaultError::Database)?;
        transaction
            .execute(
                "INSERT INTO vault_credentials (binding_id, payload) VALUES (?1, ?2)",
                params![binding_id, payload],
            )
            .map_err(|error| match error {
                rusqlite::Error::SqliteFailure(code, _)
                    if code.code == ffi::ErrorCode::ConstraintViolation =>
                {
                    VaultError::DuplicateBinding
                }
                _ => VaultError::Database,
            })?;
        transaction.commit().map_err(|_| VaultError::Database)
    }

    pub fn read(&self, binding_id: &str) -> Result<Option<Zeroizing<Vec<u8>>>, VaultError> {
        validate_binding(binding_id)?;
        let mut statement = self
            .connection
            .prepare("SELECT payload FROM vault_credentials WHERE binding_id = ?1")
            .map_err(|_| VaultError::Database)?;
        let mut rows = statement
            .query([binding_id])
            .map_err(|_| VaultError::Database)?;
        let Some(row) = rows.next().map_err(|_| VaultError::Database)? else {
            return Ok(None);
        };
        let value = row.get_ref(0).map_err(|_| VaultError::Database)?;
        let bytes = value.as_blob().map_err(|_| VaultError::InvalidPayload)?;
        if bytes.is_empty() || bytes.len() > MAX_PAYLOAD_BYTES {
            return Err(VaultError::InvalidPayload);
        }
        // Bound the returned allocation and zeroize it on caller drop. SQLite
        // also owns a plaintext page cache while this keyed handle is alive.
        Ok(Some(Zeroizing::new(bytes.to_vec())))
    }

    pub fn delete(&mut self, binding_id: &str) -> Result<bool, VaultError> {
        validate_binding(binding_id)?;
        let transaction = self
            .connection
            .transaction()
            .map_err(|_| VaultError::Database)?;
        let count = transaction
            .execute(
                "DELETE FROM vault_credentials WHERE binding_id = ?1",
                [binding_id],
            )
            .map_err(|_| VaultError::Database)?;
        transaction.commit().map_err(|_| VaultError::Database)?;
        Ok(count != 0)
    }

    /// Rekey the encrypted database through the native API, not secret SQL.
    /// On failure, the caller must close and reopen with a known password before
    /// further use. The proof never treats an error as a successful key change.
    pub fn rekey(&mut self, password: Zeroizing<Vec<u8>>) -> Result<(), VaultError> {
        validate_password(&password)?;
        if !self.connection.is_autocommit() {
            return Err(VaultError::Database);
        }
        // SAFETY: this owned connection is live and exclusively borrowed; no
        // statements outlive this call. The bounded nonempty buffer remains
        // alive for the call and SQLCipher copies it into its own codec context.
        let status = unsafe {
            ffi::sqlite3_rekey(
                self.connection.handle(),
                password.as_ptr().cast(),
                password.len() as i32,
            )
        };
        drop(password);
        if status != ffi::SQLITE_OK {
            return Err(VaultError::Database);
        }
        validate_schema(&self.connection)
    }

    pub fn cipher_info(&self) -> &CipherInfo {
        &self.info
    }

    /// Test-only escape hatch, including deliberate WAL/crash/tamper exercises.
    pub fn diagnostics(&self) -> &Connection {
        &self.connection
    }

    /// Mutable test-only handle, for the native encrypted-backup exercise.
    pub fn diagnostics_mut(&mut self) -> &mut Connection {
        &mut self.connection
    }

    /// Release this handle; this cannot erase plaintext already held by callers.
    pub fn close(self) -> Result<(), VaultError> {
        self.connection.close().map_err(|_| VaultError::Database)
    }
}

fn validate_password(password: &[u8]) -> Result<(), VaultError> {
    if password.is_empty() || password.len() > MAX_PASSWORD_BYTES {
        return Err(VaultError::InvalidPassword);
    }
    // SQLCipher accepts raw encryption/HMAC key and salt forms through the same
    // native API. Exclude all BLOB-shaped hex strings so this master-password
    // API always takes the passphrase KDF route, including future raw-key sizes.
    if password.len() >= 5
        && matches!(password[0], b'x' | b'X')
        && password[1] == b'\''
        && password.last() == Some(&b'\'')
        && (password.len() - 3).is_multiple_of(2)
        && password[2..password.len() - 1]
            .iter()
            .all(u8::is_ascii_hexdigit)
    {
        return Err(VaultError::InvalidPassword);
    }
    Ok(())
}

fn validate_binding(binding_id: &str) -> Result<(), VaultError> {
    if binding_id.is_empty()
        || binding_id.len() > MAX_BINDING_BYTES
        || !binding_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
    {
        return Err(VaultError::InvalidBinding);
    }
    Ok(())
}

fn open_keyed(
    path: &Path,
    password: Zeroizing<Vec<u8>>,
) -> Result<(Connection, CipherInfo), VaultError> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| VaultError::Database)?;
    // SAFETY: the handle is owned and live, with no prepared statement or other
    // database use before keying. The bounded buffer remains valid for this call.
    let status = unsafe {
        ffi::sqlite3_key(
            connection.handle(),
            password.as_ptr().cast(),
            password.len() as i32,
        )
    };
    drop(password);
    if status != ffi::SQLITE_OK {
        return Err(VaultError::UnlockFailed);
    }
    let version = required_text_pragma(&connection, "PRAGMA cipher_version")?;
    let provider = required_text_pragma(&connection, "PRAGMA cipher_provider")?;
    let provider_version = required_text_pragma(&connection, "PRAGMA cipher_provider_version")?;
    // SQLCipher returns this pragma as TEXT; unknown pragmas return no rows.
    let cipher_status = connection
        .query_row("PRAGMA cipher_status", [], |row| row.get::<_, String>(0))
        .optional()
        .map_err(|_| VaultError::CipherInactive)?
        .map(|value| value.parse::<i64>().map_err(|_| VaultError::CipherInactive))
        .transpose()?;
    if cipher_status.is_some_and(|status| status != 1) {
        return Err(VaultError::CipherInactive);
    }
    // Setting a key does not authenticate it: force a real encrypted-page read.
    connection
        .query_row("SELECT count(*) FROM sqlite_schema", [], |row| {
            row.get::<_, i64>(0)
        })
        .map_err(|_| VaultError::UnlockFailed)?;
    connection
        .execute_batch(
            "PRAGMA temp_store = MEMORY;
             PRAGMA journal_mode = DELETE;
             PRAGMA synchronous = FULL;
             PRAGMA cipher_memory_security = ON;",
        )
        .map_err(|_| VaultError::Database)?;
    connection
        .busy_timeout(Duration::from_secs(1))
        .map_err(|_| VaultError::Database)?;
    let sqlite_version = connection
        .query_row("SELECT sqlite_version()", [], |row| row.get(0))
        .map_err(|_| VaultError::Database)?;
    Ok((
        connection,
        CipherInfo {
            version,
            provider,
            provider_version,
            sqlite_version,
            cipher_status,
        },
    ))
}

fn required_text_pragma(connection: &Connection, sql: &str) -> Result<String, VaultError> {
    let value: String = connection
        .query_row(sql, [], |row| row.get(0))
        .map_err(|_| VaultError::SqlCipherUnavailable)?;
    if value.is_empty() {
        return Err(VaultError::SqlCipherUnavailable);
    }
    Ok(value)
}

fn validate_schema(connection: &Connection) -> Result<(), VaultError> {
    let app_id: i64 = connection
        .query_row("PRAGMA application_id", [], |row| row.get(0))
        .map_err(|_| VaultError::InvalidSchema)?;
    let schema: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|_| VaultError::InvalidSchema)?;
    if app_id != APPLICATION_ID || schema != 1 {
        return Err(VaultError::InvalidSchema);
    }
    connection
        .prepare("SELECT binding_id, payload FROM vault_credentials LIMIT 0")
        .map_err(|_| VaultError::InvalidSchema)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn master_password_api_rejects_empty_and_raw_key_forms() {
        assert_eq!(validate_password(b""), Err(VaultError::InvalidPassword));
        for hex_length in [64, 96, 160] {
            for prefix in ["x'", "X'"] {
                let raw_key = format!("{prefix}{}'", "a".repeat(hex_length));
                assert_eq!(
                    validate_password(raw_key.as_bytes()),
                    Err(VaultError::InvalidPassword)
                );
            }
        }
        // The native API takes bytes; quotes and NUL do not construct SQL.
        assert_eq!(validate_password(b"synthetic'pass\0word"), Ok(()));
    }

    #[test]
    fn binding_identifiers_remain_small_and_opaque() {
        assert_eq!(validate_binding("binding.synthetic_01:test"), Ok(()));
        assert_eq!(validate_binding(""), Err(VaultError::InvalidBinding));
        assert_eq!(validate_binding("../file"), Err(VaultError::InvalidBinding));
        assert_eq!(
            validate_binding(&"x".repeat(MAX_BINDING_BYTES + 1)),
            Err(VaultError::InvalidBinding)
        );
    }

    #[test]
    fn rejected_inputs_leave_existing_records_and_password_usable() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("synthetic.db");
        let password = || Zeroizing::new(b"synthetic-unit-test-passphrase".to_vec());
        let mut vault = Vault::create(&path, password()).unwrap();
        vault.insert("binding.one", b"synthetic-value").unwrap();
        let invalid_binding = "synthetic identifier with sensitive text";
        let error = vault
            .insert(invalid_binding, b"synthetic-value")
            .unwrap_err();
        assert_eq!(error, VaultError::InvalidBinding);
        assert!(!format!("{error:?} {error}").contains(invalid_binding));
        assert_eq!(
            vault.insert("binding.empty", b""),
            Err(VaultError::InvalidPayload)
        );
        assert_eq!(
            vault.insert("binding.large", &vec![0; MAX_PAYLOAD_BYTES + 1]),
            Err(VaultError::InvalidPayload)
        );
        assert_eq!(
            vault.rekey(Zeroizing::new(Vec::new())),
            Err(VaultError::InvalidPassword)
        );
        assert_eq!(
            vault.rekey(Zeroizing::new(
                format!("x'{}'", "a".repeat(64)).into_bytes()
            )),
            Err(VaultError::InvalidPassword)
        );
        vault.close().unwrap();
        let reopened = Vault::open_existing(&path, password()).unwrap();
        assert_eq!(
            reopened.read("binding.one").unwrap().unwrap().as_slice(),
            b"synthetic-value"
        );
        assert!(reopened.read("binding.empty").unwrap().is_none());
        assert!(reopened.read("binding.large").unwrap().is_none());
    }
}
