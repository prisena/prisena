use std::path::Path;

use paimon::spec::{ManifestEntry, ManifestFileMeta, from_avro_bytes};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for argument in std::env::args().skip(1) {
        let path = Path::new(&argument);
        let bytes = std::fs::read(path)?;
        if path.file_name().is_some_and(|name| {
            name == "prisena-remote-paimon-large-manifest.bin"
                || name.to_string_lossy().starts_with("manifest-")
        }) {
            let entries: Vec<ManifestEntry> = from_avro_bytes(&bytes)?;
            println!("{}: {} file entries", path.display(), entries.len());
            let mut kinds = std::collections::BTreeMap::<String, usize>::new();
            for entry in &entries {
                let value = serde_json::to_value(entry)?;
                *kinds.entry(value["_KIND"].to_string()).or_default() += 1;
            }
            println!("kinds: {kinds:?}");
            if let Some(entry) = entries.first() {
                let value = serde_json::to_value(entry)?;
                println!(
                    "entry fields: {:?}",
                    value.as_object().map(|v| v.keys().collect::<Vec<_>>())
                );
                println!(
                    "file fields: {:?}",
                    value
                        .get("_FILE")
                        .and_then(|v| v.as_object())
                        .map(|v| v.keys().collect::<Vec<_>>())
                );
                println!(
                    "first file name: {:?}",
                    value.get("_FILE").and_then(|v| v.get("_FILE_NAME"))
                );
                println!("first bucket: {:?}", value.get("_BUCKET"));
                println!(
                    "first partition byte count: {:?}",
                    value
                        .get("_PARTITION")
                        .and_then(|v| v.as_array())
                        .map(Vec::len)
                );
            }
            continue;
        }
        let manifests: Vec<ManifestFileMeta> = from_avro_bytes(&bytes)?;
        println!(
            "{}: {} manifest references",
            path.display(),
            manifests.len()
        );
        for manifest in manifests {
            println!("{}", manifest.file_name());
        }
    }
    Ok(())
}
