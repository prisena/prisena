//! Lexical local-reference mapping before descriptor-relative SDK capture.
//! No filesystem canonicalization/open, URL backend or network fallback lives here.
use std::ffi::OsString;
use std::fmt;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

/// Matches the existing Complete metadata string ceiling; native source/SDK
/// path ceilings still apply independently at actual member binding.
pub const MAX_REFERENCE_BYTES: usize = 16 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum ReferenceError<E> {
    Current(E),
    Invalid(&'static str),
    Allocation,
}
impl<E: fmt::Display> fmt::Display for ReferenceError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Current(error) => fmt::Display::fmt(error, f),
            Self::Invalid(reason) => f.write_str(reason),
            Self::Allocation => f.write_str("Cannot allocate prepaid local metadata path"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for ReferenceError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Current(error) => Some(error),
            _ => None,
        }
    }
}

/// One exact requested Vec body, retained until its PathBuf is dropped. The
/// native caller supplies its original CaptureRuntime reservation, not a new
/// ledger. This is only a lexical candidate; SDK descriptor/witness checks own
/// actual authority. Cloning a borrowed path requires the caller's own payment.
pub struct LocalMemberPath<P> {
    path: PathBuf,
    _permit: P,
}
impl<P> LocalMemberPath<P> {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[derive(Clone, Copy)]
struct Decoded<'a> {
    bytes: &'a [u8],
    at: usize,
    percent: bool,
}
fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}
impl Iterator for Decoded<'_> {
    type Item = Result<u8, &'static str>;
    fn next(&mut self) -> Option<Self::Item> {
        let byte = *self.bytes.get(self.at)?;
        self.at += 1;
        if self.percent && byte == b'%' {
            let high = self.bytes.get(self.at).copied().and_then(hex);
            let low = self.bytes.get(self.at + 1).copied().and_then(hex);
            self.at += 2;
            Some(match high.zip(low) {
                Some((high, low)) => {
                    let value = high * 16 + low;
                    if matches!(value, b'/' | b'\\') {
                        Err("Encoded metadata path separator")
                    } else {
                        Ok(value)
                    }
                }
                None => Err("Invalid percent escape in metadata file URL"),
            })
        } else {
            Some(Ok(byte))
        }
    }
}
fn path_bytes<E>(reference: &str) -> Result<Decoded<'_>, ReferenceError<E>> {
    if reference.is_empty() || reference.len() > MAX_REFERENCE_BYTES {
        return Err(ReferenceError::Invalid("Metadata reference byte limit"));
    }
    let bytes = reference.as_bytes();
    let colon = bytes.iter().position(|byte| *byte == b':');
    let scheme = colon.filter(|end| {
        *end > 0
            && bytes[0].is_ascii_alphabetic()
            && bytes[1..*end]
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
    });
    if let Some(end) = scheme {
        if !bytes[..end].eq_ignore_ascii_case(b"file") {
            return Err(ReferenceError::Invalid("Metadata reference is not local"));
        }
        let tail = &bytes[end + 1..];
        let path = if let Some(authority) = tail.strip_prefix(b"//") {
            let end = authority
                .iter()
                .position(|byte| *byte == b'/')
                .ok_or(ReferenceError::Invalid("File URL has no absolute path"))?;
            let host = &authority[..end];
            if !host.is_empty() && !host.eq_ignore_ascii_case(b"localhost") {
                return Err(ReferenceError::Invalid(
                    "Metadata file URL has a foreign authority",
                ));
            }
            &authority[end..]
        } else {
            tail
        };
        if !path.starts_with(b"/") {
            return Err(ReferenceError::Invalid("File URL has no absolute path"));
        }
        if path.iter().any(|byte| matches!(byte, b'?' | b'#')) {
            return Err(ReferenceError::Invalid(
                "Metadata file URL query or fragment",
            ));
        }
        Ok(Decoded {
            bytes: path,
            at: 0,
            percent: true,
        })
    } else {
        if reference.contains("://") {
            return Err(ReferenceError::Invalid("Metadata reference is not local"));
        }
        // Bare paths are filesystem spellings: literal percent/#/? stay literal.
        Ok(Decoded {
            bytes,
            at: 0,
            percent: false,
        })
    }
}

fn checked_relative<E>(
    root: &Path,
    reference: &str,
    checkpoint: &mut impl FnMut() -> Result<(), E>,
) -> Result<(usize, usize), ReferenceError<E>> {
    checkpoint().map_err(ReferenceError::Current)?;
    let root = root.as_os_str().as_encoded_bytes();
    if root.first() != Some(&b'/') || root.contains(&0) {
        return Err(ReferenceError::Invalid(
            "Metadata table root is not absolute",
        ));
    }
    let root = if root.len() > 1 {
        root.strip_suffix(b"/").unwrap_or(root)
    } else {
        root
    };
    let decoded = path_bytes(reference)?;
    let absolute = decoded
        .clone()
        .next()
        .transpose()
        .map_err(ReferenceError::Invalid)?
        == Some(b'/');
    let skip = if absolute {
        if root == b"/" { 1 } else { root.len() + 1 }
    } else {
        0
    };
    let mut length = 0usize;
    let mut component = 0usize;
    let mut dots = true;
    for byte in decoded {
        let byte = byte.map_err(ReferenceError::Invalid)?;
        if length.is_multiple_of(1024) {
            checkpoint().map_err(ReferenceError::Current)?;
        }
        if byte == 0 || byte == b'\\' {
            return Err(ReferenceError::Invalid(
                "Metadata path contains NUL or backslash",
            ));
        }
        if absolute && length < root.len() && root[length] != byte {
            return Err(ReferenceError::Invalid(
                "Metadata reference leaves selected root",
            ));
        }
        if absolute && root != b"/" && length == root.len() && byte != b'/' {
            return Err(ReferenceError::Invalid(
                "Metadata reference is a root-prefix sibling",
            ));
        }
        if byte == b'/' {
            if !(absolute && length == 0) && (component == 0 || (dots && component <= 2)) {
                return Err(ReferenceError::Invalid(
                    "Metadata path has empty or dot component",
                ));
            }
            component = 0;
            dots = true;
        } else {
            component += 1;
            dots &= byte == b'.';
        }
        length += 1;
    }
    if component == 0 || (dots && component <= 2) || length <= skip {
        return Err(ReferenceError::Invalid(
            "Metadata path has no contained member",
        ));
    }
    let relative_len = length - skip;
    checkpoint().map_err(ReferenceError::Current)?;
    Ok((skip, relative_len))
}
/// Pure lexical capability decision from the same checked mapping pass. No
/// path allocation, descriptor/source authority or filesystem I/O is created.
pub(crate) fn local_member_profile(root: &Path, reference: &str) -> bool {
    checked_relative::<std::convert::Infallible>(root, reference, &mut || Ok(())).is_ok()
}

/// Two bounded borrowed passes precede one exact path allocation. Absolute
/// references compare the original root byte-for-byte and at a segment boundary;
/// a prefix sibling, dot traversal, NUL, backslash or repeated separator refuses.
/// URI percent escapes decode exactly once. No data is read by this function.
pub fn local_member_path<E, P>(
    root: &Path,
    reference: &str,
    mut checkpoint: impl FnMut() -> Result<(), E>,
    mut reserve: impl FnMut(usize) -> Result<P, E>,
) -> Result<LocalMemberPath<P>, ReferenceError<E>> {
    let (skip, relative_len) = checked_relative(root, reference, &mut checkpoint)?;
    let permit = reserve(relative_len).map_err(ReferenceError::Current)?;
    // A reservation callback may cancel or wait; recheck immediately before
    // the first output allocation while retaining the same original permit.
    checkpoint().map_err(ReferenceError::Current)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(relative_len)
        .map_err(|_| ReferenceError::Allocation)?;
    if bytes.capacity() != relative_len {
        return Err(ReferenceError::Allocation);
    }
    // Exact immutable bytes were fully checked above. This second pass has no
    // source/user callback or allocation after the one prepayment/Vec reserve.
    for byte in path_bytes(reference)?.skip(skip) {
        bytes.push(byte.map_err(ReferenceError::Invalid)?);
    }
    let path = PathBuf::from(OsString::from_vec(bytes));
    Ok(LocalMemberPath {
        path,
        _permit: permit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;
    fn mapped(root: &str, path: &str) -> Result<PathBuf, ReferenceError<Infallible>> {
        local_member_path(Path::new(root), path, || Ok(()), |_| Ok(())).map(|p| p.path().to_owned())
    }
    #[test]
    fn exact_local_uri_and_literal_paths_keep_distinct_percent_spellings() {
        for path in [
            "metadata/a %2F#?.avro",
            "/table space 列/metadata/a %2F#?.avro",
            "file:///table%20space%20%E5%88%97/metadata/a%20%252F%23%3F.avro",
            "FILE://localhost/table%20space%20%E5%88%97/metadata/a%20%252F%23%3F.avro",
        ] {
            assert_eq!(
                mapped("/table space 列", path).unwrap(),
                Path::new("metadata/a %2F#?.avro")
            );
        }
        assert_eq!(
            mapped("/", "/metadata/a.avro").unwrap(),
            Path::new("metadata/a.avro")
        );
    }
    #[test]
    fn foreign_authority_traversal_and_prefix_siblings_refuse_before_payment() {
        for path in [
            "../escape",
            "metadata/../escape",
            "metadata/./a",
            "metadata//a",
            "/table2/a",
            "/other/a",
            "file:///table/%2E%2E/a",
            "file:///table/a%2Fb",
            "file:///table/a%5Cb",
            "file:///table/a%00b",
            "file://remote/table/a",
            "file://user@localhost/table/a",
            "file:///table/a?x",
            "file:///table/a#x",
            "s3://bucket/a",
            "s3:bucket/a",
            "file:metadata/a",
            "file:///table/%XX",
        ] {
            let mut reservations = 0;
            let result = local_member_path(
                Path::new("/table"),
                path,
                || Ok::<_, Infallible>(()),
                |_| {
                    reservations += 1;
                    Ok(())
                },
            );
            assert!(result.is_err(), "{path}");
            assert_eq!(reservations, 0, "{path}");
        }
    }
    #[test]
    fn reserve_armed_cancellation_refuses_before_output_construction() {
        use std::cell::Cell;
        let stopped = Cell::new(false);
        let reservations = Cell::new(0);
        let result = local_member_path(
            Path::new("/table"),
            "metadata/a.avro",
            || {
                if stopped.get() {
                    Err("original canceled")
                } else {
                    Ok(())
                }
            },
            |_| {
                reservations.set(reservations.get() + 1);
                stopped.set(true);
                Ok(())
            },
        );
        assert!(matches!(
            result,
            Err(ReferenceError::Current("original canceled"))
        ));
        assert_eq!(reservations.get(), 1);
    }
    #[test]
    fn same_original_path_payment_survives_until_path_drop_and_one_less_refuses() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        struct Permit(Arc<AtomicUsize>, usize);
        impl Drop for Permit {
            fn drop(&mut self) {
                self.0.fetch_sub(self.1, Ordering::AcqRel);
            }
        }
        let count = "metadata/a.avro".len();
        let live = Arc::new(AtomicUsize::new(0));
        let path = local_member_path(
            Path::new("/table"),
            "file:///table/metadata/a.avro",
            || Ok::<_, &str>(()),
            |n| {
                assert_eq!(n, count);
                live.fetch_add(n, Ordering::AcqRel);
                Ok(Permit(live.clone(), n))
            },
        )
        .unwrap();
        assert_eq!(live.load(Ordering::Acquire), count);
        assert_eq!(path.path(), Path::new("metadata/a.avro"));
        drop(path);
        assert_eq!(live.load(Ordering::Acquire), 0);
        assert!(matches!(
            local_member_path(
                Path::new("/table"),
                "metadata/a.avro",
                || Ok::<_, &str>(()),
                |n| if n < count {
                    Ok(())
                } else {
                    Err("same original refusal")
                }
            ),
            Err(ReferenceError::Current("same original refusal"))
        ));
    }
}
