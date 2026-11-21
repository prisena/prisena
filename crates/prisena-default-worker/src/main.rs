#[cfg(all(target_os = "macos", feature = "m0-memory-probe"))]
mod m0_memory;

fn main() {
    // macOS can add this display hint despite an empty posix_spawn envp. It is
    // not Worker authority; remove only this known key before any thread starts.
    unsafe { std::env::remove_var("__CF_USER_TEXT_ENCODING") };
    #[cfg(all(target_os = "macos", feature = "m0-memory-probe"))]
    {
        #[cfg(feature = "m0-counted")]
        if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--m0-check-limit")) {
            m0_memory::check_limit();
        }
        m0_memory::install();
    }
    std::process::exit(prisena_default_worker::run(
        std::env::args_os().skip(1).collect(),
    ));
}
