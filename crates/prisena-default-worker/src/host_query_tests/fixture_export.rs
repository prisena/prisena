//! Test-only export of fixed writer members before their temporary owner drops.
//! No reader/adapter/provider or source authority is created by this copier.
use sha2::{Digest, Sha256};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

pub(crate) fn export(
    source: &Path,
    key: &str,
    format: &str,
    members: &[&str],
    expected: serde_json::Value,
) -> io::Result<()> {
    let target = std::env::var_os(key).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("set {key} to a create-new absolute TMP directory"),
        )
    })?;
    let (root, manifest) = export_to(source, Path::new(&target), format, members, expected)?;
    eprintln!(
        "PRISENA_NATIVE_ROWS_EXPORTED {}",
        serde_json::json!({"format":format,"root":root,"manifest":manifest})
    );
    Ok(())
}
fn export_to(
    source: &Path,
    target: &Path,
    format: &str,
    members: &[&str],
    expected: serde_json::Value,
) -> io::Result<(PathBuf, PathBuf)> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "export requires a new absolute directory below TMP",
        )
    };
    if !target.is_absolute() {
        return Err(invalid());
    }
    let parent = target.parent().ok_or_else(invalid)?.canonicalize()?;
    let system_tmp = std::env::temp_dir().canonicalize()?;
    let slash_tmp = Path::new("/tmp").canonicalize()?;
    if !parent.starts_with(&system_tmp) && !parent.starts_with(&slash_tmp) {
        return Err(invalid());
    }
    let name = target.file_name().ok_or_else(invalid)?;
    if !Path::new(name)
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(invalid());
    }
    let root = parent.join(name);
    let mut manifest_name = name.to_os_string();
    manifest_name.push(".manifest.json");
    let manifest = parent.join(manifest_name);
    // All targets are create-new. A partial failure leaves inspectable evidence;
    // it never deletes, truncates or replaces an existing export.
    std::fs::create_dir(&root)?;
    let mut manifest_file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&manifest)?;
    let mut entries = Vec::with_capacity(members.len());
    for &member in members {
        let relative = Path::new(member);
        if relative.as_os_str().is_empty()
            || !relative
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
        {
            return Err(invalid());
        }
        let from = source.join(relative);
        if !std::fs::symlink_metadata(&from)?.file_type().is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "fixture member must be a regular writer file",
            ));
        }
        let bytes = std::fs::read(&from)?;
        let to = root.join(relative);
        std::fs::create_dir_all(to.parent().ok_or_else(invalid)?)?;
        let mut output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&to)?;
        output.write_all(&bytes)?;
        entries.push(serde_json::json!({"relativePath":member,"bytes":bytes.len(),"sha256":format!("{:x}",Sha256::digest(&bytes))}));
    }
    let data = serde_json::json!({"schema":"prisena-native-row-fixture-v1","format":format,"root":root,"members":entries,"writerOracles":expected,"acceptance":"not performed by this writer/export"});
    serde_json::to_writer_pretty(&mut manifest_file, &data)?;
    manifest_file.write_all(b"\n")?;
    Ok((root, manifest))
}

struct TestDirectory(PathBuf);
impl TestDirectory {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "prisena-row-export-test-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn exported_writer_bytes_survive_source_drop_and_existing_roots_or_manifests_are_never_overwritten()
{
    let original = TestDirectory::new();
    let destination = TestDirectory::new();
    std::fs::create_dir(original.path().join("metadata")).unwrap();
    let bytes = b"original writer bytes\0\xff";
    std::fs::write(original.path().join("metadata/fixture.bin"), bytes).unwrap();
    let root = destination.path().join("export");
    let (exported, manifest) = export_to(
        original.path(),
        &root,
        "unit",
        &["metadata/fixture.bin"],
        serde_json::json!({}),
    )
    .unwrap();
    let before = std::fs::read(&manifest).unwrap();
    let recorded: serde_json::Value = serde_json::from_slice(&before).unwrap();
    assert_eq!(
        recorded["members"][0]["sha256"],
        format!("{:x}", Sha256::digest(bytes))
    );
    assert_eq!(recorded["members"][0]["bytes"], bytes.len());
    assert_eq!(
        std::fs::read(exported.join("metadata/fixture.bin")).unwrap(),
        bytes
    );
    assert_eq!(
        export_to(
            original.path(),
            &root,
            "unit",
            &["metadata/fixture.bin"],
            serde_json::json!({})
        )
        .unwrap_err()
        .kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(std::fs::read(&manifest).unwrap(), before);
    let source_path = original.path().to_path_buf();
    drop(original);
    assert_eq!(
        std::fs::read(exported.join("metadata/fixture.bin")).unwrap(),
        bytes
    );
    std::fs::remove_dir_all(&exported).unwrap();
    assert_eq!(
        export_to(
            &source_path,
            &root,
            "unit",
            &["metadata/fixture.bin"],
            serde_json::json!({})
        )
        .unwrap_err()
        .kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(std::fs::read(&manifest).unwrap(), before);
}

#[test]
fn non_absolute_target_is_refused_before_any_export() {
    let original = TestDirectory::new();
    assert_eq!(
        export_to(
            original.path(),
            Path::new("relative-target"),
            "unit",
            &[],
            serde_json::json!({})
        )
        .unwrap_err()
        .kind(),
        io::ErrorKind::InvalidInput
    );
}
