use std::fmt::{Debug, Formatter};
use std::fs::{File, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use rustix::fs::{Mode, OFlags};

#[cfg(test)]
type OpenHook = Arc<dyn Fn(&Path) + Send + Sync>;

/// Iceberg-local source authority pinned to one directory descriptor.
///
/// The canonical path is presentation/identity evidence only. Every source
/// observation traverses from `descriptor` with `openat(2)` and rejects a
/// symlink in every component, so a renamed directory never turns a later
/// path-string reopen into an outside read.
#[derive(Clone)]
pub(crate) struct IcebergLocalRoot {
    authority_path: PathBuf,
    canonical: PathBuf,
    descriptor: Arc<File>,
    #[cfg(test)]
    after_directory_open: Option<OpenHook>,
}

impl Debug for IcebergLocalRoot {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("IcebergLocalRoot")
            .field("authority_path", &self.authority_path)
            .field("canonical", &self.canonical)
            .finish_non_exhaustive()
    }
}

impl IcebergLocalRoot {
    pub(crate) fn open(path: &Path) -> Result<Self, String> {
        let authority_path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map_err(|error| format!("could not resolve Iceberg authority: {error}"))?
                .join(path)
        };
        let canonical = path
            .canonicalize()
            .map_err(|error| format!("could not canonicalize Iceberg authority: {error}"))?;
        let descriptor = open_absolute_directory_no_follow(&canonical)?;
        if !descriptor
            .metadata()
            .map_err(|error| format!("could not inspect Iceberg authority: {error}"))?
            .is_dir()
        {
            return Err("Iceberg authority is not a directory".to_owned());
        }
        Ok(Self {
            authority_path,
            canonical,
            descriptor: Arc::new(descriptor),
            #[cfg(test)]
            after_directory_open: None,
        })
    }

    pub(crate) fn authorize_file(&self, path: &Path) -> Result<(PathBuf, Metadata), String> {
        let relative = self.relative(path, false)?;
        let file = self.open_relative_file(&relative)?;
        let metadata = file
            .metadata()
            .map_err(|error| format!("could not inspect Iceberg file descriptor: {error}"))?;
        if !metadata.is_file() {
            return Err("Iceberg source location is not a regular file".to_owned());
        }
        Ok((self.canonical.join(relative), metadata))
    }

    pub(crate) fn authorize_nonreading(&self, path: &Path) -> Result<PathBuf, String> {
        let relative = self.relative(path, true)?;
        self.validate_existing_prefix(&relative)?;
        Ok(self.canonical.join(relative))
    }

    pub(crate) fn inventory_path(&self, path: &Path) -> Result<PathBuf, String> {
        self.relative(path, false)
            .map(|relative| self.canonical.join(relative))
    }

    pub(crate) fn metadata(&self, path: &Path) -> Result<Metadata, String> {
        let relative = self.relative(path, false)?;
        let file = self.open_relative_file(&relative)?;
        let metadata = file
            .metadata()
            .map_err(|error| format!("could not inspect Iceberg file descriptor: {error}"))?;
        if !metadata.is_file() {
            return Err("Iceberg source location is not a regular file".to_owned());
        }
        Ok(metadata)
    }

    pub(crate) fn read(&self, path: &Path) -> Result<Vec<u8>, String> {
        let relative = self.relative(path, false)?;
        let mut file = self.open_relative_file(&relative)?;
        let metadata = file
            .metadata()
            .map_err(|error| format!("could not inspect Iceberg file descriptor: {error}"))?;
        if !metadata.is_file() {
            return Err("Iceberg source location is not a regular file".to_owned());
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .map_err(|error| format!("could not read Iceberg file descriptor: {error}"))?;
        Ok(bytes)
    }

    pub(crate) fn read_bounded(
        &self,
        path: &Path,
        limit: u64,
    ) -> Result<Vec<u8>, IcebergLocalReadError> {
        let relative = self
            .relative(path, false)
            .map_err(IcebergLocalReadError::Io)?;
        let file = self
            .open_relative_file(&relative)
            .map_err(IcebergLocalReadError::Io)?;
        let metadata = file
            .metadata()
            .map_err(|error| IcebergLocalReadError::Io(error.to_string()))?;
        if !metadata.is_file() {
            return Err(IcebergLocalReadError::Io(
                "Iceberg source location is not a regular file".to_owned(),
            ));
        }
        if metadata.len() > limit {
            return Err(IcebergLocalReadError::BoundExceeded {
                observed: metadata.len(),
                limit,
            });
        }
        let read_limit = limit.saturating_add(1);
        let mut bytes = Vec::new();
        file.take(read_limit)
            .read_to_end(&mut bytes)
            .map_err(|error| IcebergLocalReadError::Io(error.to_string()))?;
        let observed = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if observed > limit {
            return Err(IcebergLocalReadError::BoundExceeded { observed, limit });
        }
        Ok(bytes)
    }

    #[cfg(test)]
    pub(crate) fn read_range(
        &self,
        path: &Path,
        range: std::ops::Range<u64>,
    ) -> Result<Vec<u8>, String> {
        self.read_range_with_expected_size(path, range, None)
    }

    pub(crate) fn read_range_exact(
        &self,
        path: &Path,
        range: std::ops::Range<u64>,
        expected_size: u64,
    ) -> Result<Vec<u8>, String> {
        self.read_range_with_expected_size(path, range, Some(expected_size))
    }

    fn read_range_with_expected_size(
        &self,
        path: &Path,
        range: std::ops::Range<u64>,
        expected_size: Option<u64>,
    ) -> Result<Vec<u8>, String> {
        if range.start > range.end {
            return Err("Iceberg read range is reversed".to_owned());
        }
        let relative = self.relative(path, false)?;
        let mut file = self.open_relative_file(&relative)?;
        let metadata = file
            .metadata()
            .map_err(|error| format!("could not inspect Iceberg file descriptor: {error}"))?;
        if !metadata.is_file() {
            return Err("Iceberg source location is not a regular file".to_owned());
        }
        if let Some(expected_size) = expected_size
            && expected_size != metadata.len()
        {
            return Err(format!(
                "Iceberg source file changed size from {} to {}",
                expected_size,
                metadata.len()
            ));
        }
        if range.end > metadata.len() {
            return Err("Iceberg read range exceeds the source file".to_owned());
        }
        let length = usize::try_from(range.end - range.start)
            .map_err(|_| "Iceberg read range is too large".to_owned())?;
        file.seek(SeekFrom::Start(range.start))
            .map_err(|error| format!("could not seek Iceberg file descriptor: {error}"))?;
        let mut bytes = vec![0_u8; length];
        file.read_exact(&mut bytes)
            .map_err(|error| format!("could not read Iceberg file descriptor range: {error}"))?;
        Ok(bytes)
    }

    fn relative(&self, path: &Path, allow_root: bool) -> Result<PathBuf, String> {
        if !path.is_absolute() {
            return Err("Iceberg local source path must be absolute".to_owned());
        }
        let relative = path
            .strip_prefix(&self.canonical)
            .or_else(|_| path.strip_prefix(&self.authority_path))
            .map(Path::to_path_buf)
            .or_else(|_| self.alias_relative(path))?;
        if relative.as_os_str().is_empty() {
            return allow_root
                .then(PathBuf::new)
                .ok_or_else(|| "Iceberg source path names the authority directory".to_owned());
        }
        for component in relative.components() {
            if !matches!(component, Component::Normal(_)) {
                return Err("Iceberg source path contains a non-normal component".to_owned());
            }
        }
        Ok(relative)
    }

    /// Resolve a stable filesystem spelling such as macOS `/var` versus
    /// `/private/var` only into a relative identity. The resulting path is
    /// never reopened by its canonical string: all observations still start
    /// from the pinned root descriptor and reject symlink components.
    fn alias_relative(&self, path: &Path) -> Result<PathBuf, String> {
        let mut existing = path;
        let mut missing_suffix = Vec::new();
        let canonical_ancestor = loop {
            match existing.canonicalize() {
                Ok(canonical) => break canonical,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    let name = existing.file_name().ok_or_else(|| {
                        format!(
                            "Iceberg source path {} has no existing authorized ancestor",
                            path.display()
                        )
                    })?;
                    missing_suffix.push(name.to_os_string());
                    existing = existing.parent().ok_or_else(|| {
                        format!(
                            "Iceberg source path {} has no existing authorized ancestor",
                            path.display()
                        )
                    })?;
                }
                Err(error) => {
                    return Err(format!(
                        "could not resolve Iceberg source spelling {}: {error}",
                        path.display()
                    ));
                }
            }
        };
        let mut relative = canonical_ancestor
            .strip_prefix(&self.canonical)
            .map(Path::to_path_buf)
            .map_err(|_| {
                format!(
                    "Iceberg source path {} is outside {}",
                    path.display(),
                    self.canonical.display()
                )
            })?;
        for component in missing_suffix.into_iter().rev() {
            relative.push(component);
        }
        Ok(relative)
    }

    fn open_relative_file(&self, relative: &Path) -> Result<File, String> {
        let components = relative.components().collect::<Vec<_>>();
        if components.is_empty() {
            return Err("Iceberg source path does not name a file".to_owned());
        }
        let mut directory = self
            .descriptor
            .try_clone()
            .map_err(|error| format!("could not clone Iceberg root descriptor: {error}"))?;
        let mut traversed = PathBuf::new();
        for (index, component) in components.iter().enumerate() {
            let Component::Normal(name) = component else {
                return Err("Iceberg descriptor path contains a non-normal component".to_owned());
            };
            let final_component = index + 1 == components.len();
            let flags = if final_component {
                OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC
            } else {
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC
            };
            let opened = File::from(
                rustix::fs::openat(&directory, *name, flags, Mode::empty()).map_err(|error| {
                    format!("could not open Iceberg path without following symlinks: {error}")
                })?,
            );
            if final_component {
                return Ok(opened);
            }
            traversed.push(name);
            directory = opened;
            #[cfg(test)]
            if let Some(hook) = &self.after_directory_open {
                hook(&self.canonical.join(&traversed));
            }
        }
        Err("Iceberg descriptor traversal did not reach a file".to_owned())
    }

    fn validate_existing_prefix(&self, relative: &Path) -> Result<(), String> {
        let components = relative.components().collect::<Vec<_>>();
        let mut directory = self
            .descriptor
            .try_clone()
            .map_err(|error| format!("could not clone Iceberg root descriptor: {error}"))?;
        let mut traversed = PathBuf::new();
        for (index, component) in components.iter().enumerate() {
            let Component::Normal(name) = component else {
                return Err("Iceberg descriptor path contains a non-normal component".to_owned());
            };
            let opened = match rustix::fs::openat(
                &directory,
                *name,
                OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            ) {
                Ok(opened) => File::from(opened),
                Err(error)
                    if std::io::Error::from(error).kind() == std::io::ErrorKind::NotFound =>
                {
                    return Ok(());
                }
                Err(error) => {
                    return Err(format!(
                        "could not authorize Iceberg path without following symlinks: {error}"
                    ));
                }
            };
            let final_component = index + 1 == components.len();
            let metadata = opened
                .metadata()
                .map_err(|error| format!("could not inspect Iceberg path descriptor: {error}"))?;
            if !final_component && !metadata.is_dir() {
                return Err("Iceberg source path has a non-directory ancestor".to_owned());
            }
            if final_component {
                return Ok(());
            }
            traversed.push(name);
            directory = opened;
            #[cfg(test)]
            if let Some(hook) = &self.after_directory_open {
                hook(&self.canonical.join(&traversed));
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn with_open_hook(mut self, hook: OpenHook) -> Self {
        self.after_directory_open = Some(hook);
        self
    }
}

#[derive(Debug)]
pub(crate) enum IcebergLocalReadError {
    Io(String),
    BoundExceeded { observed: u64, limit: u64 },
}

fn open_absolute_directory_no_follow(path: &Path) -> Result<File, String> {
    if !path.is_absolute() {
        return Err("Iceberg authority must be absolute".to_owned());
    }
    let mut directory = File::from(
        rustix::fs::openat(
            rustix::fs::CWD,
            Path::new("/"),
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|error| format!("could not open filesystem root: {error}"))?,
    );
    for component in path.components() {
        match component {
            Component::RootDir => continue,
            Component::Normal(name) => {
                directory = File::from(
                    rustix::fs::openat(
                        &directory,
                        name,
                        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                        Mode::empty(),
                    )
                    .map_err(|error| {
                        format!("could not open Iceberg authority without symlinks: {error}")
                    })?,
                );
            }
            _ => return Err("Iceberg authority contains a non-normal component".to_owned()),
        }
    }
    Ok(directory)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    fn race_source() -> (
        tempfile::TempDir,
        tempfile::TempDir,
        IcebergLocalRoot,
        PathBuf,
        Arc<AtomicBool>,
    ) {
        let root = tempfile::tempdir().unwrap();
        let victim = root.path().join("victim");
        std::fs::create_dir(&victim).unwrap();
        std::fs::write(victim.join("metadata.json"), b"contained").unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("metadata.json"), b"outside!!").unwrap();
        let canonical = root.path().canonicalize().unwrap();
        let swapped = Arc::new(AtomicBool::new(false));
        let hook_root = canonical.clone();
        let hook_outside = outside.path().to_path_buf();
        let hook_swapped = Arc::clone(&swapped);
        let source = IcebergLocalRoot::open(&canonical)
            .unwrap()
            .with_open_hook(Arc::new(move |opened| {
                if opened == hook_root.join("victim") && !hook_swapped.swap(true, Ordering::SeqCst)
                {
                    std::fs::rename(hook_root.join("victim"), hook_root.join("victim-parked"))
                        .unwrap();
                    symlink(&hook_outside, hook_root.join("victim")).unwrap();
                }
            }));
        let path = canonical.join("victim/metadata.json");
        (root, outside, source, path, swapped)
    }

    #[cfg(unix)]
    #[test]
    fn descriptor_reads_pin_the_contained_parent_during_a_symlink_swap() {
        let (_root, _outside, source, path, swapped) = race_source();
        let bytes = source.read_bounded(&path, 64).unwrap();
        assert!(swapped.load(Ordering::SeqCst));
        assert_eq!(bytes, b"contained");
    }

    #[cfg(unix)]
    #[test]
    fn descriptor_metadata_and_range_reads_pin_the_contained_parent_during_a_symlink_swap() {
        let (_root, _outside, source, path, swapped) = race_source();
        assert_eq!(source.metadata(&path).unwrap().len(), 9);
        assert!(swapped.load(Ordering::SeqCst));

        let (_root, _outside, source, path, swapped) = race_source();
        assert_eq!(source.read_range(&path, 1..5).unwrap(), b"onta");
        assert!(swapped.load(Ordering::SeqCst));
    }

    #[cfg(unix)]
    #[test]
    fn path_reopen_control_proves_the_race_fixture_can_escape() {
        let root = tempfile::tempdir().unwrap();
        let victim = root.path().join("victim");
        std::fs::create_dir(&victim).unwrap();
        std::fs::write(victim.join("data"), b"contained").unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("data"), b"outside!!").unwrap();
        let admitted = std::fs::canonicalize(victim.join("data")).unwrap();
        std::fs::rename(&victim, root.path().join("victim-parked")).unwrap();
        symlink(outside.path(), &victim).unwrap();
        assert_eq!(std::fs::read(admitted).unwrap(), b"outside!!");
    }
}
