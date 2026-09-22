use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::Arc;

use prisena_format_plugin_contract::{
    DirectoryEntryBody, DirectoryMarkerKind, RecognitionCandidateKind, SourceMode,
};

use crate::secure_fs::{FsErrorKind, OpenedCandidate, SecureDirectory, read_at};
use crate::{
    MAX_DIRECTORY_ENTRIES_PER_CANDIDATE, MAX_PATH_COMPONENT_BYTES, MAX_PATH_COMPONENTS,
    MAX_RELATIVE_PATH_BYTES,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecognitionRejectionCode {
    InvalidCandidatePath,
    CandidateUnavailable,
    CandidateSymlink,
    CandidateTypeUnsupported,
    CandidateChanged,
    RecognitionBudgetExceeded,
    SourceIo,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecognitionRejection {
    pub code: RecognitionRejectionCode,
}

/// One host-authorized discovery root retained as a no-follow descriptor.
/// Candidate APIs accept only paths relative to this descriptor.
pub struct RecognitionRoot {
    directory: SecureDirectory,
}

impl RecognitionRoot {
    pub fn open_authorized(path: &Path) -> Result<Self, RecognitionRejection> {
        SecureDirectory::open_root(path)
            .map(|directory| Self { directory })
            .map_err(|error| RecognitionRejection {
                code: rejection_code(error.kind),
            })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RecognitionOutcome {
    NotRecognized,
    Recognized {
        format_id: String,
        source_modes: Vec<SourceMode>,
    },
    Ambiguous {
        format_ids: Vec<String>,
    },
    Rejected(RecognitionRejection),
}

#[derive(Clone)]
pub struct RecognitionCatalog {
    recognitions: Arc<[CompiledFormatRecognition]>,
}

impl RecognitionCatalog {
    pub(crate) fn new(recognitions: Vec<CompiledFormatRecognition>) -> Self {
        Self {
            recognitions: recognitions.into(),
        }
    }

    pub fn recognize_relative(
        &self,
        root: &RecognitionRoot,
        candidate_relative_path: &Path,
    ) -> RecognitionOutcome {
        recognize(&self.recognitions, root, candidate_relative_path)
    }

    /// Formats admitted by the verified package for a particular source mode.
    pub fn format_ids_for_source_mode(&self, mode: SourceMode) -> BTreeSet<String> {
        self.recognitions
            .iter()
            .filter(|entry| entry.source_modes.contains(&mode))
            .map(|entry| entry.format_id.clone())
            .collect()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct CompiledFormatRecognition {
    pub format_id: String,
    pub source_modes: Vec<SourceMode>,
    pub recognizers: Vec<CompiledRecognizer>,
}

#[derive(Clone, Debug)]
pub(crate) struct CompiledRecognizer {
    pub candidate_kind: RecognitionCandidateKind,
    pub rules: Vec<CompiledRule>,
}

#[derive(Clone, Debug)]
pub(crate) enum CompiledRule {
    Extension {
        extension: String,
    },
    StartMagic {
        offset: u64,
        bytes: Vec<u8>,
    },
    EndMagic {
        offset_from_end: u64,
        bytes: Vec<u8>,
    },
    DirectoryMarker {
        path: String,
        marker_kind: DirectoryMarkerKind,
    },
    DirectoryEntryName {
        directory_path: String,
        entry_kind: DirectoryMarkerKind,
        prefix: String,
        suffix: String,
        body: DirectoryEntryBody,
    },
}

pub(crate) fn recognize(
    recognitions: &[CompiledFormatRecognition],
    root: &RecognitionRoot,
    candidate_relative_path: &Path,
) -> RecognitionOutcome {
    if !valid_candidate_relative_path(candidate_relative_path) {
        return RecognitionOutcome::Rejected(RecognitionRejection {
            code: RecognitionRejectionCode::InvalidCandidatePath,
        });
    }
    let candidate = match root
        .directory
        .open_candidate_relative(candidate_relative_path)
    {
        Ok(candidate) => candidate,
        Err(error) => {
            return RecognitionOutcome::Rejected(RecognitionRejection {
                code: rejection_code(error.kind),
            });
        }
    };
    let candidate_name = candidate_relative_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let mut directory_cache = BTreeMap::new();
    let mut enumerated_entries = 0usize;
    let mut matches = BTreeMap::<String, Vec<SourceMode>>::new();

    for format in recognitions {
        for recognizer in &format.recognizers {
            match recognizer_matches(
                recognizer,
                &candidate,
                candidate_name,
                &mut directory_cache,
                &mut enumerated_entries,
            ) {
                Ok(true) => {
                    let modes = matches.entry(format.format_id.clone()).or_default();
                    for mode in &format.source_modes {
                        if !modes.contains(mode) {
                            modes.push(*mode);
                        }
                    }
                    modes.sort();
                    break;
                }
                Ok(false) => {}
                Err(code) => {
                    return RecognitionOutcome::Rejected(RecognitionRejection { code });
                }
            }
        }
    }

    if let Err(error) = candidate.verify_unchanged() {
        return RecognitionOutcome::Rejected(RecognitionRejection {
            code: rejection_code(error.kind),
        });
    }

    match matches.len() {
        0 => RecognitionOutcome::NotRecognized,
        1 => {
            let (format_id, source_modes) = matches.into_iter().next().unwrap();
            RecognitionOutcome::Recognized {
                format_id,
                source_modes,
            }
        }
        _ => RecognitionOutcome::Ambiguous {
            format_ids: matches.into_keys().collect(),
        },
    }
}

fn recognizer_matches(
    recognizer: &CompiledRecognizer,
    candidate: &OpenedCandidate,
    candidate_name: &str,
    directory_cache: &mut BTreeMap<String, Vec<(String, DirectoryMarkerKind)>>,
    enumerated_entries: &mut usize,
) -> Result<bool, RecognitionRejectionCode> {
    match (recognizer.candidate_kind, candidate) {
        (
            RecognitionCandidateKind::File,
            OpenedCandidate::File {
                descriptor, bytes, ..
            },
        ) => {
            for rule in &recognizer.rules {
                let matches = match rule {
                    CompiledRule::Extension { extension } => candidate_name
                        .to_ascii_lowercase()
                        .ends_with(&extension.to_ascii_lowercase()),
                    CompiledRule::StartMagic { offset, bytes } => {
                        read_at(descriptor, *offset, bytes)
                            .map_err(|error| rejection_code(error.kind))?
                    }
                    CompiledRule::EndMagic {
                        offset_from_end,
                        bytes: pattern,
                    } => {
                        let Some(offset) = bytes
                            .checked_sub(*offset_from_end)
                            .and_then(|offset| offset.checked_sub(pattern.len() as u64))
                        else {
                            return Ok(false);
                        };
                        read_at(descriptor, offset, pattern)
                            .map_err(|error| rejection_code(error.kind))?
                    }
                    CompiledRule::DirectoryMarker { .. }
                    | CompiledRule::DirectoryEntryName { .. } => false,
                };
                if !matches {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        (RecognitionCandidateKind::Directory, OpenedCandidate::Directory { directory, .. }) => {
            for rule in &recognizer.rules {
                let matches = match rule {
                    CompiledRule::DirectoryMarker { path, marker_kind } => directory
                        .marker_exists(path, *marker_kind)
                        .map_err(|error| rejection_code(error.kind))?,
                    CompiledRule::DirectoryEntryName {
                        directory_path,
                        entry_kind,
                        prefix,
                        suffix,
                        body,
                    } => {
                        if !directory_cache.contains_key(directory_path) {
                            let remaining = MAX_DIRECTORY_ENTRIES_PER_CANDIDATE
                                .checked_sub(*enumerated_entries)
                                .ok_or(RecognitionRejectionCode::RecognitionBudgetExceeded)?;
                            if remaining == 0 {
                                return Err(RecognitionRejectionCode::RecognitionBudgetExceeded);
                            }
                            let examined =
                                match directory.directory_entry_names(directory_path, remaining) {
                                    Ok(examined) => examined,
                                    // The candidate itself is already open. An absent
                                    // marker directory means this recognizer does not
                                    // match, not that the candidate is unreadable.
                                    Err(error) if error.kind == FsErrorKind::Unavailable => {
                                        return Ok(false);
                                    }
                                    Err(error) => return Err(rejection_code(error.kind)),
                                };
                            *enumerated_entries += examined.examined;
                            directory_cache.insert(directory_path.clone(), examined.entries);
                        }
                        directory_cache[directory_path].iter().any(|(name, kind)| {
                            *kind == *entry_kind && entry_name_matches(name, prefix, suffix, *body)
                        })
                    }
                    CompiledRule::Extension { .. }
                    | CompiledRule::StartMagic { .. }
                    | CompiledRule::EndMagic { .. } => false,
                };
                if !matches {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn valid_candidate_relative_path(path: &Path) -> bool {
    if path.is_absolute() || path.as_os_str().as_bytes().len() > MAX_RELATIVE_PATH_BYTES {
        return false;
    }
    let mut count = 0usize;
    for component in path.components() {
        let std::path::Component::Normal(component) = component else {
            return false;
        };
        count += 1;
        if count > MAX_PATH_COMPONENTS
            || component.as_bytes().len() > MAX_PATH_COMPONENT_BYTES
            || component.as_bytes().contains(&0)
        {
            return false;
        }
    }
    count > 0
}

fn entry_name_matches(name: &str, prefix: &str, suffix: &str, body: DirectoryEntryBody) -> bool {
    let Some(remainder) = name.strip_prefix(prefix) else {
        return false;
    };
    let Some(body_value) = remainder.strip_suffix(suffix) else {
        return false;
    };
    if body_value.is_empty() {
        return false;
    }
    match body {
        DirectoryEntryBody::Any => body_value.is_ascii() && !body_value.contains('/'),
        DirectoryEntryBody::Decimal => body_value.bytes().all(|byte| byte.is_ascii_digit()),
    }
}

fn rejection_code(kind: FsErrorKind) -> RecognitionRejectionCode {
    match kind {
        FsErrorKind::InvalidRoot => RecognitionRejectionCode::InvalidCandidatePath,
        FsErrorKind::Unavailable => RecognitionRejectionCode::CandidateUnavailable,
        FsErrorKind::Symlink => RecognitionRejectionCode::CandidateSymlink,
        FsErrorKind::TooLarge => RecognitionRejectionCode::RecognitionBudgetExceeded,
        FsErrorKind::WrongType => RecognitionRejectionCode::CandidateTypeUnsupported,
        FsErrorKind::Changed => RecognitionRejectionCode::CandidateChanged,
        FsErrorKind::Io => RecognitionRejectionCode::SourceIo,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_formats_do_not_require_other_formats_marker_directories() {
        let tree = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tree.path().join("paimon/schema")).unwrap();
        std::fs::write(tree.path().join("paimon/schema/schema-0"), b"{}").unwrap();
        std::fs::create_dir_all(tree.path().join("delta/_delta_log")).unwrap();
        std::fs::write(
            tree.path()
                .join("delta/_delta_log/00000000000000000000.json"),
            b"{}",
        )
        .unwrap();
        std::fs::create_dir(tree.path().join("ordinary")).unwrap();
        let root = RecognitionRoot::open_authorized(tree.path()).unwrap();
        std::fs::create_dir_all(tree.path().join("hudi/.hoodie")).unwrap();
        std::fs::write(tree.path().join("hudi/.hoodie/hoodie.properties"), b"table").unwrap();
        let mut recognitions = [
            ("delta", "_delta_log", "", ".json"),
            ("paimon", "schema", "schema-", ""),
        ]
        .into_iter()
        .map(
            |(format, directory, prefix, suffix)| CompiledFormatRecognition {
                format_id: format.into(),
                source_modes: vec![SourceMode::LocalFd],
                recognizers: vec![CompiledRecognizer {
                    candidate_kind: RecognitionCandidateKind::Directory,
                    rules: vec![CompiledRule::DirectoryEntryName {
                        directory_path: directory.into(),
                        entry_kind: DirectoryMarkerKind::File,
                        prefix: prefix.into(),
                        suffix: suffix.into(),
                        body: DirectoryEntryBody::Decimal,
                    }],
                }],
            },
        )
        .collect::<Vec<_>>();
        recognitions.push(CompiledFormatRecognition {
            format_id: "hudi".into(),
            source_modes: vec![SourceMode::LocalFd],
            recognizers: vec![CompiledRecognizer {
                candidate_kind: RecognitionCandidateKind::Directory,
                rules: vec![CompiledRule::DirectoryMarker {
                    path: ".hoodie/hoodie.properties".into(),
                    marker_kind: DirectoryMarkerKind::File,
                }],
            }],
        });
        let catalog = RecognitionCatalog::new(recognitions);
        for format in ["delta", "paimon", "hudi"] {
            assert!(
                matches!(catalog.recognize_relative(&root, Path::new(format)), RecognitionOutcome::Recognized { format_id, .. } if format_id == format)
            );
        }
        assert_eq!(
            catalog.recognize_relative(&root, Path::new("ordinary")),
            RecognitionOutcome::NotRecognized
        );
        std::fs::create_dir(tree.path().join("linked")).unwrap();
        std::os::unix::fs::symlink(
            tree.path().join("paimon/schema"),
            tree.path().join("linked/schema"),
        )
        .unwrap();
        assert_eq!(
            catalog.recognize_relative(&root, Path::new("linked")),
            RecognitionOutcome::Rejected(RecognitionRejection {
                code: RecognitionRejectionCode::CandidateSymlink
            })
        );
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/paimon")
            .canonicalize()
            .unwrap();
        let fixture_root = RecognitionRoot::open_authorized(&fixtures).unwrap();
        for name in ["append_only", "pk_dv", "showcase_pk_dv"] {
            assert!(
                matches!(catalog.recognize_relative(&fixture_root, Path::new(name)), RecognitionOutcome::Recognized { format_id, .. } if format_id == "paimon")
            );
        }
    }

    #[test]
    fn entry_name_body_is_bounded_between_prefix_and_suffix() {
        assert!(entry_name_matches(
            "schema-123",
            "schema-",
            "",
            DirectoryEntryBody::Decimal
        ));
        assert!(!entry_name_matches(
            "schema-current",
            "schema-",
            "",
            DirectoryEntryBody::Decimal
        ));
        assert!(entry_name_matches(
            "00000000000000000001.json",
            "",
            ".json",
            DirectoryEntryBody::Decimal
        ));
    }
}
