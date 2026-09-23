use crate::{Manifest, VaultError};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_DATABASE_BYTES: u64 = 512 * 1024 * 1024;
const MANIFEST: &str = "current.json";
const LOCK: &str = "owner.lock";

pub(crate) struct Directory {
    path: PathBuf,
    directory: File,
    _lock: File,
    #[cfg(test)]
    pub(crate) fail_after_manifest_rename: std::cell::Cell<bool>,
    #[cfg(test)]
    pub(crate) fail_cleanup_sync: std::cell::Cell<bool>,
}

impl Directory {
    pub fn open(path: &Path) -> Result<Self, VaultError> {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(path) {
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(_) => return Err(VaultError::Io),
        }
        let metadata = fs::symlink_metadata(path).map_err(|_| VaultError::InvalidPath)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(VaultError::InvalidPath);
        }
        private_metadata(&metadata, false)?;
        let directory = open_file(path, false, false, true)?;
        let path = path.canonicalize().map_err(|_| VaultError::InvalidPath)?;
        let lock_path = path.join(LOCK);
        let lock = match open_file(&lock_path, true, true, false) {
            Ok(lock) => lock,
            Err(VaultError::AlreadyInitialized) => open_file(&lock_path, true, false, false)?,
            Err(error) => return Err(error),
        };
        check_regular(&lock, 0)?;
        lock.try_lock().map_err(|_| VaultError::Busy)?;
        let owner = Self {
            path,
            directory,
            _lock: lock,
            #[cfg(test)]
            fail_after_manifest_rename: std::cell::Cell::new(false),
            #[cfg(test)]
            fail_cleanup_sync: std::cell::Cell::new(false),
        };
        owner.check_identity()?;
        Ok(owner)
    }

    pub fn check_identity(&self) -> Result<(), VaultError> {
        let current = fs::symlink_metadata(&self.path).map_err(|_| VaultError::InvalidPath)?;
        if !current.is_dir() || current.file_type().is_symlink() {
            return Err(VaultError::InvalidPath);
        }
        private_metadata(&current, false)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let held = self.directory.metadata().map_err(|_| VaultError::Io)?;
            if current.dev() != held.dev() || current.ino() != held.ino() {
                return Err(VaultError::InvalidPath);
            }
        }
        let lock = open_file(&self.path.join(LOCK), false, false, false)?;
        check_regular(&lock, 0)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let current = lock.metadata().map_err(|_| VaultError::Io)?;
            let held = self._lock.metadata().map_err(|_| VaultError::Io)?;
            if current.dev() != held.dev() || current.ino() != held.ino() {
                return Err(VaultError::InvalidPath);
            }
        }
        Ok(())
    }

    pub fn read_manifest(&self) -> Result<Option<Manifest>, VaultError> {
        let path = self.path.join(MANIFEST);
        if !exists_no_follow(&path)? {
            // First run may contain only the exclusive owner lock. Incomplete
            // initialization is preserved for diagnosis, never overwritten.
            for entry in fs::read_dir(&self.path).map_err(|_| VaultError::Io)? {
                let entry = entry.map_err(|_| VaultError::Io)?;
                if entry.file_name() != LOCK {
                    return Err(VaultError::InvalidSchema);
                }
            }
            return Ok(None);
        }
        let mut file = open_file(&path, false, false, false)?;
        check_regular(&file, 2048)?;
        let mut bytes = Vec::new();
        Read::by_ref(&mut file)
            .take(2049)
            .read_to_end(&mut bytes)
            .map_err(|_| VaultError::Io)?;
        if bytes.len() > 2048 {
            return Err(VaultError::InvalidSchema);
        }
        let manifest: Manifest =
            serde_json::from_slice(&bytes).map_err(|_| VaultError::InvalidSchema)?;
        if manifest.version != 1 {
            return Err(VaultError::InvalidSchema);
        }
        self.database_path(&manifest.database)?;
        if let Some(previous) = &manifest.previous {
            validate_name(&previous.database)?;
            if previous.database == manifest.database {
                return Err(VaultError::InvalidSchema);
            }
        }
        Ok(Some(manifest))
    }

    pub fn database_path(&self, name: &str) -> Result<PathBuf, VaultError> {
        validate_name(name)?;
        let path = self.path.join(format!("database-{name}.sqlite3"));
        check_regular(&open_file(&path, false, false, false)?, MAX_DATABASE_BYTES)?;
        // A hot rollback journal is recoverable. WAL/SHM are never part of the
        // admitted format. Every preexisting sidecar must also pass no-follow.
        for suffix in ["-journal", "-wal", "-shm"] {
            let sidecar = self.path.join(format!("database-{name}.sqlite3{suffix}"));
            if exists_no_follow(&sidecar)? {
                check_regular(
                    &open_file(&sidecar, false, false, false)?,
                    MAX_DATABASE_BYTES,
                )?;
                if suffix != "-journal" {
                    return Err(VaultError::InvalidPath);
                }
            }
        }
        Ok(path)
    }

    pub fn reserve_database(&self) -> Result<String, VaultError> {
        self.check_identity()?;
        let name = random_name()?;
        let path = self.path.join(format!("database-{name}.sqlite3"));
        let file = open_file(&path, true, true, false)?;
        check_regular(&file, 0)?;
        Ok(name)
    }

    pub fn sync_database(&self, name: &str) -> Result<(), VaultError> {
        let path = self.database_path(name)?;
        open_file(&path, true, false, false)?
            .sync_all()
            .map_err(|_| VaultError::Io)?;
        self.directory.sync_all().map_err(|_| VaultError::Io)
    }

    pub fn verify_manifest(&self, expected: Option<&Manifest>) -> Result<(), VaultError> {
        match expected {
            Some(expected) if self.read_manifest()?.as_ref() == Some(expected) => Ok(()),
            None if !exists_no_follow(&self.path.join(MANIFEST))? => Ok(()),
            _ => Err(VaultError::InvalidPath),
        }
    }

    pub fn publish_manifest(
        &self,
        manifest: &Manifest,
        expected: Option<&Manifest>,
    ) -> Result<(), VaultError> {
        self.check_identity()?;
        self.verify_manifest(expected)?;
        let temporary = self
            .path
            .join(format!("manifest-{}.pending", random_name()?));
        let mut file = open_file(&temporary, true, true, false)?;
        let result = (|| {
            let data = serde_json::to_vec(manifest).map_err(|_| VaultError::InvalidSchema)?;
            file.write_all(&data).map_err(|_| VaultError::Io)?;
            file.sync_all().map_err(|_| VaultError::Io)?;
            let current = self.path.join(MANIFEST);
            if exists_no_follow(&current)? {
                check_regular(&open_file(&current, false, false, false)?, 2048)?;
            }
            self.verify_manifest(expected)?;
            fs::rename(&temporary, current).map_err(|_| VaultError::Io)?;
            #[cfg(test)]
            if self.fail_after_manifest_rename.replace(false) {
                return Err(VaultError::CommitIndeterminate);
            }
            // Once rename succeeds, an fsync failure has an uncertain crash
            // result. Freeze the owner; reopening reads the actual selection.
            self.directory
                .sync_all()
                .map_err(|_| VaultError::CommitIndeterminate)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }

    pub fn pending_cleanup(&self, manifest: &Manifest) -> bool {
        self.retired_files(manifest)
            .map(|files| !files.is_empty())
            .unwrap_or(true)
    }

    fn retired_files(&self, manifest: &Manifest) -> Result<Vec<PathBuf>, VaultError> {
        let current = format!("database-{}.sqlite3", manifest.database);
        let mut result = Vec::new();
        for entry in fs::read_dir(&self.path).map_err(|_| VaultError::Io)? {
            let entry = entry.map_err(|_| VaultError::Io)?;
            let filename = entry.file_name();
            let name = filename.to_str().ok_or(VaultError::InvalidPath)?;
            if name.starts_with("database-")
                && name != current
                && name != format!("{current}-journal")
            {
                // Include leftover journals even if a crash happened after the
                // matching database was archived or removed.
                result.push(entry.path());
            }
        }
        result.sort();
        Ok(result)
    }

    pub fn finish_cleanup(&self, manifest: &Manifest) -> Result<(), VaultError> {
        self.check_identity()?;
        let retired = self.retired_files(manifest)?;
        #[cfg(test)]
        let changed_files = !retired.is_empty();
        for source in retired {
            let filename = source
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or(VaultError::CleanupRequired)?;
            let rest = filename
                .strip_prefix("database-")
                .ok_or(VaultError::CleanupRequired)?;
            let name = rest
                .split_once(".sqlite3")
                .ok_or(VaultError::CleanupRequired)?
                .0;
            validate_name(name).map_err(|_| VaultError::CleanupRequired)?;
            let suffix = rest.strip_prefix(name).ok_or(VaultError::CleanupRequired)?;
            if !matches!(suffix, ".sqlite3" | ".sqlite3-journal") {
                return Err(VaultError::CleanupRequired);
            }
            check_regular(
                &open_file(&source, false, false, false)?,
                MAX_DATABASE_BYTES,
            )
            .map_err(|_| VaultError::CleanupRequired)?;
            // Explicit reset archives its predecessor. Unpublished staging
            // databases from interrupted changes are removed only after the
            // selected current database has been independently authenticated.
            if manifest.archive_unselected
                || manifest
                    .previous
                    .as_ref()
                    .is_some_and(|p| p.database == name && p.archive)
            {
                let destination = self.path.join(format!("archive-{name}{suffix}"));
                if exists_no_follow(&destination)? {
                    return Err(VaultError::CleanupRequired);
                }
                fs::rename(source, destination).map_err(|_| VaultError::CleanupRequired)?;
            } else {
                fs::remove_file(source).map_err(|_| VaultError::CleanupRequired)?;
            }
        }
        #[cfg(test)]
        if changed_files && self.fail_cleanup_sync.replace(false) {
            return Err(VaultError::CleanupRequired);
        }
        self.directory
            .sync_all()
            .map_err(|_| VaultError::CleanupRequired)
    }

    pub fn remove_stage(&self, name: &str) -> Result<(), VaultError> {
        if validate_name(name).is_ok() {
            for suffix in ["", "-journal"] {
                let path = self.path.join(format!("database-{name}.sqlite3{suffix}"));
                // Only remove generated regular files, never follow attacker
                // replacements while cleaning up an unsuccessful initialization.
                if let Ok(file) = open_file(&path, false, false, false)
                    && check_regular(&file, MAX_DATABASE_BYTES).is_ok()
                {
                    fs::remove_file(path).map_err(|_| VaultError::CleanupRequired)?;
                }
            }
        }
        self.directory
            .sync_all()
            .map_err(|_| VaultError::CleanupRequired)
    }
}

fn validate_name(name: &str) -> Result<(), VaultError> {
    if name.len() != 32
        || !name
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(VaultError::InvalidSchema);
    }
    Ok(())
}
fn random_name() -> Result<String, VaultError> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| VaultError::Io)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
fn exists_no_follow(path: &Path) -> Result<bool, VaultError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(VaultError::Io),
    }
}
fn open_file(path: &Path, write: bool, create: bool, directory: bool) -> Result<File, VaultError> {
    let mut options = OpenOptions::new();
    options.read(true).write(write).create_new(create);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(
            libc::O_NOFOLLOW | libc::O_CLOEXEC | if directory { libc::O_DIRECTORY } else { 0 },
        );
    }
    #[cfg(not(unix))]
    {
        let _ = directory;
    }
    options.open(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            VaultError::AlreadyInitialized
        } else {
            VaultError::InvalidPath
        }
    })
}
fn check_regular(file: &File, max_size: u64) -> Result<(), VaultError> {
    let metadata = file.metadata().map_err(|_| VaultError::Io)?;
    if !metadata.is_file() || metadata.len() > max_size {
        return Err(VaultError::InvalidPath);
    }
    private_metadata(&metadata, true)
}
fn private_metadata(metadata: &fs::Metadata, single_link: bool) -> Result<(), VaultError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no preconditions and returns process ownership.
        if metadata.mode() & 0o077 != 0
            || metadata.uid() != unsafe { libc::geteuid() }
            || (single_link && metadata.nlink() != 1)
        {
            return Err(VaultError::InvalidPath);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (metadata, single_link);
    }
    Ok(())
}

/// Hold a no-follow identity anchor alongside SQLite's own descriptor.
pub(crate) fn hold_database_file(path: &Path) -> Result<File, VaultError> {
    let file = open_file(path, false, false, false)?;
    check_regular(&file, MAX_DATABASE_BYTES)?;
    Ok(file)
}

pub(crate) fn check_database_identity(path: &Path, held: &File) -> Result<(), VaultError> {
    let current = hold_database_file(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let original = held.metadata().map_err(|_| VaultError::Io)?;
        let current = current.metadata().map_err(|_| VaultError::Io)?;
        if current.dev() != original.dev() || current.ino() != original.ino() {
            return Err(VaultError::InvalidPath);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (current, held);
    }
    Ok(())
}
