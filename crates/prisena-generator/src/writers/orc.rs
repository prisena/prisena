use super::{Context, child};
use crate::{GenerationError, OrcRuntime};
use std::{path::Path, process::Command};

/// The bundled Apache C++ writer preserves the ORC physical-output controls
/// without starting a JVM. The shared child owner drains before publication.
pub(crate) fn write(
    context: &Context<'_>,
    path: &Path,
    runtime: &OrcRuntime,
) -> Result<u64, GenerationError> {
    let writer = runtime.writer_path()?.to_path_buf();
    child::write(context, path, |_| Command::new(writer))
}
