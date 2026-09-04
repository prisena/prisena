use super::{Context, child};
use crate::{GenerationError, JavaRuntime};
use std::{path::Path, process::Command};

pub(crate) fn write(
    context: &Context<'_>,
    path: &Path,
    java: &JavaRuntime,
) -> Result<u64, GenerationError> {
    if !java.java.is_file() || !java.helper_jar.is_file() {
        return Err(GenerationError::new(
            "runtimeUnavailable",
            "The bundled Hudi generation runtime is unavailable.",
        ));
    }
    child::write(context, path, |temporary| {
        let mut command = Command::new(&java.java);
        command
            .arg(format!("-Djava.io.tmpdir={}", temporary.display()))
            .arg(format!("-Duser.home={}", temporary.display()))
            .args([
                "-Xmx512m",
                "-Djava.awt.headless=true",
                "-Dfile.encoding=UTF-8",
                "--add-opens=java.base/java.lang=ALL-UNNAMED",
                "-jar",
            ])
            .arg(&java.helper_jar);
        command
    })
}
