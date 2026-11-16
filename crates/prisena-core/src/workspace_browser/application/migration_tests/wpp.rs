use super::*;
use std::path::Path;

pub(super) struct MagicFormats;
pub(super) struct MagicBound(Arc<prisena_format_plugin_host::root_handle::RootHandle>);

fn magic(file: &std::fs::File) -> WorkspaceFormatRecognition {
    use std::os::unix::fs::FileExt;
    let length = file.metadata().map_or(0, |m| m.len());
    let mut head = [0; 4];
    let mut tail = [0; 4];
    if length >= 8
        && file.read_exact_at(&mut head, 0).is_ok()
        && file.read_exact_at(&mut tail, length - 4).is_ok()
        && &head == b"PAR1"
        && &tail == b"PAR1"
    {
        WorkspaceFormatRecognition::Candidate {
            format_id: "parquet".into(),
        }
    } else {
        WorkspaceFormatRecognition::NotTarget
    }
}

fn parquet_name(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("parquet"))
}

impl WorkspaceFormatRecognizer for MagicFormats {
    fn bind_shared_root(
        &self,
        root: Arc<prisena_format_plugin_host::root_handle::RootHandle>,
    ) -> Result<Arc<dyn BoundWorkspaceFormatRecognizer>, String> {
        Ok(Arc::new(MagicBound(root)))
    }
    fn bind_local_root(
        &self,
        root: &Path,
    ) -> Result<Arc<dyn BoundWorkspaceFormatRecognizer>, String> {
        let handle = prisena_format_plugin_host::root_handle::RootHandle::open(root)
            .map_err(|e| e.to_string())?;
        Ok(Arc::new(MagicBound(handle)))
    }
}

impl BoundWorkspaceFormatRecognizer for MagicBound {
    fn recognize(&self, relative: &Path) -> WorkspaceFormatRecognition {
        if !parquet_name(relative) {
            return WorkspaceFormatRecognition::NotTarget;
        }
        match std::fs::File::open(self.0.path().join(relative)) {
            Ok(file) => magic(&file),
            Err(_) => WorkspaceFormatRecognition::Unavailable {
                code: "localReadFailed".into(),
                retryable: true,
            },
        }
    }
    fn recognize_held(
        &self,
        candidate: &prisena_format_plugin_host::root_handle::HeldCandidate,
    ) -> WorkspaceFormatRecognition {
        if candidate.is_directory() || !parquet_name(&candidate.display_path()) {
            return WorkspaceFormatRecognition::NotTarget;
        }
        let result = match candidate.open() {
            Ok(file) => magic(&file),
            Err(_) => {
                return WorkspaceFormatRecognition::Unavailable {
                    code: "localReadFailed".into(),
                    retryable: true,
                };
            }
        };
        // The catalog re-opens the held candidate after reading its bytes.
        if candidate.open().is_err() {
            return WorkspaceFormatRecognition::Unavailable {
                code: "localReadFailed".into(),
                retryable: true,
            };
        }
        result
    }
}
