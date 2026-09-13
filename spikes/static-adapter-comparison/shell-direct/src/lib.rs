use comparison_core_direct as kernel;
include!("../../shared/shell.rs");
pub fn run(source: std::path::PathBuf) -> Result<Value, String> {
    exercise(kernel::Host::new(source)?)
}
