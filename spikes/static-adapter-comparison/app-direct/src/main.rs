fn main() -> Result<(), String> {
    let source = std::env::args_os()
        .nth(1)
        .ok_or("usage: comparison-direct FIXTURE")?;
    let result = comparison_shell_direct::run(source.into())?;
    println!(
        "{}",
        serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?
    );
    Ok(())
}
