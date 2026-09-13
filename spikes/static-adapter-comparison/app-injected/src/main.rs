fn main() -> Result<(), String> {
    let source = std::env::args_os()
        .nth(1)
        .ok_or("usage: comparison-injected FIXTURE")?;
    let result = comparison_shell_injected::run(
        source.into(),
        std::sync::Arc::new(comparison_paimon_adapter::PaimonFactory),
    )?;
    println!(
        "{}",
        serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?
    );
    Ok(())
}
