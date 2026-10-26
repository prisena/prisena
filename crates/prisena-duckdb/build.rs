#[cfg(not(feature = "native"))]
fn main() {}

#[cfg(feature = "native")]
fn main() {
    use std::path::PathBuf;
    let include =
        PathBuf::from(std::env::var_os("DEP_DUCKDB_INCLUDE").expect("exact sys include metadata"));
    let target = std::env::var("TARGET").expect("Cargo target");
    assert!(
        target == "aarch64-apple-darwin" || target == "x86_64-apple-darwin",
        "native shim is reviewed for macOS64 only"
    );
    let mut build = cc::Build::new();
    build
        .cpp(true)
        // The exact unmodified dependency headers are system headers. Keep
        // warnings/errors enabled for our owned bridge rather than suppressing
        // its warnings together with the dependency's unused parameters.
        .flag("-isystem")
        .flag(&include)
        .file("native/catalog_flags.cpp")
        .file("native/fd_locator.cpp")
        .file("native/constraints.cpp")
        .flag_if_supported("-std=c++17")
        .warnings(true)
        .warnings_into_errors(true);
    // Mirror the exact bundled-core DEBUG choice, target and compiler selected
    // by cc/Cargo. The same CXX/CXXFLAGS/stdlib apply to both dependencies.
    let debug = std::env::var("DEBUG").is_ok_and(|v| v != "false" && v != "0");
    build.define(if debug { "DEBUG" } else { "NDEBUG" }, None);
    let compiler = build.get_compiler();
    let witness = format!(
        "target={target}\nprofile={}\ndebug={debug}\ninclude={}\ncompiler={}\nargs={:?}\n",
        std::env::var("PROFILE").unwrap_or_default(),
        include.display(),
        compiler.path().display(),
        compiler.args()
    );
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo output"));
    std::fs::write(out.join("native-cohort.txt"), witness).expect("native cohort witness");
    build.compile("prisena_duckdb_catalog_flags");
    println!("cargo:rerun-if-changed=native/catalog_flags.cpp");
    println!("cargo:rerun-if-changed=native/fd_locator.cpp");
    println!("cargo:rerun-if-changed=native/constraints.cpp");
    println!("cargo:rerun-if-env-changed=DEP_DUCKDB_INCLUDE");
    println!("cargo:rerun-if-env-changed=CXX");
    println!("cargo:rerun-if-env-changed=CXXFLAGS");
}
