//! Raw syscall observation used only by controlled, serialized unit fixtures.
//! Keeping this boundary outside hdfs_account preserves its unsafe-code ban.
#[cfg(not(feature = "storage-browser-measurements"))]
pub(crate) fn raw_fd_is_closed(fd: std::os::fd::RawFd) -> bool {
    // No Rust FD owner is fabricated for the already closed raw descriptor.
    let result = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    result == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EBADF)
}
