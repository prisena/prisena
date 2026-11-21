//! Application-owned credential storage. No shell, UI, OS keychain or secret logging.
//!
//! A lock stops future reads from this owner. It cannot revoke credential copies
//! already handed to running jobs. The fixed default key is PUBLIC and offers no
//! confidentiality against anyone who obtains the database.

mod database;
mod filesystem;
#[cfg(test)]
mod tests;

use database::Database;
use filesystem::Directory;
use serde::{Deserialize, Serialize};
use std::{fmt, path::Path};
use zeroize::Zeroizing;

/// Public by design: skipping the master password gives obfuscation only.
pub const DEFAULT_KEY: &[u8] =
    b"Prisena public default credential key v1 - anyone with the database can decrypt";
pub const MAX_PASSWORD_BYTES: usize = 1024;
pub const MAX_PAYLOAD_BYTES: usize = 64 * 1024;
pub const MAX_RECORDS: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProtectionMode {
    MasterPassword,
    DefaultKey,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum VaultState {
    Uninitialized,
    Locked,
    Unlocked,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultStatus {
    pub mode: Option<ProtectionMode>,
    pub state: VaultState,
    /// A replaced database remains after a failed cleanup or interrupted switch.
    /// Do not claim stronger protection while this flag is true.
    pub cleanup_required: bool,
}

/// Deliberately carries no SQL, filesystem path, credentials or password.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VaultError {
    InvalidPassword,
    InvalidBinding,
    InvalidPayload,
    InvalidPath,
    AlreadyInitialized,
    Uninitialized,
    Locked,
    UnsupportedMode,
    Busy,
    Io,
    SqlCipherUnavailable,
    CipherInactive,
    UnlockFailed,
    InvalidSchema,
    DuplicateBinding,
    Database,
    CleanupRequired,
    CommitIndeterminate,
    LimitExceeded,
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "credential vault: {self:?}")
    }
}
impl std::error::Error for VaultError {}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Manifest {
    version: u32,
    mode: ProtectionMode,
    database: String,
    previous: Option<Previous>,
    archive_unselected: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Previous {
    database: String,
    archive: bool,
}

/// One exclusive process owner. Wrap in a mutex for application-wide sharing.
/// No Debug implementation: the connection contains decrypted page caches.
pub struct VaultOwner {
    directory: Directory,
    manifest: Option<Manifest>,
    database: Option<Database>,
    indeterminate: bool,
    cleanup_uncertain: bool,
}

impl VaultOwner {
    /// Opens/creates only the private vault directory; never initializes over
    /// an existing malformed manifest or an orphaned database.
    pub fn open(directory: &Path) -> Result<Self, VaultError> {
        let directory = Directory::open(directory)?;
        let manifest = directory.read_manifest()?;
        let mut owner = Self {
            directory,
            manifest,
            database: None,
            indeterminate: false,
            cleanup_uncertain: false,
        };
        if owner
            .manifest
            .as_ref()
            .is_some_and(|m| m.mode == ProtectionMode::DefaultKey)
        {
            match owner.unlock_with(Zeroizing::new(DEFAULT_KEY.to_vec())) {
                Ok(()) | Err(VaultError::CleanupRequired) => (),
                Err(error) => return Err(error),
            }
        }
        Ok(owner)
    }

    pub fn status(&self) -> VaultStatus {
        let owner_invalid = self.check_owner().is_err();
        VaultStatus {
            mode: self.manifest.as_ref().map(|m| m.mode),
            state: if self.manifest.is_none() {
                VaultState::Uninitialized
            } else if self.database.is_some() && !self.indeterminate && !owner_invalid {
                VaultState::Unlocked
            } else {
                VaultState::Locked
            },
            cleanup_required: self.indeterminate
                || self.cleanup_uncertain
                || owner_invalid
                || self
                    .manifest
                    .as_ref()
                    .is_some_and(|m| self.directory.pending_cleanup(m)),
        }
    }

    /// None deliberately selects the public default key; UI must confirm risk.
    pub fn initialize(&mut self, password: Option<Zeroizing<Vec<u8>>>) -> Result<(), VaultError> {
        self.check_owner()?;
        if self.manifest.is_some() {
            return Err(VaultError::AlreadyInitialized);
        }
        self.publish(password, false, false)
    }

    pub fn unlock(&mut self, password: Zeroizing<Vec<u8>>) -> Result<(), VaultError> {
        self.check_owner()?;
        let mode = self
            .manifest
            .as_ref()
            .ok_or(VaultError::Uninitialized)?
            .mode;
        if mode != ProtectionMode::MasterPassword {
            return Err(VaultError::UnsupportedMode);
        }
        validate_password(&password)?;
        self.unlock_with(password)
    }

    fn unlock_with(&mut self, password: Zeroizing<Vec<u8>>) -> Result<(), VaultError> {
        let manifest = self.manifest.as_ref().ok_or(VaultError::Uninitialized)?;
        let path = self.directory.database_path(&manifest.database)?;
        let database = Database::open(&path, password, manifest)?;
        self.database = Some(database);
        self.finish_cleanup()
    }

    /// Retry a deferred cleanup only after the current database is unlocked.
    pub fn retry_cleanup(&mut self) -> Result<(), VaultError> {
        self.check_owner()?;
        if self.database.is_none() {
            return Err(VaultError::Locked);
        }
        self.finish_cleanup()
    }

    fn finish_cleanup(&mut self) -> Result<(), VaultError> {
        let manifest = self.manifest.as_ref().ok_or(VaultError::Uninitialized)?;
        match self.directory.finish_cleanup(manifest) {
            Ok(()) => {
                self.cleanup_uncertain = false;
                Ok(())
            }
            Err(_) => {
                self.cleanup_uncertain = true;
                Err(VaultError::CleanupRequired)
            }
        }
    }

    /// Soft lock: existing job-owned secret copies intentionally remain usable.
    pub fn lock(&mut self) -> Result<(), VaultError> {
        self.check_owner()?;
        if self
            .manifest
            .as_ref()
            .ok_or(VaultError::Uninitialized)?
            .mode
            != ProtectionMode::MasterPassword
        {
            return Err(VaultError::UnsupportedMode);
        }
        self.database.take();
        Ok(())
    }

    pub fn change_password(
        &mut self,
        current: Zeroizing<Vec<u8>>,
        new: Zeroizing<Vec<u8>>,
    ) -> Result<(), VaultError> {
        self.verify_master(current)?;
        validate_password(&new)?;
        self.publish(Some(new), true, false)
    }

    pub fn use_default_key(&mut self, current: Zeroizing<Vec<u8>>) -> Result<(), VaultError> {
        self.verify_master(current)?;
        self.publish(None, true, false)
    }

    pub fn enable_master_password(&mut self, new: Zeroizing<Vec<u8>>) -> Result<(), VaultError> {
        self.check_owner()?;
        if self
            .manifest
            .as_ref()
            .ok_or(VaultError::Uninitialized)?
            .mode
            != ProtectionMode::DefaultKey
        {
            return Err(VaultError::UnsupportedMode);
        }
        validate_password(&new)?;
        self.publish(Some(new), true, false)
    }

    /// Explicit destructive reset: archives the old encrypted database and
    /// publishes an empty vault. Caller must confirm that all secrets need reentry.
    pub fn reset(&mut self, password: Option<Zeroizing<Vec<u8>>>) -> Result<(), VaultError> {
        self.check_owner()?;
        if self.manifest.is_none() {
            return Err(VaultError::Uninitialized);
        }
        // A forgotten password cannot authenticate old cleanup instructions.
        // Reset preserves every unselected old database instead of deleting it.
        self.publish(password, false, true)
    }

    fn verify_master(&mut self, password: Zeroizing<Vec<u8>>) -> Result<(), VaultError> {
        self.check_owner()?;
        if self
            .manifest
            .as_ref()
            .ok_or(VaultError::Uninitialized)?
            .mode
            != ProtectionMode::MasterPassword
        {
            return Err(VaultError::UnsupportedMode);
        }
        validate_password(&password)?;
        // Authenticate the supplied password even when already unlocked.
        self.unlock_with(password)
    }

    fn publish(
        &mut self,
        password: Option<Zeroizing<Vec<u8>>>,
        copy: bool,
        archive: bool,
    ) -> Result<(), VaultError> {
        self.check_owner()?;
        let (mode, password) = match password {
            Some(password) => {
                validate_password(&password)?;
                (ProtectionMode::MasterPassword, password)
            }
            None => (
                ProtectionMode::DefaultKey,
                Zeroizing::new(DEFAULT_KEY.to_vec()),
            ),
        };
        if copy && self.database.is_none() {
            return Err(VaultError::Locked);
        }
        if copy {
            self.finish_cleanup()?;
        }
        let name = self.directory.reserve_database()?;
        let path = self.directory.database_path(&name)?;
        let manifest = Manifest {
            version: 1,
            mode,
            database: name.clone(),
            previous: self.manifest.as_ref().map(|old| Previous {
                database: old.database.clone(),
                archive,
            }),
            archive_unselected: archive,
        };
        let stage = (|| {
            let mut database = Database::create(&path, password.clone(), &manifest)?;
            if copy {
                self.database
                    .as_ref()
                    .ok_or(VaultError::Locked)?
                    .copy_into(&mut database)?;
            }
            drop(database);
            self.directory.sync_database(&name)?;
            // Reopening independently verifies the actual on-disk key and mode.
            Database::open(&path, password, &manifest)
        })();
        let database = match stage {
            Ok(database) => database,
            Err(error) => {
                if self.directory.remove_stage(&name).is_err() {
                    self.cleanup_uncertain = true;
                }
                return Err(error);
            }
        };
        if let Err(error) = self
            .directory
            .publish_manifest(&manifest, self.manifest.as_ref())
        {
            drop(database);
            if error == VaultError::CommitIndeterminate {
                self.indeterminate = true;
                self.database.take();
            } else {
                if self.directory.remove_stage(&manifest.database).is_err() {
                    self.cleanup_uncertain = true;
                }
            }
            return Err(error);
        }
        self.database = Some(database); // releases the old connection before cleanup
        self.manifest = Some(manifest.clone());
        self.finish_cleanup()
    }

    pub fn insert(&mut self, binding: &str, payload: &[u8]) -> Result<(), VaultError> {
        self.check_owner()?;
        self.database
            .as_mut()
            .ok_or(VaultError::Locked)?
            .insert(binding, payload)
    }
    pub fn read(&self, binding: &str) -> Result<Option<Zeroizing<Vec<u8>>>, VaultError> {
        self.check_owner()?;
        self.database
            .as_ref()
            .ok_or(VaultError::Locked)?
            .read(binding)
    }
    pub fn delete(&mut self, binding: &str) -> Result<bool, VaultError> {
        self.check_owner()?;
        self.database
            .as_mut()
            .ok_or(VaultError::Locked)?
            .delete(binding)
    }

    /// Native-only enumeration for a Settings-owned Binding namespace.
    pub fn bindings_with_prefix(&self, prefix: &str) -> Result<Vec<String>, VaultError> {
        self.check_owner()?;
        self.database
            .as_ref()
            .ok_or(VaultError::Locked)?
            .bindings_with_prefix(prefix)
    }
    fn check_owner(&self) -> Result<(), VaultError> {
        if self.indeterminate {
            return Err(VaultError::CommitIndeterminate);
        }
        self.directory.check_identity()?;
        self.directory.verify_manifest(self.manifest.as_ref())?;
        if self.manifest.is_none() && self.directory.read_manifest()?.is_some() {
            return Err(VaultError::InvalidPath);
        }
        if let Some(database) = &self.database {
            database.check_identity()?;
        }
        if let Some(manifest) = &self.manifest {
            self.directory.database_path(&manifest.database)?;
        }
        Ok(())
    }
}

fn validate_password(password: &[u8]) -> Result<(), VaultError> {
    if password.is_empty() || password.len() > MAX_PASSWORD_BYTES || password == DEFAULT_KEY {
        return Err(VaultError::InvalidPassword);
    }
    // The SQLCipher API also accepts raw-key SQL BLOB syntax. Keep master
    // passwords on the KDF path, including any future raw key lengths.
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

fn validate_binding(binding: &str) -> Result<(), VaultError> {
    if binding.is_empty()
        || binding.len() > 128
        || !binding
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
    {
        return Err(VaultError::InvalidBinding);
    }
    Ok(())
}
