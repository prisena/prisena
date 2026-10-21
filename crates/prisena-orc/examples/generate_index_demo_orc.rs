use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args_os().skip(1);
    let path = arguments
        .next()
        .ok_or("Usage: generate_index_demo_orc <output.orc> [none|zlib|snappy|lz4|zstd]")?;
    let codec = arguments.next();
    let codec = codec
        .as_deref()
        .map(|value| value.to_str().ok_or("Fixture codec must be UTF-8"))
        .transpose()?;
    let compression = match codec {
        None | Some("none") => prisena_orc::CompressionKind::None,
        Some("zlib") => prisena_orc::CompressionKind::Zlib,
        Some("snappy") => prisena_orc::CompressionKind::Snappy,
        Some("lz4") => prisena_orc::CompressionKind::Lz4,
        Some("zstd") => prisena_orc::CompressionKind::Zstd,
        _ => {
            return Err(
                "Unsupported fixture codec; expected none, zlib, snappy, lz4 or zstd".into(),
            );
        }
    };
    if arguments.next().is_some() {
        return Err("Unexpected extra fixture argument".into());
    }
    let (bytes, _) = prisena_orc::index_fixtures::indexed_orc(compression);
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    output.write_all(&bytes)?;
    Ok(())
}
