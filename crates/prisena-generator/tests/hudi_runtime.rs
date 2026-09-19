//! Exercises the bundled JVM helper closure prepared by
//! `scripts/prepare-generator-runtime.py`. The runtime is a build artifact, so
//! this test is ignored by default and runs only where those resources exist.

use std::fs;
use std::path::{Path, PathBuf};

use prisena_generator::{
    FormatOptions, GenerationError, GenerationObserver, GenerationSpec, HudiRuntime, OutputFormat,
    ScaleFactor, TpchTable, WriterProgress, generate_hudi,
};

struct Observer;

impl GenerationObserver for Observer {
    fn checkpoint(&self) -> Result<(), GenerationError> {
        Ok(())
    }

    fn update(&self, _progress: WriterProgress) {}
}

fn copy_tree(source: &Path, target: &Path) {
    fs::create_dir_all(target).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let destination = target.join(entry.file_name());
        if path.is_dir() {
            copy_tree(&path, &destination);
        } else {
            fs::copy(&path, &destination).unwrap();
        }
    }
}

#[test]
#[ignore = "requires the prepared generator runtime under src-tauri/resources"]
fn bundled_jvm_helper_generates_relocatable_cow_tables() {
    let resources = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/generator-runtime");
    let runtime = HudiRuntime::admit_resource_root(&resources).unwrap();
    assert_eq!(runtime.protocol_version(), 2);
    assert_eq!(runtime.java_version(), "17.0.20.1+1");
    assert!(runtime.is_available());
    let staging = tempfile::tempdir().unwrap();
    let spec = GenerationSpec {
        scale_factor: ScaleFactor::Tiny,
        tables: vec![TpchTable::Region, TpchTable::Nation],
        formats: vec![OutputFormat::Hudi],
        format_options: FormatOptions::default(),
    };
    let outputs = generate_hudi(&spec, staging.path(), &runtime, &Observer).unwrap();
    assert_eq!(outputs.len(), 2);
    assert_eq!(outputs[0].row_count, 5);
    assert_eq!(outputs[1].row_count, 25);
    for output in &outputs {
        let table = staging.path().join(&output.relative_path);
        assert!(table.join(".hoodie/hoodie.properties").is_file());
        assert_eq!(output.open_relative_path, output.relative_path);
    }
    // Optional export of the generated tables for fixture maintenance.
    if let Ok(export) = std::env::var("PRISENA_HUDI_EXPORT_DIR") {
        for output in &outputs {
            copy_tree(
                &staging.path().join(&output.relative_path),
                &Path::new(&export).join(format!("hudi-cow-{}", output.table.as_str())),
            );
        }
    }
}
