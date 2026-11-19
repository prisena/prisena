use prisena_format_plugin_contract::DeveloperDetailV1;
use std::error::Error;

/// Whether an error mapper may own a new developer message. Paid source
/// paths keep their existing static or already paid failure storage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeveloperDetailStorage {
    StaticOnly,
    Owned,
}

#[cfg(not(feature = "developer-detail"))]
pub(crate) fn format_unclassified(_: &dyn Error) -> Option<DeveloperDetailV1> {
    None
}

#[cfg(not(feature = "developer-detail"))]
pub(crate) fn format_message(_: std::fmt::Arguments<'_>) -> Option<DeveloperDetailV1> {
    None
}

#[cfg(feature = "developer-detail")]
mod enabled {
    use super::*;
    use prisena_format_plugin_contract::MAX_DEVELOPER_DETAIL_BYTES;
    use std::fmt::{self, Write as _};
    use std::panic::{AssertUnwindSafe, catch_unwind};

    const MAX_CAUSES: usize = 16;

    struct CauseBuffer {
        bytes: [u8; MAX_DEVELOPER_DETAIL_BYTES],
        len: usize,
        truncated: bool,
    }

    impl CauseBuffer {
        fn new() -> Self {
            Self {
                bytes: [0; MAX_DEVELOPER_DETAIL_BYTES],
                len: 0,
                truncated: false,
            }
        }

        fn append(&mut self, bytes: &[u8]) -> fmt::Result {
            if bytes.len() > self.bytes.len() - self.len {
                self.truncated = true;
                return Err(fmt::Error);
            }
            self.bytes[self.len..self.len + bytes.len()].copy_from_slice(bytes);
            self.len += bytes.len();
            Ok(())
        }

        fn into_detail(self) -> Option<DeveloperDetailV1> {
            if self.len == 0 {
                return None;
            }
            Some(DeveloperDetailV1 {
                message: std::str::from_utf8(&self.bytes[..self.len])
                    .ok()?
                    .to_owned(),
                truncated: self.truncated,
                unclassified: true,
            })
        }
    }

    impl fmt::Write for CauseBuffer {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            for ch in text.chars() {
                if ch.is_control() {
                    let mut escaped = [0; 12];
                    let mut len = 0;
                    for byte in ch.escape_default() {
                        escaped[len] = byte as u8;
                        len += 1;
                    }
                    self.append(&escaped[..len])?;
                } else {
                    self.append(ch.encode_utf8(&mut [0; 4]).as_bytes())?;
                }
            }
            Ok(())
        }
    }

    pub(crate) fn format_unclassified(cause: &dyn Error) -> Option<DeveloperDetailV1> {
        // Diagnostic formatting is optional. A broken Display implementation
        // cannot replace the operation's original refusal.
        catch_unwind(AssertUnwindSafe(|| render(cause)))
            .ok()
            .flatten()
    }

    pub(crate) fn format_message(message: fmt::Arguments<'_>) -> Option<DeveloperDetailV1> {
        catch_unwind(AssertUnwindSafe(|| {
            let mut buffer = CauseBuffer::new();
            if buffer.write_fmt(message).is_err() && !buffer.truncated {
                return None;
            }
            buffer.into_detail()
        }))
        .ok()
        .flatten()
    }

    fn render(mut cause: &dyn Error) -> Option<DeveloperDetailV1> {
        let mut buffer = CauseBuffer::new();
        for depth in 0..MAX_CAUSES {
            let separator = if depth == 0 { "" } else { ". Caused by " };
            if write!(buffer, "{separator}{cause}").is_err() {
                if !buffer.truncated {
                    return None;
                }
                break;
            }
            let Some(next) = cause.source() else { break };
            if depth + 1 == MAX_CAUSES {
                buffer.truncated = true;
                break;
            }
            cause = next;
        }
        buffer.into_detail()
    }
}

#[cfg(feature = "developer-detail")]
pub(crate) use enabled::{format_message, format_unclassified};

#[cfg(test)]
pub(crate) mod tests {
    #[cfg(feature = "developer-detail")]
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static COUNT: Cell<Option<usize>> = const { Cell::new(None) };
    }

    struct TestAllocator;

    #[global_allocator]
    static ALLOCATOR: TestAllocator = TestAllocator;

    unsafe impl GlobalAlloc for TestAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let result = unsafe { System.alloc(layout) };
            if !result.is_null() {
                let _ = COUNT.try_with(|count| count.set(count.get().map(|value| value + 1)));
            }
            result
        }

        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            unsafe { System.dealloc(pointer, layout) };
        }
    }

    // The counter is thread-local and clears on unwind. Other tests retain
    // System allocation behavior.
    pub(crate) fn count_allocations<T>(work: impl FnOnce() -> T) -> (T, usize) {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                COUNT.set(None);
            }
        }
        assert_eq!(COUNT.replace(Some(0)), None);
        let reset = Reset;
        let result = work();
        let allocations = COUNT.get().unwrap();
        drop(reset);
        (result, allocations)
    }

    #[cfg(feature = "developer-detail")]
    #[test]
    fn causes_escape_controls_and_truncate_at_utf8_or_escape_boundaries() {
        let cause = std::io::Error::other("a\n\t\u{1b}界");
        let detail = format_unclassified(&cause).unwrap();
        assert_eq!(detail.message, "a\\n\\t\\u{1b}界");
        assert!(!detail.truncated);
        assert!(detail.unclassified && detail.is_valid());

        for (text, length) in [
            ("界".repeat(683), 2046),
            (format!("{}\n", "x".repeat(2047)), 2047),
        ] {
            let detail = format_unclassified(&std::io::Error::other(text)).unwrap();
            assert_eq!(detail.message.len(), length);
            assert!(detail.truncated && detail.is_valid());
        }
    }

    #[cfg(feature = "developer-detail")]
    #[test]
    fn borrowed_engine_message_allocates_only_the_bounded_result() {
        let message = "界".repeat(250_000);
        let (detail, allocations) = count_allocations(|| format_message(format_args!("{message}")));
        let detail = detail.unwrap();
        assert_eq!(allocations, 1);
        assert_eq!(detail.message.len(), 2046);
        assert!(detail.truncated && detail.is_valid());
    }

    #[cfg(feature = "developer-detail")]
    #[test]
    fn cause_traversal_stops_even_when_a_source_cycles() {
        #[derive(Debug)]
        struct Cyclic;
        impl std::fmt::Display for Cyclic {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("cycle")
            }
        }
        impl Error for Cyclic {
            fn source(&self) -> Option<&(dyn Error + 'static)> {
                Some(self)
            }
        }
        let detail = format_unclassified(&Cyclic).unwrap();
        assert_eq!(detail.message.matches("cycle").count(), 16);
        assert!(detail.truncated && detail.is_valid());
    }
}
