use crate::{MAX_PAYLOAD_BYTES, MAX_RECORDS, Manifest, VaultError, validate_binding};
use rusqlite::{Connection, OpenFlags, OptionalExtension, ffi, limits::Limit, params};
use std::{
    fs::File,
    path::{Path, PathBuf},
    time::Duration,
};
use zeroize::Zeroizing;

const APPLICATION_ID: i64 = 0x5052_5632;
const CREDENTIALS_SCHEMA: &str = "CREATE TABLE vault_credentials (binding_id TEXT NOT NULL PRIMARY KEY CHECK(length(binding_id) BETWEEN 1 AND 128), payload BLOB NOT NULL CHECK(length(payload) BETWEEN 1 AND 65536)) STRICT";
const METADATA_SCHEMA: &str = "CREATE TABLE vault_metadata (id INTEGER NOT NULL PRIMARY KEY CHECK(id=1), manifest TEXT NOT NULL CHECK(length(manifest) BETWEEN 1 AND 2048)) STRICT";

pub(crate) struct Database {
    connection: Connection,
    file: File,
    path: PathBuf,
}

impl Database {
    pub fn create(
        path: &Path,
        password: Zeroizing<Vec<u8>>,
        manifest: &Manifest,
    ) -> Result<Self, VaultError> {
        let mut database = Self::keyed(path, password)?;
        let transaction = database
            .connection
            .transaction()
            .map_err(|_| VaultError::Database)?;
        transaction
            .execute_batch(CREDENTIALS_SCHEMA)
            .map_err(|_| VaultError::Database)?;
        transaction
            .execute_batch(METADATA_SCHEMA)
            .map_err(|_| VaultError::Database)?;
        transaction
            .execute_batch("PRAGMA application_id = 0x50525632; PRAGMA user_version = 1;")
            .map_err(|_| VaultError::Database)?;
        transaction
            .execute(
                "INSERT INTO vault_metadata(id, manifest) VALUES(1, ?1)",
                [serde_json::to_string(manifest).map_err(|_| VaultError::InvalidSchema)?],
            )
            .map_err(|_| VaultError::Database)?;
        transaction.commit().map_err(|_| VaultError::Database)?;
        database.validate(manifest)?;
        Ok(database)
    }

    pub fn open(
        path: &Path,
        password: Zeroizing<Vec<u8>>,
        manifest: &Manifest,
    ) -> Result<Self, VaultError> {
        let database = Self::keyed(path, password)?;
        database.validate(manifest)?;
        Ok(database)
    }

    fn keyed(path: &Path, password: Zeroizing<Vec<u8>>) -> Result<Self, VaultError> {
        let file = crate::filesystem::hold_database_file(path)?;
        let connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|_| VaultError::Database)?;
        // SAFETY: exclusively owned live connection, before any statement; the
        // bounded nonempty secret buffer stays alive until SQLCipher copies it.
        let result = unsafe {
            ffi::sqlite3_key(
                connection.handle(),
                password.as_ptr().cast(),
                password.len() as i32,
            )
        };
        drop(password);
        if result != ffi::SQLITE_OK {
            return Err(VaultError::UnlockFailed);
        }
        let version = text_pragma(&connection, "PRAGMA cipher_version")?;
        let provider = text_pragma(&connection, "PRAGMA cipher_provider")?;
        let provider_version = text_pragma(&connection, "PRAGMA cipher_provider_version")?;
        if version.split_whitespace().next() != Some("4.19.0")
            || provider != "openssl"
            || !provider_version.starts_with("OpenSSL 3.6.3 ")
        {
            return Err(VaultError::SqlCipherUnavailable);
        }
        if text_pragma(&connection, "PRAGMA cipher_status")? != "1" {
            return Err(VaultError::CipherInactive);
        }
        connection
            .busy_timeout(Duration::from_secs(1))
            .map_err(|_| VaultError::Database)?;
        connection
            .set_limit(
                Limit::SQLITE_LIMIT_LENGTH,
                (MAX_PAYLOAD_BYTES + 4096) as i32,
            )
            .map_err(|_| VaultError::Database)?;
        connection
            .set_limit(Limit::SQLITE_LIMIT_SQL_LENGTH, 8192)
            .map_err(|_| VaultError::Database)?;
        connection
            .set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)
            .map_err(|_| VaultError::Database)?;
        connection
            .set_limit(Limit::SQLITE_LIMIT_COLUMN, 32)
            .map_err(|_| VaultError::Database)?;
        // Make page-cache erasure and non-persistent temporary storage active
        // before touching the encrypted schema, including on a failed unlock.
        connection
            .execute_batch(
                "PRAGMA cipher_memory_security = ON; PRAGMA temp_store = MEMORY;
            PRAGMA trusted_schema = OFF; PRAGMA foreign_keys = ON;",
            )
            .map_err(|_| VaultError::Database)?;
        connection
            .query_row("SELECT count(*) FROM sqlite_schema", [], |row| {
                row.get::<_, i64>(0)
            })
            .map_err(|_| VaultError::UnlockFailed)?;
        let journal = text_pragma(&connection, "PRAGMA journal_mode = DELETE")?;
        if journal != "delete" {
            return Err(VaultError::Database);
        }
        connection
            .execute_batch("PRAGMA synchronous = FULL; PRAGMA secure_delete = ON;")
            .map_err(|_| VaultError::Database)?;
        // Assert the effective runtime policy, not merely accepted PRAGMA text.
        for (pragma, expected) in [
            ("PRAGMA cipher_page_size", "4096"),
            ("PRAGMA kdf_iter", "256000"),
            ("PRAGMA cipher_use_hmac", "1"),
            ("PRAGMA cipher_hmac_algorithm", "HMAC_SHA512"),
            ("PRAGMA cipher_kdf_algorithm", "PBKDF2_HMAC_SHA512"),
            ("PRAGMA cipher_memory_security", "1"),
        ] {
            if text_pragma(&connection, pragma)? != expected {
                return Err(VaultError::CipherInactive);
            }
        }
        for (pragma, expected) in [
            ("PRAGMA temp_store", 2),
            ("PRAGMA synchronous", 2),
            ("PRAGMA trusted_schema", 0),
            ("PRAGMA secure_delete", 1),
        ] {
            let effective: i64 = connection
                .query_row(pragma, [], |r| r.get(0))
                .map_err(|_| VaultError::CipherInactive)?;
            if effective != expected {
                return Err(VaultError::CipherInactive);
            }
        }
        let compile_policy: i64 = connection.query_row(
            "SELECT sqlite_compileoption_used('OMIT_LOAD_EXTENSION') AND sqlite_compileoption_used('TEMP_STORE=3')",
            [], |r| r.get(0)).map_err(|_| VaultError::CipherInactive)?;
        if compile_policy != 1 {
            return Err(VaultError::CipherInactive);
        }
        crate::filesystem::check_database_identity(path, &file)?;
        Ok(Self {
            connection,
            file,
            path: path.to_owned(),
        })
    }

    pub fn check_identity(&self) -> Result<(), VaultError> {
        crate::filesystem::check_database_identity(&self.path, &self.file)
    }

    fn validate(&self, manifest: &Manifest) -> Result<(), VaultError> {
        let connection = &self.connection;
        let app: i64 = connection
            .query_row("PRAGMA application_id", [], |r| r.get(0))
            .map_err(|_| VaultError::InvalidSchema)?;
        let version: i64 = connection
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|_| VaultError::InvalidSchema)?;
        if app != APPLICATION_ID || version != 1 {
            return Err(VaultError::InvalidSchema);
        }
        for (table, expected) in [
            ("vault_credentials", CREDENTIALS_SCHEMA),
            ("vault_metadata", METADATA_SCHEMA),
        ] {
            let schema: String = connection
                .query_row(
                    "SELECT sql FROM sqlite_schema WHERE type='table' AND name=?1",
                    [table],
                    |r| r.get(0),
                )
                .map_err(|_| VaultError::InvalidSchema)?;
            if schema != expected {
                return Err(VaultError::InvalidSchema);
            }
        }
        let actual: String = connection
            .query_row("SELECT manifest FROM vault_metadata WHERE id=1", [], |r| {
                r.get(0)
            })
            .map_err(|_| VaultError::InvalidSchema)?;
        let authenticated: Manifest =
            serde_json::from_str(&actual).map_err(|_| VaultError::InvalidSchema)?;
        if &authenticated != manifest {
            return Err(VaultError::InvalidSchema);
        }
        let objects: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%'",
                [],
                |r| r.get(0),
            )
            .map_err(|_| VaultError::InvalidSchema)?;
        if objects != 2 {
            return Err(VaultError::InvalidSchema);
        }
        let count: i64 = connection
            .query_row("SELECT count(*) FROM vault_credentials", [], |r| r.get(0))
            .map_err(|_| VaultError::InvalidSchema)?;
        if !(0..=MAX_RECORDS as i64).contains(&count) {
            return Err(VaultError::LimitExceeded);
        }
        let mut rows = connection
            .prepare("PRAGMA cipher_integrity_check")
            .map_err(|_| VaultError::Database)?;
        // SQLCipher returns no rows on successful full-page authentication.
        if rows
            .query([])
            .map_err(|_| VaultError::Database)?
            .next()
            .map_err(|_| VaultError::Database)?
            .is_some()
        {
            return Err(VaultError::UnlockFailed);
        }
        let check: String = connection
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .map_err(|_| VaultError::InvalidSchema)?;
        if check != "ok" {
            return Err(VaultError::InvalidSchema);
        }
        Ok(())
    }

    pub fn insert(&mut self, binding: &str, payload: &[u8]) -> Result<(), VaultError> {
        validate_binding(binding)?;
        if payload.is_empty() || payload.len() > MAX_PAYLOAD_BYTES {
            return Err(VaultError::InvalidPayload);
        }
        let transaction = self
            .connection
            .transaction()
            .map_err(|_| VaultError::Database)?;
        let count: i64 = transaction
            .query_row("SELECT count(*) FROM vault_credentials", [], |r| r.get(0))
            .map_err(|_| VaultError::Database)?;
        if count >= MAX_RECORDS as i64 {
            return Err(VaultError::LimitExceeded);
        }
        transaction
            .execute(
                "INSERT INTO vault_credentials(binding_id, payload) VALUES (?1, ?2)",
                params![binding, payload],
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
    pub fn read(&self, binding: &str) -> Result<Option<Zeroizing<Vec<u8>>>, VaultError> {
        validate_binding(binding)?;
        self.connection
            .query_row(
                "SELECT payload FROM vault_credentials WHERE binding_id=?1",
                [binding],
                |row| {
                    let value = row.get_ref(0)?.as_blob()?;
                    if value.is_empty() || value.len() > MAX_PAYLOAD_BYTES {
                        return Err(rusqlite::Error::InvalidQuery);
                    }
                    Ok(Zeroizing::new(value.to_vec()))
                },
            )
            .optional()
            .map_err(|_| VaultError::Database)
    }
    pub fn delete(&mut self, binding: &str) -> Result<bool, VaultError> {
        validate_binding(binding)?;
        self.connection
            .execute(
                "DELETE FROM vault_credentials WHERE binding_id=?1",
                [binding],
            )
            .map(|count| count != 0)
            .map_err(|_| VaultError::Database)
    }

    pub fn bindings_with_prefix(&self, prefix: &str) -> Result<Vec<String>, VaultError> {
        validate_binding(prefix)?;
        let mut statement = self.connection.prepare(
            "SELECT binding_id FROM vault_credentials WHERE substr(binding_id, 1, length(?1)) = ?1 ORDER BY binding_id",
        ).map_err(|_| VaultError::Database)?;
        let mut rows = statement
            .query([prefix])
            .map_err(|_| VaultError::Database)?;
        let mut bindings = Vec::new();
        while let Some(row) = rows.next().map_err(|_| VaultError::Database)? {
            if bindings.len() >= MAX_RECORDS {
                return Err(VaultError::LimitExceeded);
            }
            let binding = row
                .get_ref(0)
                .map_err(|_| VaultError::Database)?
                .as_str()
                .map_err(|_| VaultError::InvalidSchema)?;
            validate_binding(binding)?;
            bindings.push(binding.to_owned());
        }
        Ok(bindings)
    }
    pub fn copy_into(&self, target: &mut Self) -> Result<(), VaultError> {
        let mut statement = self
            .connection
            .prepare("SELECT binding_id, payload FROM vault_credentials")
            .map_err(|_| VaultError::Database)?;
        let mut rows = statement.query([]).map_err(|_| VaultError::Database)?;
        let transaction = target
            .connection
            .transaction()
            .map_err(|_| VaultError::Database)?;
        let mut count = 0;
        while let Some(row) = rows.next().map_err(|_| VaultError::Database)? {
            count += 1;
            if count > MAX_RECORDS {
                return Err(VaultError::LimitExceeded);
            }
            let binding = row
                .get_ref(0)
                .map_err(|_| VaultError::Database)?
                .as_str()
                .map_err(|_| VaultError::InvalidSchema)?;
            validate_binding(binding)?;
            let payload = row
                .get_ref(1)
                .map_err(|_| VaultError::Database)?
                .as_blob()
                .map_err(|_| VaultError::InvalidSchema)?;
            if payload.is_empty() || payload.len() > MAX_PAYLOAD_BYTES {
                return Err(VaultError::InvalidPayload);
            }
            transaction
                .execute(
                    "INSERT INTO vault_credentials(binding_id,payload) VALUES (?1,?2)",
                    params![binding, payload],
                )
                .map_err(|_| VaultError::Database)?;
        }
        transaction.commit().map_err(|_| VaultError::Database)
    }
}

fn text_pragma(connection: &Connection, sql: &str) -> Result<String, VaultError> {
    connection
        .query_row(sql, [], |r| r.get(0))
        .map_err(|_| VaultError::SqlCipherUnavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ProtectionMode, filesystem::Directory, tests::standalone_manifest};

    #[test]
    fn pinned_sqlcipher_reports_blocked_native_rekey_failure() {
        let root = tempfile::tempdir().unwrap();
        let directory = Directory::open(&root.path().join("vault")).unwrap();
        let name = directory.reserve_database().unwrap();
        let path = directory.database_path(&name).unwrap();
        let old = || Zeroizing::new(b"synthetic old master".to_vec());
        let new = Zeroizing::new(b"synthetic proposed master".to_vec());
        let blocker = Database::create(
            &path,
            old(),
            &standalone_manifest(&path, ProtectionMode::MasterPassword),
        )
        .unwrap();
        let attempted = Database::open(
            &path,
            old(),
            &standalone_manifest(&path, ProtectionMode::MasterPassword),
        )
        .unwrap();
        blocker.connection.execute_batch("BEGIN IMMEDIATE").unwrap();
        // Regress SQLCipher 4.14's false success observed by the isolated spike.
        // Production rotates verified files; it never relies on in-place rekey.
        let result = unsafe {
            ffi::sqlite3_rekey(
                attempted.connection.handle(),
                new.as_ptr().cast(),
                new.len() as i32,
            )
        };
        assert_ne!(result, ffi::SQLITE_OK);
        drop(attempted);
        blocker.connection.execute_batch("ROLLBACK").unwrap();
        drop(blocker);
        assert!(
            Database::open(
                &path,
                old(),
                &standalone_manifest(&path, ProtectionMode::MasterPassword)
            )
            .is_ok()
        );
        assert!(matches!(
            Database::open(
                &path,
                new,
                &standalone_manifest(&path, ProtectionMode::MasterPassword)
            ),
            Err(VaultError::UnlockFailed)
        ));
    }
    #[test]
    fn noncanonical_encrypted_schema_is_rejected_before_payload_queries() {
        let root = tempfile::tempdir().unwrap();
        let directory = Directory::open(&root.path().join("vault")).unwrap();
        let name = directory.reserve_database().unwrap();
        let path = directory.database_path(&name).unwrap();
        let password = || Zeroizing::new(b"synthetic schema test".to_vec());
        let database = Database::create(
            &path,
            password(),
            &standalone_manifest(&path, ProtectionMode::MasterPassword),
        )
        .unwrap();
        database.connection.execute_batch("DROP TABLE vault_credentials; CREATE VIEW vault_credentials AS SELECT 'binding.fake' AS binding_id, x'00' AS payload").unwrap();
        drop(database);
        assert!(matches!(
            Database::open(
                &path,
                password(),
                &standalone_manifest(&path, ProtectionMode::MasterPassword)
            ),
            Err(VaultError::InvalidSchema)
        ));
    }
}
