fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("Usage: generate_rich_demo_orc <output.orc>")?;
    std::fs::write(path, prisena_orc::test_rich_fixture_bytes()?)?;
    Ok(())
}
