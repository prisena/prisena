use std::error::Error;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use sha2::{Digest, Sha256};

fn main() -> Result<(), Box<dyn Error>> {
    let worker = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let formats = worker.join("../../plugins/formats");
    let mut shared = Sha256::new();
    shared.update(b"prisena-private-payload-sources-v1\0");
    hash_wire_crate(&mut shared, &worker.join("../prisena-model"))?;

    for entry in fs::read_dir(formats)? {
        let entry = entry?;
        let path = entry.path();
        if !path.join("plugin.json").is_file() {
            continue;
        }
        let id = entry
            .file_name()
            .into_string()
            .map_err(|_| "plugin id is not UTF-8")?;
        let feature = id.replace('-', "_").to_ascii_uppercase();
        if env::var_os(format!("CARGO_FEATURE_PLUGIN_{feature}")).is_none() {
            continue;
        }
        let mut hash = shared.clone();
        hash.update(id.as_bytes());
        hash.update(b"\0");
        let wire = path.join("wire");
        if wire.try_exists()? {
            hash_wire_crate(&mut hash, &wire)?;
        } else {
            // Watch for the addition of a wire crate.
            println!("cargo:rerun-if-changed={}", path.display());
        }
        println!(
            "cargo:rustc-env=PRISENA_PRIVATE_PAYLOAD_SOURCES_{id}={:x}",
            hash.finalize()
        );
    }
    Ok(())
}

fn hash_wire_crate(hash: &mut Sha256, root: &Path) -> Result<(), Box<dyn Error>> {
    let manifest = root.join("Cargo.toml");
    let source = root.join("src");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rerun-if-changed={}", source.display());
    let mut inputs = vec![manifest];
    collect_files(&source, &mut inputs)?;
    inputs.sort_unstable();
    for path in inputs {
        let name = path
            .strip_prefix(root)?
            .to_str()
            .ok_or("non-UTF-8 wire source path")?;
        let bytes = fs::read(&path)?;
        hash.update((name.len() as u64).to_be_bytes());
        hash.update(name.as_bytes());
        hash.update((bytes.len() as u64).to_be_bytes());
        hash.update(&bytes);
    }
    Ok(())
}

fn collect_files(dir: &Path, inputs: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_file() {
            inputs.push(entry.path());
        } else if kind.is_dir() {
            collect_files(&entry.path(), inputs)?;
        }
    }
    Ok(())
}
