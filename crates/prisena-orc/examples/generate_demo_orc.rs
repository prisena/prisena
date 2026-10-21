fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("Usage: generate_demo_orc <output.orc>")?;
    let bytes = prisena_orc::test_fixture_bytes()?;
    std::fs::write(path, bytes)?;
    Ok(())
}
