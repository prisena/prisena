//! Bounded input for the real supervised-Worker memory ceiling acceptance.

use std::ptr::NonNull;
use std::time::Duration;

use prisena_format_plugin_contract::worker_memory::WorkerMemoryCeilingV1;
use prisena_format_worker_runtime::{AdapterFailure, JobExecutionContext};
use prisena_worker_diagnostics::worker_memory::allocator;

const CHUNK: usize = 4 * 1024 * 1024;
// The fixture can exceed the footprint trigger plus the overshoot margin.
// Its growth remains finite if the watchdog is unavailable.
const CHUNKS: usize = 64;

pub(crate) const RUST_DIRECTIVE: &str = "/* prisena-test:memory-rust */";
pub(crate) const FALLIBLE_DIRECTIVE: &str = "/* prisena-test:memory-fallible */";
pub(crate) const NATIVE_DIRECTIVE: &str = "/* prisena-test:memory-native */";
pub(crate) const SOFT_DIRECTIVE: &str = "/* prisena-test:memory-soft */";
pub(crate) const OVERLAP_DIRECTIVE: &str = "/* prisena-test:memory-soft-hold */";
pub(crate) const HELD_PHASE: &str = "memory-pressure-held";

pub(crate) fn pressure(sql: &str, context: &JobExecutionContext) -> Result<(), AdapterFailure> {
    if !allocator::active() {
        return Ok(());
    }
    let sql = sql.trim_start();
    let rust = sql.starts_with(RUST_DIRECTIVE);
    let fallible = sql.starts_with(FALLIBLE_DIRECTIVE);
    let native = sql.starts_with(NATIVE_DIRECTIVE);
    let soft = sql.starts_with(SOFT_DIRECTIVE);
    let overlap = sql.starts_with(OVERLAP_DIRECTIVE);
    if !(rust || fallible || native || soft || overlap) {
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
    } else if soft || overlap {
        let mut chunks = Vec::<Vec<u8>>::with_capacity(CHUNKS);
        for _ in 0..CHUNKS {
            chunks.push(Vec::with_capacity(CHUNK));
            if overlap && allocator::soft_limit_reached() {
                context.report_progress(HELD_PHASE, 0, None);
                // Hold the reservation across another actual adapter call.
                std::thread::sleep(Duration::from_secs(2));
            }
            context.check_cancelled()?;
        }
        std::hint::black_box(&chunks);
    } else {
        // One request jumps over both thresholds between checkpoints.
        let bytes = WorkerMemoryCeilingV1::DeltaDevelopment.rust_request_limit_bytes() as usize + 1;
        let mut chunk = Vec::<u8>::new();
        if fallible {
            if chunk.try_reserve_exact(bytes).is_ok() {
                return Err(AdapterFailure::new("queryInjectedFailure", "memory-probe"));
            }
        } else {
            chunk.reserve_exact(bytes);
        }
        std::hint::black_box(&chunk);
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
