fn main() {
    // macOS can add this display hint despite an empty posix_spawn envp. It is
    // not Worker authority; remove only this known key before any thread starts.
    unsafe { std::env::remove_var("__CF_USER_TEXT_ENCODING") };
    if let Some(code) = prisena_default_worker::run_reader_entry_if_selected() {
        std::process::exit(code);
    }
    std::process::exit(prisena_default_worker::run(
        std::env::args_os().skip(1).collect(),
    ));
}
