#[cfg(feature = "worker-memory-ceiling")]
mod counted_allocator;
#[cfg(feature = "worker-memory-ceiling")]
#[global_allocator]
static ALLOCATOR: counted_allocator::CountedSystem = counted_allocator::CountedSystem;

fn main() {
    // macOS can add this display hint despite an empty posix_spawn envp. It is
    // not Worker authority; remove only this known key before any thread starts.
    unsafe { std::env::remove_var("__CF_USER_TEXT_ENCODING") };
    std::process::exit(prisena_default_worker::run(
        std::env::args_os().skip(1).collect(),
    ));
}
