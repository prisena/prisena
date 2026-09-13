use comparison_core_injected as kernel;
include!("../../shared/shell.rs");
pub fn run(
    source: std::path::PathBuf,
    factory: std::sync::Arc<dyn comparison_contract::Factory>,
) -> Result<Value, String> {
    exercise(kernel::Host::new(source, factory)?)
}
