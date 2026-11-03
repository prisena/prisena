use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;

use prisena_format_plugin_contract::{
    InspectionTargetShapeV1, MAX_MAGIC_PATTERN_BYTES, MAX_PATH_COMPONENT_BYTES,
    MAX_PATH_COMPONENTS, MAX_RECOGNITION_BYTES_PER_CANDIDATE, MAX_RECOGNITION_EXTENSIONS,
    MAX_RECOGNITION_MARKERS, MAX_RELATIVE_PATH_BYTES, PluginRecognitionV1, RecognitionMarkerV1,
    SourceMode, StartupAdmissionDiagnosticCode,
};

use crate::candidate_fs::{FsErrorKind, OpenedCandidate, SecureDirectory, read_at};
use crate::validation::{decode_hex, valid_extension, valid_marker_path};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecognitionRejectionCode {
    InvalidCandidatePath,
    CandidateUnavailable,
    CandidateSymlink,
    CandidateTypeUnsupported,
    CandidateChanged,
    SourceIo,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecognitionRejection {
    pub code: RecognitionRejectionCode,
}

/// One host-authorized discovery root retained as a no-follow descriptor.
/// Candidate APIs accept only paths relative to this descriptor.
pub struct RecognitionRoot {
    handle: Arc<crate::root_handle::RootHandle>,
}

impl RecognitionRoot {
    pub fn open_authorized(path: &Path) -> Result<Self, RecognitionRejection> {
        Self::open_authorized_after_stat(path, || {})
    }
    fn open_authorized_after_stat(
        path: &Path,
        after_stat: impl FnOnce(),
    ) -> Result<Self, RecognitionRejection> {
        // Legacy selection canonicalizes before adopting a handle. Browser
        // callers use from_handle and never resolve the display path again.
        let metadata = std::fs::symlink_metadata(path).map_err(|_| RecognitionRejection {
            code: RecognitionRejectionCode::CandidateUnavailable,
        })?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(RecognitionRejection {
                code: RecognitionRejectionCode::CandidateTypeUnsupported,
            });
        }
        after_stat();
        let canonical = path.canonicalize().map_err(|_| RecognitionRejection {
            code: RecognitionRejectionCode::CandidateUnavailable,
        })?;
        let handle =
            crate::root_handle::RootHandle::open(&canonical).map_err(|_| RecognitionRejection {
                code: RecognitionRejectionCode::CandidateUnavailable,
            })?;
        let opened = handle.identity();
        if opened.device != metadata.dev() || opened.inode != metadata.ino() {
            return Err(RecognitionRejection {
                code: RecognitionRejectionCode::CandidateChanged,
            });
        }
        Ok(Self::from_handle(handle))
    }

    pub fn from_handle(handle: Arc<crate::root_handle::RootHandle>) -> Self {
        Self { handle }
    }
    pub fn handle(&self) -> Arc<crate::root_handle::RootHandle> {
        self.handle.clone()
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecognitionCatalog {
    recognitions: Arc<[CompiledFormatRecognition]>,
    rule_version: [u8; 32],
}

/// One admitted directory declaration, without discovery or Open authority.
/// Consumers must partition recognition eligibility from passive hints for
/// their endpoint and reject multi-component markers before passive matching.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DirectoryLayoutRule<'a> {
    pub format_id: &'a str,
    pub source_modes: &'a [SourceMode],
    pub markers: &'a [RecognitionMarkerV1],
}

impl RecognitionCatalog {
    pub(crate) fn new(recognitions: Vec<CompiledFormatRecognition>) -> Self {
        Self {
            rule_version: {
                use sha2::{Digest, Sha256};
                let mut hash = Sha256::new();
                for rule in &recognitions {
                    hash.update(format!("{rule:?}"));
                }
                hash.finalize().into()
            },
            recognitions: recognitions.into(),
        }
    }

    pub fn rule_version(&self) -> [u8; 32] {
        self.rule_version
    }

    /// Offline metadata from the same admitted rules and version as ordinary
    /// recognition. Keep every directory rule here: even a multi-component
    /// rule can make its format recognition-eligible on a given source, which
    /// must exclude that format from hint-only evaluation there.
    pub fn directory_layout_rules(&self) -> impl Iterator<Item = DirectoryLayoutRule<'_>> + Clone {
        self.recognitions.iter().filter_map(|rule| {
            rule.directory_markers
                .as_ref()
                .map(|markers| DirectoryLayoutRule {
                    format_id: &rule.format_id,
                    source_modes: &rule.source_modes,
                    markers,
                })
        })
    }

    /// Peak additional marker descriptors across the compiled, locally
    /// callable directory rules. Formats run sequentially; within one format
    /// all successful component chains remain held through final verification.
    pub fn max_marker_fds(&self) -> u32 {
        self.recognitions
            .iter()
            .filter(|rule| rule.source_modes.contains(&SourceMode::LocalFd))
            .filter_map(|rule| rule.directory_markers.as_ref())
            .map(|markers| {
                markers
                    .iter()
                    .map(|marker| Path::new(&marker.path).components().count() as u32)
                    .sum::<u32>()
            })
            .max()
            .unwrap_or(0)
    }

    pub fn recognize_relative(
        &self,
        root: &RecognitionRoot,
        candidate_relative_path: &Path,
    ) -> RecognitionOutcome {
        recognize(&self.recognitions, root, candidate_relative_path)
    }

    pub fn recognize_held(&self, held: &crate::root_handle::HeldCandidate) -> RecognitionOutcome {
        let candidate = match held.recognition_candidate() {
            Ok(candidate) => candidate,
            Err(error) => {
                return RecognitionOutcome::Rejected(RecognitionRejection {
                    code: rejection_code(error.kind),
                });
            }
        };
        let result = recognize_opened(&self.recognitions, candidate, &held.display_path());
        if held.open().is_err() {
            return RecognitionOutcome::Rejected(RecognitionRejection {
                code: RecognitionRejectionCode::CandidateChanged,
            });
        }
        result
    }

    /// The declared extensions of every format admitted for `mode`, by
    /// format; object-store discovery recognizes names without reading bytes.
    pub fn extensions_for_source_mode(
        &self,
        mode: SourceMode,
    ) -> BTreeMap<String, BTreeSet<String>> {
        let mut extensions = BTreeMap::<String, BTreeSet<String>>::new();
        for entry in self
            .recognitions
            .iter()
            .filter(|entry| entry.directory_markers.is_none() && entry.source_modes.contains(&mode))
        {
            extensions
                .entry(entry.format_id.clone())
                .or_default()
                .extend(entry.extensions.iter().cloned());
        }
        extensions
    }
}

/// One described plugin's offline recognition, compiled within the fixed
/// bounds. A file candidate matches when its name ends with one declared
/// extension (ASCII case-insensitive) and every declared magic matches; with
/// `magic_extensionless`, a name without any `.` needs only the magic.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CompiledFormatRecognition {
    pub format_id: String,
    pub source_modes: Vec<SourceMode>,
    pub extensions: Vec<String>,
    pub magic_start: Option<Vec<u8>>,
    pub magic_end: Option<Vec<u8>>,
    pub magic_extensionless: bool,
    pub directory_markers: Option<Vec<RecognitionMarkerV1>>,
}

/// Compile the recognition a plugin's manifest declares. The rules never read
/// bytes themselves; the Host evaluates them within the discovery bounds while
/// the owning Worker is unstarted, starting or failed.
pub(crate) fn compile_plugin_recognition(
    format_id: &str,
    source_modes: Vec<SourceMode>,
    declaration: &PluginRecognitionV1,
    target_shape: InspectionTargetShapeV1,
) -> Result<CompiledFormatRecognition, StartupAdmissionDiagnosticCode> {
    if let Some(directory) = &declaration.directory {
        if target_shape != InspectionTargetShapeV1::Directory
            || !declaration.extensions.is_empty()
            || declaration.magic_start_hex.is_some()
            || declaration.magic_end_hex.is_some()
            || declaration.magic_extensionless
        {
            return Err(StartupAdmissionDiagnosticCode::InvalidRecognitionRule);
        }
        if directory.markers.is_empty() {
            return Err(StartupAdmissionDiagnosticCode::MissingRecognitionRule);
        }
        if directory.markers.len() > MAX_RECOGNITION_MARKERS {
            return Err(StartupAdmissionDiagnosticCode::RecognitionBoundsExceeded);
        }
        let mut paths = BTreeSet::new();
        for marker in &directory.markers {
            if !valid_marker_path(&marker.path) || !paths.insert(marker.path.as_str()) {
                return Err(StartupAdmissionDiagnosticCode::InvalidRecognitionRule);
            }
        }
        return Ok(CompiledFormatRecognition {
            format_id: format_id.to_owned(),
            source_modes,
            extensions: Vec::new(),
            magic_start: None,
            magic_end: None,
            magic_extensionless: false,
            directory_markers: Some(directory.markers.clone()),
        });
    }
    if target_shape != InspectionTargetShapeV1::File {
        return Err(StartupAdmissionDiagnosticCode::InvalidRecognitionRule);
    }
    if declaration.extensions.is_empty() {
        return Err(StartupAdmissionDiagnosticCode::MissingRecognitionRule);
    }
    if declaration.extensions.len() > MAX_RECOGNITION_EXTENSIONS {
        return Err(StartupAdmissionDiagnosticCode::RecognitionBoundsExceeded);
    }
    let mut extensions = Vec::with_capacity(declaration.extensions.len());
    for extension in &declaration.extensions {
        if !valid_extension(extension) || extensions.contains(&extension.to_ascii_lowercase()) {
            return Err(StartupAdmissionDiagnosticCode::InvalidRecognitionRule);
        }
        extensions.push(extension.to_ascii_lowercase());
    }
    let magic = |value: &Option<String>| {
        value
            .as_deref()
            .map(|hex| {
                decode_hex(hex)
                    .filter(|bytes| !bytes.is_empty() && bytes.len() <= MAX_MAGIC_PATTERN_BYTES)
                    .ok_or(StartupAdmissionDiagnosticCode::InvalidRecognitionRule)
            })
            .transpose()
    };
    let magic_start = magic(&declaration.magic_start_hex)?;
    let magic_end = magic(&declaration.magic_end_hex)?;
    let magic_bytes =
        magic_start.as_ref().map_or(0, Vec::len) + magic_end.as_ref().map_or(0, Vec::len);
    if magic_bytes > MAX_RECOGNITION_BYTES_PER_CANDIDATE {
        return Err(StartupAdmissionDiagnosticCode::RecognitionBoundsExceeded);
    }
    // A name without an extension is recognized by its bytes alone.
    if declaration.magic_extensionless && magic_bytes == 0 {
        return Err(StartupAdmissionDiagnosticCode::InvalidRecognitionRule);
    }
    Ok(CompiledFormatRecognition {
        format_id: format_id.to_owned(),
        source_modes,
        extensions,
        magic_start,
        magic_end,
        magic_extensionless: declaration.magic_extensionless,
        directory_markers: None,
    })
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
    let directory = match root.handle.recognition_directory() {
        Ok(directory) => directory,
        Err(_) => {
            return RecognitionOutcome::Rejected(RecognitionRejection {
                code: RecognitionRejectionCode::CandidateChanged,
            });
        }
    };
    let candidate = match directory.open_candidate_relative(candidate_relative_path) {
        Ok(candidate) => candidate,
        Err(error) => {
            return RecognitionOutcome::Rejected(RecognitionRejection {
                code: rejection_code(error.kind),
            });
        }
    };
    recognize_opened(recognitions, candidate, candidate_relative_path)
}

fn recognize_opened(
    recognitions: &[CompiledFormatRecognition],
    candidate: OpenedCandidate,
    candidate_relative_path: &Path,
) -> RecognitionOutcome {
    let candidate_name = candidate_relative_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mut matches = BTreeMap::<String, Vec<SourceMode>>::new();
    // Only a rule whose Open accepts local descriptors may probe this source.
    // A remote-only peer's different rule cannot veto an eligible local match.
    // Matching eligible rules still contribute every mode they themselves own.
    for format in recognitions
        .iter()
        .filter(|entry| entry.source_modes.contains(&SourceMode::LocalFd))
    {
        let matched = match &candidate {
            OpenedCandidate::File {
                descriptor, bytes, ..
            } if format.directory_markers.is_none() => {
                file_matches(format, descriptor, *bytes, &candidate_name)
            }
            OpenedCandidate::Directory { directory, .. } => directory_matches(format, directory),
            _ => Ok(false),
        };
        match matched {
            Ok(true) => {
                let modes = matches.entry(format.format_id.clone()).or_default();
                for mode in &format.source_modes {
                    if !modes.contains(mode) {
                        modes.push(*mode);
                    }
                }
                modes.sort();
            }
            Ok(false) => {}
            Err(code) => return RecognitionOutcome::Rejected(RecognitionRejection { code }),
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

fn directory_matches(
    format: &CompiledFormatRecognition,
    directory: &SecureDirectory,
) -> Result<bool, RecognitionRejectionCode> {
    let Some(markers) = &format.directory_markers else {
        return Ok(false);
    };
    let mut probes = Vec::with_capacity(markers.len());
    let mut matched = true;
    for marker in markers {
        let probe = directory
            .probe_marker(Path::new(&marker.path), marker.kind)
            .map_err(|error| rejection_code(error.kind))?;
        matched &= probe.matched;
        probes.push(probe);
        if !matched {
            break;
        }
    }
    for probe in probes {
        probe
            .verify_unchanged()
            .map_err(|error| rejection_code(error.kind))?;
    }
    Ok(matched)
}

fn file_matches(
    format: &CompiledFormatRecognition,
    descriptor: &std::fs::File,
    bytes: u64,
    candidate_name: &str,
) -> Result<bool, RecognitionRejectionCode> {
    let named = format
        .extensions
        .iter()
        .any(|extension| candidate_name.ends_with(extension.as_str()));
    if !named && !(format.magic_extensionless && !candidate_name.contains('.')) {
        return Ok(false);
    }
    if let Some(pattern) = &format.magic_start
        && !read_at(descriptor, 0, pattern).map_err(|error| rejection_code(error.kind))?
    {
        return Ok(false);
    }
    if let Some(pattern) = &format.magic_end {
        let Some(offset) = bytes.checked_sub(pattern.len() as u64) else {
            return Ok(false);
        };
        if !read_at(descriptor, offset, pattern).map_err(|error| rejection_code(error.kind))? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn valid_candidate_relative_path(path: &Path) -> bool {
    let bytes = path.as_os_str().as_bytes();
    if bytes.is_empty()
        || path.is_absolute()
        || bytes.len() > MAX_RELATIVE_PATH_BYTES
        || bytes
            .split(|byte| *byte == b'/')
            .any(|part| part.is_empty() || part == b"." || part == b"..")
    {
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

fn rejection_code(kind: FsErrorKind) -> RecognitionRejectionCode {
    match kind {
        FsErrorKind::InvalidRoot => RecognitionRejectionCode::InvalidCandidatePath,
        FsErrorKind::Unavailable => RecognitionRejectionCode::CandidateUnavailable,
        FsErrorKind::Symlink => RecognitionRejectionCode::CandidateSymlink,
        FsErrorKind::WrongType => RecognitionRejectionCode::CandidateTypeUnsupported,
        FsErrorKind::Changed => RecognitionRejectionCode::CandidateChanged,
        FsErrorKind::Io => RecognitionRejectionCode::SourceIo,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passive_layout_rules_borrow_the_admitted_directory_catalog_and_its_version() {
        use prisena_format_plugin_contract::RecognitionMarkerKindV1::Directory;
        let declaration = directory_declaration(&[("metadata", Directory)]);
        let nested = directory_declaration(&[("nested/schema", Directory)]);
        let compiled = |id, modes, declaration: &PluginRecognitionV1| {
            compile_plugin_recognition(id, modes, declaration, InspectionTargetShapeV1::Directory)
                .unwrap()
        };
        let catalog = RecognitionCatalog::new(vec![
            compiled("one", vec![SourceMode::LocalFd], &declaration),
            compiled("one", vec![SourceMode::RemoteProxy], &nested),
        ]);
        let version = catalog.rule_version();
        let mut rules = catalog.directory_layout_rules();
        let first = rules.next().unwrap();
        assert_eq!(first.format_id, "one");
        assert!(std::ptr::eq(
            first.format_id.as_ptr(),
            catalog.recognitions[0].format_id.as_ptr()
        ));
        assert!(std::ptr::eq(
            first.markers.as_ptr(),
            catalog.recognitions[0]
                .directory_markers
                .as_ref()
                .unwrap()
                .as_ptr()
        ));
        let second = rules.next().unwrap();
        assert_eq!(
            second.markers[0].path, "nested/schema",
            "keep deeper eligible rules for per-format partitioning"
        );
        assert_eq!(second.source_modes, [SourceMode::RemoteProxy]);
        assert!(rules.next().is_none());
        assert_eq!(catalog.rule_version(), version);
        assert_eq!(catalog.clone().rule_version(), version);
    }

    #[test]
    fn ps_c_marker_quote_is_maximum_of_compiled_local_rule_component_sums() {
        use prisena_format_plugin_contract::RecognitionMarkerKindV1::Directory;
        let flat = directory_declaration(&[("meta", Directory)]);
        let nested = directory_declaration(&[("a/b/c/d", Directory), ("e/f", Directory)]);
        let compile = |id, modes, rule| {
            compile_plugin_recognition(id, modes, rule, InspectionTargetShapeV1::Directory).unwrap()
        };
        assert_eq!(
            RecognitionCatalog::new(vec![compile(
                "remote",
                vec![SourceMode::RemoteProxy],
                &nested
            )])
            .max_marker_fds(),
            0
        );
        let first = compile("first", vec![SourceMode::LocalFd], &flat);
        let second = compile("second", vec![SourceMode::LocalFd], &nested);
        assert_eq!(
            RecognitionCatalog::new(vec![first.clone()]).max_marker_fds(),
            1
        );
        assert_eq!(
            RecognitionCatalog::new(vec![first, second]).max_marker_fds(),
            6
        );
    }

    fn declaration() -> PluginRecognitionV1 {
        PluginRecognitionV1 {
            directory: None,
            extensions: vec![".parquet".into(), ".pq".into()],
            magic_start_hex: Some("50415231".into()),
            magic_end_hex: Some("50415231".into()),
            magic_extensionless: false,
        }
    }

    #[test]
    fn review_authorized_root_rejects_replacement_between_lstat_and_open() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wp7-checks");
        std::fs::create_dir_all(&fixtures).unwrap();
        let parent = tempfile::tempdir_in(fixtures).unwrap();
        let base = parent.path().canonicalize().unwrap();
        let path = base.join("selected");
        std::fs::create_dir(&path).unwrap();
        let result = RecognitionRoot::open_authorized_after_stat(&path, || {
            std::fs::rename(&path, base.join("old")).unwrap();
            std::fs::create_dir(&path).unwrap();
        });
        assert!(
            matches!(
                result,
                Err(RecognitionRejection {
                    code: RecognitionRejectionCode::CandidateChanged
                })
            ),
            "selection may not silently adopt a replacement"
        );
    }

    #[test]
    fn review_legacy_recognition_keeps_the_selected_descriptor_after_root_rename() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wp7-checks");
        std::fs::create_dir_all(&fixtures).unwrap();
        let parent = tempfile::tempdir_in(fixtures).unwrap();
        let base = parent.path().canonicalize().unwrap();
        let path = base.join("selected");
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("file.parquet"), b"PAR1bodyPAR1").unwrap();
        let root = RecognitionRoot::open_authorized(&path).unwrap();
        let catalog = RecognitionCatalog::new(vec![
            compile_plugin_recognition(
                "parquet",
                vec![SourceMode::LocalFd],
                &declaration(),
                InspectionTargetShapeV1::File,
            )
            .unwrap(),
        ]);
        let before = catalog.recognize_relative(&root, Path::new("file.parquet"));
        assert!(matches!(before, RecognitionOutcome::Recognized { .. }));
        std::fs::rename(&path, base.join("renamed")).unwrap();
        assert_eq!(
            catalog.recognize_relative(&root, Path::new("file.parquet")),
            before
        );
        let shared = RecognitionRoot::from_handle(root.handle());
        assert_eq!(
            catalog.recognize_relative(&shared, Path::new("file.parquet")),
            before
        );
    }

    #[test]
    fn cr2_shared_handle_recognition_is_bound_to_identity_and_rule_version() {
        use crate::root_handle::{CandidateWitness, LocalRecord, RootHandle};
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wp7-checks");
        std::fs::create_dir_all(&base).unwrap();
        let tree = tempfile::tempdir_in(base.canonicalize().unwrap()).unwrap();
        std::fs::write(tree.path().join("data.parquet"), b"PAR1bodyPAR1").unwrap();
        let handle = RootHandle::open(tree.path()).unwrap();
        let root = RecognitionRoot::from_handle(handle.clone());
        assert!(Arc::ptr_eq(&root.handle(), &handle));
        let directory = handle.open_directory(Path::new("")).unwrap();
        let mut stream = directory.stream().unwrap();
        stream.refill().unwrap();
        let LocalRecord::Entry(entry) = stream.pop().unwrap().unwrap() else {
            panic!("entry");
        };
        let held = handle
            .candidate(
                Path::new("data.parquet"),
                CandidateWitness {
                    identity: entry.identity.unwrap(),
                    directory: false,
                    size: entry.size,
                    modified: entry.modified,
                },
            )
            .unwrap();
        let rule = compile_plugin_recognition(
            "parquet",
            vec![SourceMode::LocalFd],
            &declaration(),
            InspectionTargetShapeV1::File,
        )
        .unwrap();
        let catalog = RecognitionCatalog::new(vec![rule]);
        assert!(matches!(
            catalog.recognize_held(&held),
            RecognitionOutcome::Recognized { .. }
        ));
        assert_ne!(
            catalog.rule_version(),
            RecognitionCatalog::new(vec![]).rule_version()
        );
        std::fs::rename(tree.path().join("data.parquet"), tree.path().join("old")).unwrap();
        std::os::unix::fs::symlink(tree.path().join("old"), tree.path().join("data.parquet"))
            .unwrap();
        assert!(matches!(
            catalog.recognize_held(&held),
            RecognitionOutcome::Rejected(_)
        ));
        assert!(held.open().is_err());
    }

    #[test]
    fn declared_extension_and_both_magics_recognize_a_file() {
        let compiled = compile_plugin_recognition(
            "parquet",
            vec![SourceMode::LocalFd, SourceMode::RemoteProxy],
            &declaration(),
            InspectionTargetShapeV1::File,
        )
        .unwrap();
        assert_eq!(compiled.extensions, [".parquet", ".pq"]);
        let tree = tempfile::tempdir().unwrap();
        std::fs::write(tree.path().join("data.PQ"), b"PAR1bounded bodyPAR1").unwrap();
        std::fs::write(tree.path().join("bad.parquet"), b"PAR1bounded bodyNOPE").unwrap();
        std::fs::write(tree.path().join("data.csv"), b"PAR1bounded bodyPAR1").unwrap();
        std::fs::write(tree.path().join("tiny.parquet"), b"PA").unwrap();
        std::fs::create_dir(tree.path().join("folder.parquet")).unwrap();
        let root = RecognitionRoot::open_authorized(tree.path()).unwrap();
        let catalog = RecognitionCatalog::new(vec![compiled]);
        assert!(matches!(
            catalog.recognize_relative(&root, Path::new("data.PQ")),
            RecognitionOutcome::Recognized { format_id, source_modes }
                if format_id == "parquet" && source_modes == [SourceMode::LocalFd, SourceMode::RemoteProxy]
        ));
        for name in ["bad.parquet", "data.csv", "tiny.parquet", "folder.parquet"] {
            assert_eq!(
                catalog.recognize_relative(&root, Path::new(name)),
                RecognitionOutcome::NotRecognized,
                "{name}"
            );
        }
        assert_eq!(
            catalog.extensions_for_source_mode(SourceMode::RemoteProxy),
            BTreeMap::from([(
                "parquet".to_owned(),
                BTreeSet::from([".parquet".to_owned(), ".pq".to_owned()])
            )])
        );
    }

    #[test]
    fn an_extensionless_name_matches_on_the_declared_magic_alone() {
        let tree = tempfile::tempdir().unwrap();
        std::fs::write(tree.path().join("000000_0"), b"PAR1hive outputPAR1").unwrap();
        std::fs::write(tree.path().join("part-00000"), b"PAR1spark part").unwrap();
        std::fs::write(tree.path().join("000000_0.copy"), b"PAR1copied bodyPAR1").unwrap();
        let root = RecognitionRoot::open_authorized(tree.path()).unwrap();
        let catalog = |magic_extensionless| {
            RecognitionCatalog::new(vec![
                compile_plugin_recognition(
                    "parquet",
                    vec![SourceMode::LocalFd],
                    &PluginRecognitionV1 {
                        magic_extensionless,
                        ..declaration()
                    },
                    InspectionTargetShapeV1::File,
                )
                .unwrap(),
            ])
        };
        assert!(matches!(
            catalog(true).recognize_relative(&root, Path::new("000000_0")),
            RecognitionOutcome::Recognized { format_id, .. } if format_id == "parquet"
        ));
        // Every declared magic still has to match, and a name with another
        // extension is not extensionless.
        for name in ["part-00000", "000000_0.copy"] {
            assert_eq!(
                catalog(true).recognize_relative(&root, Path::new(name)),
                RecognitionOutcome::NotRecognized,
                "{name}"
            );
        }
        assert_eq!(
            catalog(false).recognize_relative(&root, Path::new("000000_0")),
            RecognitionOutcome::NotRecognized
        );
        // Object-store listings read no bytes, so they stay extension-based.
        assert_eq!(
            catalog(true).extensions_for_source_mode(SourceMode::LocalFd)["parquet"],
            BTreeSet::from([".parquet".to_owned(), ".pq".to_owned()])
        );
    }

    #[test]
    fn two_formats_claiming_one_file_are_ambiguous_and_one_format_unions_modes() {
        let tree = tempfile::tempdir().unwrap();
        std::fs::write(tree.path().join("data.bin"), b"data").unwrap();
        let root = RecognitionRoot::open_authorized(tree.path()).unwrap();
        let plain = |format: &str, mode: SourceMode| {
            compile_plugin_recognition(
                format,
                vec![mode],
                &PluginRecognitionV1 {
                    directory: None,
                    extensions: vec![".bin".into()],
                    magic_start_hex: None,
                    magic_end_hex: None,
                    magic_extensionless: false,
                },
                InspectionTargetShapeV1::File,
            )
            .unwrap()
        };
        let peers = RecognitionCatalog::new(vec![
            plain("csvProbe", SourceMode::LocalFd),
            plain("csvProbe", SourceMode::RemoteProxy),
        ]);
        assert!(matches!(
            peers.recognize_relative(&root, Path::new("data.bin")),
            RecognitionOutcome::Recognized { source_modes, .. }
                if source_modes == [SourceMode::LocalFd]
        ));
        assert_eq!(
            peers.extensions_for_source_mode(SourceMode::RemoteProxy)["csvProbe"],
            BTreeSet::from([".bin".to_owned()])
        );
        let mut both = plain("csvProbe", SourceMode::LocalFd);
        both.source_modes.push(SourceMode::RemoteProxy);
        let eligible = RecognitionCatalog::new(vec![plain("csvProbe", SourceMode::LocalFd), both]);
        assert!(matches!(
            eligible.recognize_relative(&root, Path::new("data.bin")),
            RecognitionOutcome::Recognized { source_modes, .. }
                if source_modes == [SourceMode::LocalFd, SourceMode::RemoteProxy]
        ));
        let rivals = RecognitionCatalog::new(vec![
            plain("csvProbe", SourceMode::LocalFd),
            plain("other", SourceMode::LocalFd),
        ]);
        assert!(matches!(
            rivals.recognize_relative(&root, Path::new("data.bin")),
            RecognitionOutcome::Ambiguous { format_ids } if format_ids.len() == 2
        ));
    }

    #[test]
    fn recognition_compiler_rejects_invalid_rules_and_bounds() {
        let compile = |declaration: PluginRecognitionV1| {
            compile_plugin_recognition(
                "fixture",
                vec![SourceMode::LocalFd],
                &declaration,
                InspectionTargetShapeV1::File,
            )
            .err()
        };
        let mut missing = declaration();
        missing.extensions.clear();
        assert_eq!(
            compile(missing),
            Some(StartupAdmissionDiagnosticCode::MissingRecognitionRule)
        );
        for extension in ["parquet", ".", ".a/b", ".pq"] {
            let mut invalid = declaration();
            invalid.extensions = vec![".pq".into(), extension.into()];
            assert_eq!(
                compile(invalid),
                Some(StartupAdmissionDiagnosticCode::InvalidRecognitionRule),
                "{extension}"
            );
        }
        for magic in ["", "5", "PAR1", "5041523"] {
            let mut invalid = declaration();
            invalid.magic_start_hex = Some(magic.into());
            assert_eq!(
                compile(invalid),
                Some(StartupAdmissionDiagnosticCode::InvalidRecognitionRule),
                "{magic}"
            );
        }
        let mut magicless = declaration();
        magicless.magic_start_hex = None;
        magicless.magic_end_hex = None;
        magicless.magic_extensionless = true;
        assert_eq!(
            compile(magicless),
            Some(StartupAdmissionDiagnosticCode::InvalidRecognitionRule)
        );
        let mut oversized = declaration();
        oversized.magic_end_hex = Some("aa".repeat(MAX_MAGIC_PATTERN_BYTES + 1));
        assert_eq!(
            compile(oversized),
            Some(StartupAdmissionDiagnosticCode::InvalidRecognitionRule)
        );
        let mut many = declaration();
        many.extensions = (0..=MAX_RECOGNITION_EXTENSIONS)
            .map(|index| format!(".x{index}"))
            .collect();
        assert_eq!(
            compile(many),
            Some(StartupAdmissionDiagnosticCode::RecognitionBoundsExceeded)
        );
    }

    fn directory_declaration(
        markers: &[(
            &str,
            prisena_format_plugin_contract::RecognitionMarkerKindV1,
        )],
    ) -> PluginRecognitionV1 {
        PluginRecognitionV1 {
            extensions: Vec::new(),
            magic_start_hex: None,
            magic_end_hex: None,
            magic_extensionless: false,
            directory: Some(prisena_format_plugin_contract::DirectoryRecognitionV1 {
                markers: markers
                    .iter()
                    .map(|(path, kind)| RecognitionMarkerV1 {
                        path: (*path).to_owned(),
                        kind: *kind,
                    })
                    .collect(),
            }),
        }
    }

    #[test]
    fn literal_directory_markers_are_all_required_without_reading_payloads() {
        use prisena_format_plugin_contract::RecognitionMarkerKindV1::{Directory, File};
        let tree = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tree.path().join("table/meta")).unwrap();
        // Recognition must not parse the metadata's contents.
        std::fs::write(tree.path().join("table/meta/hint"), b"not table metadata").unwrap();
        let declaration = directory_declaration(&[("meta", Directory), ("meta/hint", File)]);
        let compiled = compile_plugin_recognition(
            "fixture",
            vec![SourceMode::LocalFd],
            &declaration,
            InspectionTargetShapeV1::Directory,
        )
        .unwrap();
        let catalog = RecognitionCatalog::new(vec![compiled]);
        let root = RecognitionRoot::open_authorized(tree.path()).unwrap();
        assert!(
            matches!(catalog.recognize_relative(&root, Path::new("table")), RecognitionOutcome::Recognized { format_id, .. } if format_id == "fixture")
        );
        assert!(
            catalog
                .extensions_for_source_mode(SourceMode::LocalFd)
                .is_empty()
        );
        std::fs::remove_file(tree.path().join("table/meta/hint")).unwrap();
        assert_eq!(
            catalog.recognize_relative(&root, Path::new("table")),
            RecognitionOutcome::NotRecognized
        );
        std::fs::create_dir(tree.path().join("table/meta/hint")).unwrap();
        assert_eq!(
            catalog.recognize_relative(&root, Path::new("table")),
            RecognitionOutcome::NotRecognized
        );
        for invalid in [
            "./table",
            "table/",
            "table//meta",
            "table/./meta",
            "table/../table",
        ] {
            assert!(matches!(
                catalog.recognize_relative(&root, Path::new(invalid)),
                RecognitionOutcome::Rejected(RecognitionRejection {
                    code: RecognitionRejectionCode::InvalidCandidatePath
                })
            ));
        }
    }

    #[test]
    fn directory_rules_retain_peer_mode_union_ambiguity_and_local_eligibility() {
        use prisena_format_plugin_contract::RecognitionMarkerKindV1::Directory;
        let tree = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tree.path().join("table/meta")).unwrap();
        let root = RecognitionRoot::open_authorized(tree.path()).unwrap();
        let rule = directory_declaration(&[("meta", Directory)]);
        let compiled = |id: &str, modes| {
            compile_plugin_recognition(id, modes, &rule, InspectionTargetShapeV1::Directory)
                .unwrap()
        };
        let remote = compiled("fixture", vec![SourceMode::RemoteProxy]);
        assert_eq!(
            RecognitionCatalog::new(vec![remote.clone()])
                .recognize_relative(&root, Path::new("table")),
            RecognitionOutcome::NotRecognized
        );
        let local = compiled("fixture", vec![SourceMode::LocalFd]);
        let peers = RecognitionCatalog::new(vec![remote.clone(), local.clone()]);
        assert!(
            matches!(peers.recognize_relative(&root, Path::new("table")), RecognitionOutcome::Recognized { source_modes, .. } if source_modes == [SourceMode::LocalFd])
        );
        let eligible = RecognitionCatalog::new(vec![
            local.clone(),
            compiled(
                "fixture",
                vec![SourceMode::LocalFd, SourceMode::RemoteProxy],
            ),
        ]);
        assert!(
            matches!(eligible.recognize_relative(&root, Path::new("table")), RecognitionOutcome::Recognized { source_modes, .. } if source_modes == [SourceMode::LocalFd, SourceMode::RemoteProxy])
        );
        assert!(
            peers
                .extensions_for_source_mode(SourceMode::RemoteProxy)
                .is_empty()
        );
        let rivals =
            RecognitionCatalog::new(vec![local, compiled("rival", vec![SourceMode::LocalFd])]);
        assert!(
            matches!(rivals.recognize_relative(&root, Path::new("table")), RecognitionOutcome::Ambiguous { format_ids } if format_ids == ["fixture", "rival"])
        );
    }

    #[test]
    fn remote_only_peer_markers_cannot_veto_a_valid_local_directory_match() {
        use prisena_format_plugin_contract::RecognitionMarkerKindV1::{Directory, File};
        use std::os::unix::ffi::OsStrExt;
        let tree = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tree.path().join("table/meta")).unwrap();
        std::fs::write(tree.path().join("outside"), b"not a local marker").unwrap();
        std::os::unix::fs::symlink(
            tree.path().join("outside"),
            tree.path().join("table/meta/link"),
        )
        .unwrap();
        let fifo =
            std::ffi::CString::new(tree.path().join("table/meta/fifo").as_os_str().as_bytes())
                .unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        let local = compile_plugin_recognition(
            "fixture",
            vec![SourceMode::LocalFd],
            &directory_declaration(&[("meta", Directory)]),
            InspectionTargetShapeV1::Directory,
        )
        .unwrap();
        let root = RecognitionRoot::open_authorized(tree.path()).unwrap();
        for marker in ["meta/link", "meta/fifo"] {
            let remote = compile_plugin_recognition(
                "fixture",
                vec![SourceMode::RemoteProxy],
                &directory_declaration(&[(marker, File)]),
                InspectionTargetShapeV1::Directory,
            )
            .unwrap();
            let catalog = RecognitionCatalog::new(vec![remote, local.clone()]);
            assert!(matches!(
                catalog.recognize_relative(&root, Path::new("table")),
                RecognitionOutcome::Recognized { source_modes, .. }
                    if source_modes == [SourceMode::LocalFd]
            ));
        }
    }

    #[test]
    fn marker_compilation_is_closed_shape_specific_and_bounded() {
        use prisena_format_plugin_contract::RecognitionMarkerKindV1::{Directory, File};
        let compile = |declaration: &PluginRecognitionV1| {
            compile_plugin_recognition(
                "fixture",
                vec![SourceMode::LocalFd],
                declaration,
                InspectionTargetShapeV1::Directory,
            )
        };
        let mut valid = directory_declaration(&[("meta", Directory)]);
        assert!(compile(&valid).is_ok());
        assert!(
            compile_plugin_recognition(
                "fixture",
                vec![SourceMode::LocalFd],
                &valid,
                InspectionTargetShapeV1::File
            )
            .is_err()
        );
        assert!(compile(&declaration()).is_err());
        valid.extensions.push(".x".into());
        assert!(matches!(
            compile(&valid),
            Err(StartupAdmissionDiagnosticCode::InvalidRecognitionRule)
        ));
        valid.extensions.clear();
        valid.magic_extensionless = true;
        assert!(compile(&valid).is_err());
        for path in [
            "",
            "/meta",
            "a//b",
            "a/./b",
            "a/../b",
            "a/",
            "a\0b",
            "a\\b",
            "file:meta",
            "a/b/c/d/e",
            "\u{0085}",
        ] {
            assert!(
                compile(&directory_declaration(&[(path, File)])).is_err(),
                "{path:?}"
            );
        }
        let names = (0..4).map(|index| format!("m{index}")).collect::<Vec<_>>();
        let mut four = names
            .iter()
            .map(|name| (name.as_str(), File))
            .collect::<Vec<_>>();
        assert!(compile(&directory_declaration(&four)).is_ok());
        four.push(("five", File));
        assert!(matches!(
            compile(&directory_declaration(&four)),
            Err(StartupAdmissionDiagnosticCode::RecognitionBoundsExceeded)
        ));
        assert!(matches!(
            compile(&directory_declaration(&[])),
            Err(StartupAdmissionDiagnosticCode::MissingRecognitionRule)
        ));
        assert!(
            compile(&directory_declaration(&[
                ("meta", File),
                ("meta", Directory)
            ]))
            .is_err()
        );
        let exact = [
            "a".repeat(128),
            "b".repeat(128),
            "c".repeat(128),
            "d".repeat(125),
        ]
        .join("/");
        assert_eq!(exact.len(), 512);
        assert!(compile(&directory_declaration(&[(&exact, File)])).is_ok());
        assert!(compile(&directory_declaration(&[(&(exact + "x"), File)])).is_err());
        assert!(compile(&directory_declaration(&[(&"é".repeat(64), File)])).is_ok());
        assert!(compile(&directory_declaration(&[(&"é".repeat(65), File)])).is_err());
    }
}
