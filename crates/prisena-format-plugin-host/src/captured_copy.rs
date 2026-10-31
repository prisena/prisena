//! The Host's check of a captured copy's delivered descriptor (ADR-0242).
//!
//! A captured copy reaches its Worker as one Submit-owned right (ADR-0216),
//! like a local file. Unlike a local file it has no name: the Host unlinked it
//! before writing any byte and closed every writable alias before delivery, so
//! nothing can change the copy during its Session. The Worker checks the same
//! facts again when it installs the grant.

use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;

/// Whether `file` is what a captured-copy grant may deliver: a regular file
/// with no name, exactly `size` bytes long, through a descriptor that reads
/// and cannot write. A named file would be a local source posing as a copy.
pub fn captured_copy_descriptor_is_delivery_ready(file: &File, size: u64) -> bool {
    // SAFETY: F_GETFL only reads the status flags of this borrowed descriptor.
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
    flags >= 0
        && flags & libc::O_ACCMODE == libc::O_RDONLY
        && file.metadata().is_ok_and(|metadata| {
            metadata.is_file() && metadata.nlink() == 0 && metadata.len() == size
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_unnamed_read_only_copy_of_the_stated_length_is_ready() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("copy");
        std::fs::write(&path, b"copy").unwrap();
        let named = File::open(&path).unwrap();
        assert!(!captured_copy_descriptor_is_delivery_ready(&named, 4));
        let writable = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(captured_copy_descriptor_is_delivery_ready(&named, 4));
        for size in [0, 3, 5] {
            assert!(!captured_copy_descriptor_is_delivery_ready(&named, size));
        }
        assert!(!captured_copy_descriptor_is_delivery_ready(&writable, 4));
        let directory = File::open(directory.path()).unwrap();
        assert!(!captured_copy_descriptor_is_delivery_ready(&directory, 0));
    }
}
