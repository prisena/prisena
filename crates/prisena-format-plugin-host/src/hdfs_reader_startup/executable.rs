//! Reader-only bounded lookup of the selected sibling executable.
//! The caller's actual original startup payment precedes this fixed storage.
//! No caller path, environment search, PathBuf or owned CString enters here.
use super::{ReaderStartupError, Result};
use prisena_format_plugin_contract::WORKER_EXECUTABLE_NAME;
use std::ffi::CStr;

pub(super) const PATH_BYTES: usize = libc::PATH_MAX as usize;
const _: () = assert!(PATH_BYTES == 1024);

// SDK27 mach-o/dyld.h declares this exact C function without a Darwin alias.
// libc0.2.189 deprecates its Rust re-export in favour of another crate, not
// the SDK function. Keep the selected ABI without adding a new dependency.
unsafe extern "C" {
    fn _NSGetExecutablePath(buf: *mut libc::c_char, bufsize: *mut u32) -> libc::c_int;
}

/// The two actual independent buffers cover dyld input, canonical Host, and
/// canonical sibling phases without a hidden application-owned heap copy.
pub(super) struct ReaderExecutable {
    value: [u8; PATH_BYTES],
    scratch: [u8; PATH_BYTES],
}
impl ReaderExecutable {
    pub(super) fn current() -> Result<Self> {
        let mut owner = Self {
            value: [0; PATH_BYTES],
            scratch: [0; PATH_BYTES],
        };
        let mut length = u32::try_from(PATH_BYTES).map_err(|_| ReaderStartupError::Executable)?;
        // SDK27 dyld may return a symbolic/relative path or require more than
        // PATH_MAX. Overlong output is refused, never truncated or grown.
        if unsafe { _NSGetExecutablePath(owner.scratch.as_mut_ptr().cast(), &mut length) } != 0
            || length as usize > PATH_BYTES
        {
            return Err(ReaderStartupError::Executable);
        }
        bounded_cstr(&owner.scratch)?;
        // Use libc's selected realpath$DARWIN_EXTSN binding with caller storage;
        // never the allocating resolved_path=NULL variant or a guessed symbol.
        if unsafe {
            libc::realpath(
                owner.scratch.as_ptr().cast(),
                owner.value.as_mut_ptr().cast(),
            )
        }
        .is_null()
        {
            return Err(ReaderStartupError::Executable);
        }
        let host = bounded_cstr(&owner.value)?.to_bytes();
        let parent = parent_end(host)?;
        sibling(host, &mut owner.scratch)?;
        // Resolve the selected fixed sibling too, then keep it in this exact
        // canonical bundle/development directory. No symlink may retarget the
        // Reader lookup to another directory or admit a caller-selected path.
        if unsafe {
            libc::realpath(
                owner.scratch.as_ptr().cast(),
                owner.value.as_mut_ptr().cast(),
            )
        }
        .is_null()
        {
            return Err(ReaderStartupError::Executable);
        }
        let worker = bounded_cstr(&owner.value)?.to_bytes();
        let selected = bounded_cstr(&owner.scratch)?.to_bytes();
        if parent_end(worker)? != parent || worker[..parent] != selected[..parent] {
            return Err(ReaderStartupError::Executable);
        }
        let mut info = std::mem::MaybeUninit::<libc::stat>::uninit();
        if unsafe { libc::stat(owner.value.as_ptr().cast(), info.as_mut_ptr()) } != 0 {
            return Err(ReaderStartupError::Executable);
        }
        let info = unsafe { info.assume_init() };
        if info.st_mode & libc::S_IFMT != libc::S_IFREG || info.st_mode & 0o111 == 0 {
            return Err(ReaderStartupError::Executable);
        }
        Ok(owner)
    }
    pub(super) fn path(&self) -> &CStr {
        bounded_cstr(&self.value).expect("validated bounded canonical sibling")
    }
}

fn bounded_cstr(bytes: &[u8; PATH_BYTES]) -> Result<&CStr> {
    let end = bytes
        .iter()
        .position(|b| *b == 0)
        .ok_or(ReaderStartupError::Executable)?;
    if end == 0 {
        return Err(ReaderStartupError::Executable);
    }
    CStr::from_bytes_with_nul(&bytes[..=end]).map_err(|_| ReaderStartupError::Executable)
}
fn parent_end(path: &[u8]) -> Result<usize> {
    if path.first() != Some(&b'/') || path.last() == Some(&b'/') {
        return Err(ReaderStartupError::Executable);
    }
    path.iter()
        .rposition(|v| *v == b'/')
        .map(|v| v + 1)
        .ok_or(ReaderStartupError::Executable)
}
fn sibling(host: &[u8], output: &mut [u8; PATH_BYTES]) -> Result<()> {
    let parent = parent_end(host)?;
    let length = parent
        .checked_add(WORKER_EXECUTABLE_NAME.len())
        .filter(|n| *n < PATH_BYTES)
        .ok_or(ReaderStartupError::Executable)?;
    output[..parent].copy_from_slice(&host[..parent]);
    output[parent..length].copy_from_slice(WORKER_EXECUTABLE_NAME.as_bytes());
    output[length] = 0;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_sibling_retains_the_canonical_parent_and_never_truncates_or_accepts_relative_input()
    {
        let mut output = [0; PATH_BYTES];
        sibling(
            b"/Applications/Prisena.app/Contents/MacOS/prisena",
            &mut output,
        )
        .unwrap();
        assert_eq!(
            bounded_cstr(&output).unwrap().to_bytes(),
            b"/Applications/Prisena.app/Contents/MacOS/prisena-default-worker"
        );
        assert_eq!(
            sibling(b"relative/prisena", &mut output),
            Err(ReaderStartupError::Executable)
        );
        let mut long = [b'a'; PATH_BYTES];
        long[0] = b'/';
        long[PATH_BYTES - 2] = b'/';
        assert_eq!(
            sibling(&long, &mut output),
            Err(ReaderStartupError::Executable)
        );
        assert!(bounded_cstr(&[b'a'; PATH_BYTES]).is_err());
        assert!(bounded_cstr(&[0; PATH_BYTES]).is_err());
    }
}
