use std::fs::File;
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, FileType, Mode, OFlags, RenameFlags};

use crate::{FormatOperationAuthority, SelectedHostError, SelectedHostErrorCode};

const MAX_CLEANUP_ENTRIES: usize = 200_000;
const MAX_CLEANUP_DEPTH: usize = 64;

/// Host-owned staging directory for one Selected Worker Generation attempt.
/// The worker receives only a cloned directory descriptor. Publication is one
/// descriptor-relative no-replace rename; cleanup walks the retained descriptor
/// and never reopens a mutable staging path.
pub struct FormatOutputTransaction {
    parent: File,
    staging: File,
    staging_identity: rustix::fs::Stat,
    staging_path: PathBuf,
    staging_name: String,
    final_name: String,
    terminal: bool,
}

impl FormatOutputTransaction {
    pub fn create(
        parent: &Path,
        final_name: &str,
        attempt_id: &str,
    ) -> Result<Self, SelectedHostError> {
        if !single_component(final_name) || !super::valid_id(attempt_id) {
            return Err(error(SelectedHostErrorCode::InvalidIdentity, "output"));
        }
        let parent_path = std::fs::canonicalize(parent)
            .map_err(|_| error(SelectedHostErrorCode::InvalidAuthority, "output-parent"))?;
        let parent = File::from(
            rustix::fs::open(
                &parent_path,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|_| error(SelectedHostErrorCode::InvalidAuthority, "output-parent"))?,
        );
        let staging_name = format!(".prisena-{attempt_id}.staging");
        rustix::fs::mkdirat(&parent, staging_name.as_str(), Mode::from_raw_mode(0o700))
            .map_err(|_| error(SelectedHostErrorCode::InvalidAuthority, "output-staging"))?;
        let staging = match rustix::fs::openat(
            &parent,
            staging_name.as_str(),
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(staging) => File::from(staging),
            Err(_) => {
                let _ = rustix::fs::unlinkat(&parent, staging_name.as_str(), AtFlags::REMOVEDIR);
                return Err(error(
                    SelectedHostErrorCode::InvalidAuthority,
                    "output-staging",
                ));
            }
        };
        let staging_identity = match rustix::fs::fstat(&staging) {
            Ok(identity) => identity,
            Err(_) => {
                let _ = rustix::fs::unlinkat(&parent, staging_name.as_str(), AtFlags::REMOVEDIR);
                return Err(error(
                    SelectedHostErrorCode::InvalidAuthority,
                    "output-staging",
                ));
            }
        };
        if FileType::from_raw_mode(staging_identity.st_mode) != FileType::Directory {
            let _ = rustix::fs::unlinkat(&parent, staging_name.as_str(), AtFlags::REMOVEDIR);
            return Err(error(
                SelectedHostErrorCode::InvalidAuthority,
                "output-staging",
            ));
        }
        Ok(Self {
            parent,
            staging,
            staging_identity,
            staging_path: parent_path.join(&staging_name),
            staging_name,
            final_name: final_name.into(),
            terminal: false,
        })
    }

    pub fn authority(&self) -> Result<FormatOperationAuthority, SelectedHostError> {
        FormatOperationAuthority::default().with_output(
            self.staging
                .try_clone()
                .map_err(|_| error(SelectedHostErrorCode::InvalidAuthority, "output-staging"))?,
        )
    }

    pub fn staging_path(&self) -> &Path {
        &self.staging_path
    }

    pub fn publish(mut self) -> Result<(), SelectedHostError> {
        self.validate()?;
        rustix::fs::renameat_with(
            &self.parent,
            self.staging_name.as_str(),
            &self.parent,
            self.final_name.as_str(),
            RenameFlags::NOREPLACE,
        )
        .map_err(|cause| {
            error(
                if cause == rustix::io::Errno::EXIST {
                    SelectedHostErrorCode::OutputConflict
                } else {
                    SelectedHostErrorCode::WorkerFailure
                },
                "output-publication",
            )
        })?;
        self.terminal = true;
        Ok(())
    }

    pub fn cancel(mut self) -> Result<(), SelectedHostError> {
        self.cleanup()?;
        self.terminal = true;
        Ok(())
    }

    fn validate(&self) -> Result<(), SelectedHostError> {
        let current = rustix::fs::statat(
            &self.parent,
            self.staging_name.as_str(),
            AtFlags::SYMLINK_NOFOLLOW,
        )
        .map_err(|_| error(SelectedHostErrorCode::InvalidAuthority, "output-staging"))?;
        if same_directory(&self.staging_identity, &current) {
            Ok(())
        } else {
            Err(error(
                SelectedHostErrorCode::InvalidAuthority,
                "output-staging",
            ))
        }
    }

    fn cleanup(&self) -> Result<(), SelectedHostError> {
        self.validate()?;
        let mut remaining = MAX_CLEANUP_ENTRIES;
        clean_directory_contents(&self.staging, 0, &mut remaining)?;
        remove_matching_empty_directory(
            &self.parent,
            self.staging_name.as_str(),
            &self.staging_identity,
        )
    }
}

impl Drop for FormatOutputTransaction {
    fn drop(&mut self) {
        if !self.terminal {
            let _ = self.cleanup();
        }
    }
}

fn clean_directory_contents(
    directory: &File,
    depth: usize,
    remaining: &mut usize,
) -> Result<(), SelectedHostError> {
    if depth > MAX_CLEANUP_DEPTH {
        return Err(error(
            SelectedHostErrorCode::CapacityExceeded,
            "output-cleanup",
        ));
    }
    let mut entries = rustix::fs::Dir::read_from(directory)
        .map_err(|_| error(SelectedHostErrorCode::WorkerFailure, "output-cleanup"))?;
    while let Some(entry) = entries.read() {
        let entry =
            entry.map_err(|_| error(SelectedHostErrorCode::WorkerFailure, "output-cleanup"))?;
        let name = entry.file_name();
        if name.to_bytes() == b"." || name.to_bytes() == b".." {
            continue;
        }
        *remaining = remaining
            .checked_sub(1)
            .ok_or_else(|| error(SelectedHostErrorCode::CapacityExceeded, "output-cleanup"))?;
        let observed = rustix::fs::statat(directory, name, AtFlags::SYMLINK_NOFOLLOW)
            .map_err(|_| error(SelectedHostErrorCode::WorkerFailure, "output-cleanup"))?;
        if FileType::from_raw_mode(observed.st_mode) == FileType::Directory {
            let child = File::from(
                rustix::fs::openat(
                    directory,
                    name,
                    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(|_| error(SelectedHostErrorCode::WorkerFailure, "output-cleanup"))?,
            );
            let held = rustix::fs::fstat(&child)
                .map_err(|_| error(SelectedHostErrorCode::WorkerFailure, "output-cleanup"))?;
            if !same_directory(&observed, &held) {
                return Err(error(
                    SelectedHostErrorCode::InvalidAuthority,
                    "output-cleanup",
                ));
            }
            clean_directory_contents(&child, depth + 1, remaining)?;
            remove_matching_empty_directory(directory, name, &held)?;
        } else {
            rustix::fs::unlinkat(directory, name, AtFlags::empty())
                .map_err(|_| error(SelectedHostErrorCode::WorkerFailure, "output-cleanup"))?;
        }
    }
    Ok(())
}

fn remove_matching_empty_directory(
    parent: &File,
    name: impl rustix::path::Arg + Copy,
    expected: &rustix::fs::Stat,
) -> Result<(), SelectedHostError> {
    let current = rustix::fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)
        .map_err(|_| error(SelectedHostErrorCode::InvalidAuthority, "output-cleanup"))?;
    if !same_directory(expected, &current) {
        return Err(error(
            SelectedHostErrorCode::InvalidAuthority,
            "output-cleanup",
        ));
    }
    rustix::fs::unlinkat(parent, name, AtFlags::REMOVEDIR)
        .map_err(|_| error(SelectedHostErrorCode::WorkerFailure, "output-cleanup"))
}

fn same_directory(expected: &rustix::fs::Stat, actual: &rustix::fs::Stat) -> bool {
    expected.st_dev == actual.st_dev
        && expected.st_ino == actual.st_ino
        && FileType::from_raw_mode(actual.st_mode) == FileType::Directory
}

fn single_component(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && Path::new(value)
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
        && Path::new(value).components().count() == 1
}

fn error(code: SelectedHostErrorCode, subject: &str) -> SelectedHostError {
    SelectedHostError::new(code, subject)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_is_no_replace_and_unpublished_staging_is_cleaned() {
        let parent = tempfile::tempdir().unwrap();
        std::fs::create_dir(parent.path().join("existing")).unwrap();
        let transaction =
            FormatOutputTransaction::create(parent.path(), "existing", "generation-1").unwrap();
        std::fs::write(transaction.staging_path().join("part.bin"), b"new").unwrap();
        assert_eq!(
            transaction.publish().unwrap_err().code,
            SelectedHostErrorCode::OutputConflict
        );
        assert!(!parent.path().join(".prisena-generation-1.staging").exists());
        assert!(parent.path().join("existing").is_dir());

        let transaction =
            FormatOutputTransaction::create(parent.path(), "published", "generation-2").unwrap();
        std::fs::write(transaction.staging_path().join("part.bin"), b"new").unwrap();
        transaction.publish().unwrap();
        assert_eq!(
            std::fs::read(parent.path().join("published/part.bin")).unwrap(),
            b"new"
        );
    }

    #[test]
    fn cleanup_never_follows_a_replaced_staging_name() {
        let parent = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("sentinel"), b"outside").unwrap();
        let transaction =
            FormatOutputTransaction::create(parent.path(), "published", "generation-swap").unwrap();
        let original = parent.path().join("retained-original");
        std::fs::rename(transaction.staging_path(), &original).unwrap();
        std::os::unix::fs::symlink(outside.path(), transaction.staging_path()).unwrap();
        drop(transaction);
        assert_eq!(
            std::fs::read(outside.path().join("sentinel")).unwrap(),
            b"outside"
        );
        assert!(original.is_dir());
    }
}
