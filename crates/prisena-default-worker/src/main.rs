fn main() {
    // macOS can add this display hint despite an empty posix_spawn envp. It is
    // not Worker authority; remove only this known key before any thread starts.
    unsafe { std::env::remove_var("__CF_USER_TEXT_ENCODING") };
    if let Some(status) = prisena_default_worker::run_lifecycle_generation_helper_if_requested() {
        std::process::exit(status);
    }
    // The build orchestrator's only question to a freshly built executable:
    // print the exact package declaration, then exit without serving.
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--print-package-declaration"))
    {
        std::process::exit(prisena_default_worker::print_package_declaration());
    }
    if let Err(error) = prisena_default_worker::run_native_default_worker() {
        eprintln!("prisena default worker: {error}");
        std::process::exit(1);
    }
}
