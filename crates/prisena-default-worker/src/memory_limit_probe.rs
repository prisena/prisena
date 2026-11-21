//! Bounded input for the real supervised-Worker memory ceiling acceptance.

use std::ptr::NonNull;
use std::time::Duration;

use prisena_format_worker_runtime::{AdapterFailure, JobExecutionContext};
use prisena_worker_diagnostics::worker_memory::allocator;

const CHUNK: usize = 4 * 1024 * 1024;
// The fixture can exceed the footprint trigger plus the overshoot margin.
// Its growth remains finite if the watchdog is unavailable.
const CHUNKS: usize = 64;

pub(crate) const RUST_DIRECTIVE: &str = "/* prisena-test:memory-rust */";
pub(crate) const FALLIBLE_DIRECTIVE: &str = "/* prisena-test:memory-fallible */";
pub(crate) const NATIVE_DIRECTIVE: &str = "/* prisena-test:memory-native */";

pub(crate) fn pressure(sql: &str, context: &JobExecutionContext) -> Result<(), AdapterFailure> {
    if !allocator::active() {
        return Ok(());
    }
    let sql = sql.trim_start();
    let rust = sql.starts_with(RUST_DIRECTIVE);
    let fallible = sql.starts_with(FALLIBLE_DIRECTIVE);
    let native = sql.starts_with(NATIVE_DIRECTIVE);
    if !(rust || fallible || native) {
        return Ok(());
    }
    context.report_progress("memory-pressure", 0, None);
    // Let the Host acknowledge this Job before its controlled pressure.
    std::thread::sleep(Duration::from_millis(50));

    if native {
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        let page = usize::try_from(page)
            .ok()
            .filter(|value| *value != 0)
            .ok_or_else(|| AdapterFailure::new("queryInjectedFailure", "query"))?;
        let mut chunks = Vec::with_capacity(CHUNKS);
        for _ in 0..CHUNKS {
            context.check_cancelled()?;
            let Some(ptr) = NonNull::new(unsafe { libc::malloc(CHUNK) }.cast::<u8>()) else {
                break;
            };
            chunks.push(NativeChunk(ptr));
            for offset in (0..CHUNK).step_by(page) {
                unsafe { ptr.as_ptr().add(offset).write_volatile(1) };
            }
            std::thread::sleep(Duration::from_micros(250));
        }
        // Keep the committed pages briefly if the sampler has not seen them.
        std::thread::sleep(Duration::from_millis(50));
        std::hint::black_box(&chunks);
    } else {
        let mut chunks = Vec::<Vec<u8>>::with_capacity(CHUNKS);
        for _ in 0..CHUNKS {
            context.check_cancelled()?;
            // Reserve without committing pages so these refusals exercise
            // the Rust request counter without relying on a footprint stop.
            if fallible {
                let mut chunk = Vec::new();
                if chunk.try_reserve_exact(CHUNK).is_err() {
                    break;
                }
                chunks.push(chunk);
            } else {
                chunks.push(Vec::with_capacity(CHUNK));
            }
        }
        std::hint::black_box(&chunks);
    }
    // The fallible path may continue the SQL. The latched refusal still
    // fences the epoch and prevents its result from being published.
    Ok(())
}

struct NativeChunk(NonNull<u8>);

impl Drop for NativeChunk {
    fn drop(&mut self) {
        unsafe { libc::free(self.0.as_ptr().cast()) };
    }
}
