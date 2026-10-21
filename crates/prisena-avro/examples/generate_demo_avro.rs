use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().ok_or("Usage: generate_demo_avro OUTPUT.avro [--rich] [--rows N] [--rows-per-block N] [--codec null|deflate] (new file only)")?;
    let mut rich = false;
    let mut rows = 1025;
    let mut rows_per_block = 5;
    let mut codec = String::from("null");
    while let Some(argument) = args.next() {
        match argument.to_str() {
            Some("--rich") => rich = true,
            Some("--rows") => {
                rich = true;
                rows = args
                    .next()
                    .ok_or("--rows requires an integer")?
                    .to_str()
                    .ok_or("--rows must be UTF-8")?
                    .parse::<u32>()?;
            }
            Some("--rows-per-block") => {
                rich = true;
                rows_per_block = args
                    .next()
                    .ok_or("--rows-per-block requires an integer")?
                    .to_str()
                    .ok_or("--rows-per-block must be UTF-8")?
                    .parse::<u32>()?;
            }
            Some("--codec") => {
                rich = true;
                codec = args
                    .next()
                    .ok_or("--codec requires null or deflate")?
                    .into_string()
                    .map_err(|_| "--codec must be UTF-8")?;
            }
            _ => return Err("Unknown generator option".into()),
        }
    }
    let bytes = if rich {
        prisena_avro::test_support::rich_avro_bytes(rows, rows_per_block, &codec)?
    } else {
        prisena_avro::test_support::demo_avro_bytes()
    };
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    output.write_all(&bytes)?;
    Ok(())
}
