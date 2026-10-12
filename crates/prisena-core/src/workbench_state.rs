//! The Workbench State Document: what the reader left the Workbench looking
//! like, kept across restarts (ADR-0173).
//!
//! It is state, not configuration. The Application Settings Document holds
//! what the reader configures and commits through optimistic concurrency; this
//! document holds where the reader last put the Tools and which presentation
//! choices they last made, and the last writer wins. It carries no source
//! path, Root, Session, Tab, Run, evidence or credential, and nothing in it
//! grants authority or changes what a read returns.
//!
//! Two parts, each optional:
//!
//! - `layout`: the Tool Dock layout a Workspace window last had — which Region
//!   holds each Tool View, which Regions are open, their sizes, how a Side Bar
//!   shares its height among its stacked Views (ADR-0174) and where the Panel
//!   docks. The frontend's pure layout interface owns what a usable layout is;
//!   this module bounds its shape.
//! - `presentation`: remembered presentation choices, such as how the Quick
//!   Look picture is coloured. A key is namespaced by its owner (`workbench.…`,
//!   or a plugin's own block kind) and a choice is a short token the owner
//!   validates against its own closed set, so the Host stores choices it does
//!   not understand without interpreting them.
//!
//! The document lives beside the settings mirrors in the application-config
//! directory under the same owner-only, no-follow, same-directory atomic
//! replace discipline, as one file without a backup mirror: losing it costs a
//! layout, never configuration. A damaged document is discarded and replaced
//! by the next write; a document from a newer schema is left untouched and
//! nothing is written over it. A schema 1 document (ADR-0173, before stacked
//! Views had sizes) and a schema 2 document (ADR-0174, before the Selected
//! byte Tool, ADR-0178) are read as the current schema, and the next write
//! replaces either as one.

use crate::application_settings::{open_app_config_directory, write_settings_candidate};
use rustix::fs::{FileType, Mode, OFlags};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

const FILE_NAME: &str = "workbench-state.json";
const DOCUMENT_FORMAT: &str = "prisena.workbench-state";
const CURRENT_SCHEMA_VERSION: u64 = 3;
/// ADR-0173's first schema, before stacked Views had sizes.
const SCHEMA_WITHOUT_VIEW_SIZES: u64 = 1;
/// ADR-0174's schema, before the Selected bytes Tool (ADR-0178).
const SCHEMA_WITHOUT_SELECTED_BYTES: u64 = 2;
/// Far above what a full document serializes to (a few kilobytes).
const MAX_DOCUMENT_BYTES: u64 = 64 * 1024;
/// Remembered presentation choices across every owner.
pub const MAX_PRESENTATION_CHOICES: usize = 64;
/// A requested Region size, remembered Panel size or stacked View size, in CSS
/// pixels. The layout interface applies each Region's own bounds; this only
/// refuses a value no display could show.
pub const MAX_LAYOUT_SIZE: u32 = 16_384;
pub const MAX_PRESENTATION_KEY_BYTES: usize = 128;
pub const MAX_PRESENTATION_CHOICE_BYTES: usize = 32;
const WORKBENCH_VIEW_COUNT: usize = 7;

const PRESENTATION_KEY_PATTERN: &str = r"^[a-z][a-z0-9]*\.[A-Za-z0-9.-]+$";
const PRESENTATION_CHOICE_PATTERN: &str = r"^[A-Za-z0-9][A-Za-z0-9._-]*$";

/// One Tool View the Workbench owns.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkbenchViewId {
    WorkspaceExplorer,
    ActiveTabOutline,
    Properties,
    Preview,
    PhysicalEntries,
    SelectedBytes,
    RunResult,
}

impl WorkbenchViewId {
    fn index(self) -> usize {
        match self {
            Self::WorkspaceExplorer => 0,
            Self::ActiveTabOutline => 1,
            Self::Properties => 2,
            Self::Preview => 3,
            Self::PhysicalEntries => 4,
            Self::SelectedBytes => 5,
            Self::RunResult => 6,
        }
    }
}

/// Where the Panel Region docks.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkbenchPanelPosition {
    Bottom,
    Left,
    Right,
}

/// How a bottom-docked Panel spans or anchors within the Workbench width.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkbenchPanelAlignment {
    Left,
    Center,
    Right,
    Justify,
}

/// One Region's requested intent: its Tool Views in order, the active one,
/// whether it is open and its requested size.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkbenchRegionState {
    #[schemars(length(max = 7))]
    pub views: Vec<WorkbenchViewId>,
    #[schemars(default)]
    pub active_view_id: Option<WorkbenchViewId>,
    pub visible: bool,
    #[schemars(range(min = 1, max = "MAX_LAYOUT_SIZE"))]
    pub requested_size: u32,
}

/// The three fixed Regions.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkbenchLayoutRegions {
    pub primary_sidebar: WorkbenchRegionState,
    pub secondary_sidebar: WorkbenchRegionState,
    pub bottom_panel: WorkbenchRegionState,
}

/// Each stacked Tool View's height when the reader last sized it, in CSS
/// pixels (ADR-0174). A Side Bar shares its height among its expanded Views in
/// these proportions; a View without one takes the layout's default share.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkbenchViewSizes {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = "MAX_LAYOUT_SIZE"))]
    pub workspace_explorer: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = "MAX_LAYOUT_SIZE"))]
    pub active_tab_outline: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = "MAX_LAYOUT_SIZE"))]
    pub properties: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = "MAX_LAYOUT_SIZE"))]
    pub preview: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = "MAX_LAYOUT_SIZE"))]
    pub physical_entries: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = "MAX_LAYOUT_SIZE"))]
    pub selected_bytes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = "MAX_LAYOUT_SIZE"))]
    pub run_result: Option<u32>,
}

impl WorkbenchViewSizes {
    fn sizes(&self) -> [Option<u32>; WORKBENCH_VIEW_COUNT] {
        [
            self.workspace_explorer,
            self.active_tab_outline,
            self.properties,
            self.preview,
            self.physical_entries,
            self.selected_bytes,
            self.run_result,
        ]
    }
}

/// The Tool Dock layout one Workspace window requests: the frontend's
/// `WorkbenchLayoutState`, defined here because it now crosses the boundary.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkbenchLayoutState {
    pub regions: WorkbenchLayoutRegions,
    #[schemars(length(max = 7))]
    pub collapsed_views: Vec<WorkbenchViewId>,
    /// How each Side Bar shares its height among its stacked Views.
    pub view_sizes: WorkbenchViewSizes,
    pub panel_position: WorkbenchPanelPosition,
    pub panel_alignment: WorkbenchPanelAlignment,
    /// The Panel size remembered for the orientation it is not docked in.
    #[schemars(range(min = 1, max = "MAX_LAYOUT_SIZE"))]
    pub panel_cross_size: u32,
    pub panel_maximized: bool,
}

/// What a window reads at startup.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchStateView {
    /// The last remembered Tool Dock layout, or `null` before one was kept.
    #[schemars(default)]
    pub layout: Option<WorkbenchLayoutState>,
    /// Remembered presentation choices by namespaced key.
    pub presentation: BTreeMap<String, String>,
}

/// Remember a Workspace window's Tool Dock layout.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RememberWorkbenchLayoutRequest {
    pub layout: WorkbenchLayoutState,
}

/// Remember one presentation choice, or forget it with `null`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RememberPresentationChoiceRequest {
    #[schemars(regex = "PRESENTATION_KEY_PATTERN", length(min = 3, max = 128))]
    pub key: String,
    #[schemars(
        default,
        regex = "PRESENTATION_CHOICE_PATTERN",
        length(min = 1, max = 32)
    )]
    pub choice: Option<String>,
}

/// Every window hears a remembered choice change, so a picture on screen in
/// any of them follows it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PresentationChoiceChanged {
    #[schemars(regex = "PRESENTATION_KEY_PATTERN", length(min = 3, max = 128))]
    pub key: String,
    #[schemars(
        default,
        regex = "PRESENTATION_CHOICE_PATTERN",
        length(min = 1, max = 32)
    )]
    pub choice: Option<String>,
}

/// The persisted document. Every object rejects unknown fields.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkbenchStateDocument {
    format: String,
    schema_version: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layout: Option<WorkbenchLayoutState>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    presentation: BTreeMap<String, String>,
}

impl WorkbenchStateDocument {
    fn empty() -> Self {
        Self {
            format: DOCUMENT_FORMAT.to_owned(),
            schema_version: CURRENT_SCHEMA_VERSION,
            layout: None,
            presentation: BTreeMap::new(),
        }
    }

    /// A document from before the Selected bytes Tool (ADR-0178), as the
    /// current schema: the Tool joins the Region that holds Physical entries,
    /// right after it, so a reader's arrangement keeps its order and the
    /// default one becomes the default again. A document that already names
    /// the Tool was never written by a build of its schema, so it is damaged.
    fn with_selected_bytes(mut self) -> Option<Self> {
        if let Some(layout) = self.layout.as_mut() {
            let regions = [
                &mut layout.regions.primary_sidebar,
                &mut layout.regions.secondary_sidebar,
                &mut layout.regions.bottom_panel,
            ];
            let named = regions
                .iter()
                .any(|region| region.views.contains(&WorkbenchViewId::SelectedBytes))
                || layout
                    .collapsed_views
                    .contains(&WorkbenchViewId::SelectedBytes)
                || layout.view_sizes.selected_bytes.is_some();
            if named {
                return None;
            }
            // A layout without Physical entries is refused by its validation,
            // which this leaves to judge it.
            for region in regions {
                if let Some(position) = region
                    .views
                    .iter()
                    .position(|view| *view == WorkbenchViewId::PhysicalEntries)
                {
                    region
                        .views
                        .insert(position + 1, WorkbenchViewId::SelectedBytes);
                    break;
                }
            }
        }
        self.schema_version = CURRENT_SCHEMA_VERSION;
        Some(self)
    }
}

/// A schema 1 document, as ADR-0173 wrote it: the same document before
/// stacked Views had sizes.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyWorkbenchStateDocument {
    format: String,
    /// Already probed; named so the strict document admits it.
    #[serde(rename = "schemaVersion")]
    _schema_version: u64,
    #[serde(default)]
    layout: Option<LegacyWorkbenchLayoutState>,
    #[serde(default)]
    presentation: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyWorkbenchLayoutState {
    regions: WorkbenchLayoutRegions,
    collapsed_views: Vec<WorkbenchViewId>,
    panel_position: WorkbenchPanelPosition,
    panel_alignment: WorkbenchPanelAlignment,
    panel_cross_size: u32,
    panel_maximized: bool,
}

impl From<LegacyWorkbenchStateDocument> for WorkbenchStateDocument {
    /// The same placements and choices; every stacked View takes its default
    /// share until the reader sizes it.
    fn from(legacy: LegacyWorkbenchStateDocument) -> Self {
        Self {
            format: legacy.format,
            schema_version: CURRENT_SCHEMA_VERSION,
            layout: legacy.layout.map(|layout| WorkbenchLayoutState {
                regions: layout.regions,
                collapsed_views: layout.collapsed_views,
                view_sizes: WorkbenchViewSizes::default(),
                panel_position: layout.panel_position,
                panel_alignment: layout.panel_alignment,
                panel_cross_size: layout.panel_cross_size,
                panel_maximized: layout.panel_maximized,
            }),
            presentation: legacy.presentation,
        }
    }
}

/// Just enough of any document to tell which schema wrote it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkbenchStateProbe {
    format: String,
    schema_version: u64,
}

/// What startup found.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkbenchStateStartup {
    /// No document yet.
    FirstRun,
    /// A current, valid document was restored.
    Restored,
    /// The document could not be used; the next write replaces it.
    Discarded,
    /// A newer schema wrote the document. It is not read, and nothing is
    /// written over it.
    Newer,
}

/// Why one write was refused.
#[derive(Debug)]
pub enum WorkbenchStateError {
    InvalidLayout,
    InvalidPresentationKey,
    InvalidPresentationChoice,
    PresentationFull,
    NewerDocument,
    Write(io::Error),
}

impl WorkbenchStateError {
    /// The stable code a command rejects with.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidLayout => "workbenchLayoutInvalid",
            Self::InvalidPresentationKey => "workbenchPresentationKeyInvalid",
            Self::InvalidPresentationChoice => "workbenchPresentationChoiceInvalid",
            Self::PresentationFull => "workbenchPresentationFull",
            Self::NewerDocument => "workbenchStateNewer",
            Self::Write(_) => "workbenchStateWriteFailed",
        }
    }
}

impl fmt::Display for WorkbenchStateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Write(error) => write!(formatter, "{}: {error}", self.code()),
            _ => formatter.write_str(self.code()),
        }
    }
}

impl std::error::Error for WorkbenchStateError {}

/// The one owner of the document for this process.
pub struct WorkbenchStateStore {
    directory: File,
    document: WorkbenchStateDocument,
    startup: WorkbenchStateStartup,
}

impl WorkbenchStateStore {
    /// Open the application-config directory and read the document once. Only
    /// a directory that cannot be opened is an error; a missing, damaged or
    /// newer document is a startup state.
    pub fn open(app_config_directory: &Path) -> io::Result<Self> {
        let directory = open_app_config_directory(app_config_directory)?;
        let (startup, document) = match read_document_bytes(&directory) {
            Ok(None) => (
                WorkbenchStateStartup::FirstRun,
                WorkbenchStateDocument::empty(),
            ),
            Ok(Some(bytes)) => classify_document(&bytes),
            Err(_) => (
                WorkbenchStateStartup::Discarded,
                WorkbenchStateDocument::empty(),
            ),
        };
        Ok(Self {
            directory,
            document,
            startup,
        })
    }

    pub fn startup(&self) -> WorkbenchStateStartup {
        self.startup
    }

    pub fn view(&self) -> WorkbenchStateView {
        WorkbenchStateView {
            layout: self.document.layout.clone(),
            presentation: self.document.presentation.clone(),
        }
    }

    /// Keep `layout` as the remembered layout. Returns whether it changed.
    pub fn remember_layout(
        &mut self,
        layout: WorkbenchLayoutState,
    ) -> Result<bool, WorkbenchStateError> {
        if !is_valid_layout(&layout) {
            return Err(WorkbenchStateError::InvalidLayout);
        }
        if self.document.layout.as_ref() == Some(&layout) {
            return Ok(false);
        }
        let mut next = self.document.clone();
        next.layout = Some(layout);
        self.commit(next)?;
        Ok(true)
    }

    /// Keep `choice` for `key`, or forget the key with `None`. Returns whether
    /// the remembered choices changed.
    pub fn remember_presentation_choice(
        &mut self,
        key: &str,
        choice: Option<&str>,
    ) -> Result<bool, WorkbenchStateError> {
        if !is_valid_presentation_key(key) {
            return Err(WorkbenchStateError::InvalidPresentationKey);
        }
        if choice.is_some_and(|choice| !is_valid_presentation_choice(choice)) {
            return Err(WorkbenchStateError::InvalidPresentationChoice);
        }
        if self.document.presentation.get(key).map(String::as_str) == choice {
            return Ok(false);
        }
        let mut next = self.document.clone();
        match choice {
            Some(choice) => {
                if !next.presentation.contains_key(key)
                    && next.presentation.len() >= MAX_PRESENTATION_CHOICES
                {
                    return Err(WorkbenchStateError::PresentationFull);
                }
                next.presentation.insert(key.to_owned(), choice.to_owned());
            }
            None => {
                next.presentation.remove(key);
            }
        }
        self.commit(next)?;
        Ok(true)
    }

    /// Replace the file with `next`, then adopt it. A failed write leaves the
    /// remembered state as it was on disk.
    fn commit(&mut self, next: WorkbenchStateDocument) -> Result<(), WorkbenchStateError> {
        if self.startup == WorkbenchStateStartup::Newer {
            return Err(WorkbenchStateError::NewerDocument);
        }
        let mut serialized = serde_json::to_vec_pretty(&next)
            .map_err(|error| WorkbenchStateError::Write(io::Error::other(error)))?;
        serialized.push(b'\n');
        if serialized.len() as u64 > MAX_DOCUMENT_BYTES {
            return Err(WorkbenchStateError::Write(io::Error::new(
                io::ErrorKind::InvalidData,
                "the Workbench State document exceeds its bound",
            )));
        }
        let candidate = write_settings_candidate(&self.directory, FILE_NAME, &serialized)
            .map_err(WorkbenchStateError::Write)?;
        candidate
            .replace(FILE_NAME)
            .map_err(WorkbenchStateError::Write)?;
        self.directory
            .sync_all()
            .map_err(WorkbenchStateError::Write)?;
        self.document = next;
        Ok(())
    }
}

/// The document's bytes, or `None` when there is none. A symlink, a
/// non-regular file or an oversized file is an error, never followed or read.
fn read_document_bytes(directory: &File) -> io::Result<Option<Vec<u8>>> {
    let file = match rustix::fs::openat(
        directory,
        FILE_NAME,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(file) => File::from(file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io::Error::from(error)),
    };
    let metadata = rustix::fs::fstat(&file).map_err(io::Error::from)?;
    if !FileType::from_raw_mode(metadata.st_mode).is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the Workbench State document is not a regular file",
        ));
    }
    let size = u64::try_from(metadata.st_size).unwrap_or(u64::MAX);
    if size > MAX_DOCUMENT_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the Workbench State document exceeds its bound",
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_DOCUMENT_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_DOCUMENT_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the Workbench State document exceeds its bound",
        ));
    }
    Ok(Some(bytes))
}

fn classify_document(bytes: &[u8]) -> (WorkbenchStateStartup, WorkbenchStateDocument) {
    let discarded = || {
        (
            WorkbenchStateStartup::Discarded,
            WorkbenchStateDocument::empty(),
        )
    };
    let Ok(probe) = serde_json::from_slice::<WorkbenchStateProbe>(bytes) else {
        return discarded();
    };
    if probe.format != DOCUMENT_FORMAT {
        return discarded();
    }
    if probe.schema_version > CURRENT_SCHEMA_VERSION {
        return (
            WorkbenchStateStartup::Newer,
            WorkbenchStateDocument::empty(),
        );
    }
    let document = match probe.schema_version {
        CURRENT_SCHEMA_VERSION => serde_json::from_slice::<WorkbenchStateDocument>(bytes).ok(),
        SCHEMA_WITHOUT_SELECTED_BYTES => serde_json::from_slice::<WorkbenchStateDocument>(bytes)
            .ok()
            .and_then(WorkbenchStateDocument::with_selected_bytes),
        SCHEMA_WITHOUT_VIEW_SIZES => serde_json::from_slice::<LegacyWorkbenchStateDocument>(bytes)
            .ok()
            .map(WorkbenchStateDocument::from)
            .and_then(WorkbenchStateDocument::with_selected_bytes),
        _ => None,
    };
    match document {
        Some(document) if is_valid_document(&document) => {
            (WorkbenchStateStartup::Restored, document)
        }
        _ => discarded(),
    }
}

fn is_valid_document(document: &WorkbenchStateDocument) -> bool {
    document.format == DOCUMENT_FORMAT
        && document.schema_version == CURRENT_SCHEMA_VERSION
        && document.layout.as_ref().is_none_or(is_valid_layout)
        && document.presentation.len() <= MAX_PRESENTATION_CHOICES
        && document.presentation.iter().all(|(key, choice)| {
            is_valid_presentation_key(key) && is_valid_presentation_choice(choice)
        })
}

/// The layout's shape: every Tool View in exactly one Region, an active View
/// that belongs to its Region, unique collapsed Views and displayable sizes.
/// Each Region's own size bounds belong to the frontend's layout interface,
/// which refuses a remembered layout it cannot use.
fn is_valid_layout(layout: &WorkbenchLayoutState) -> bool {
    let regions = [
        &layout.regions.primary_sidebar,
        &layout.regions.secondary_sidebar,
        &layout.regions.bottom_panel,
    ];
    let mut assigned = [0usize; WORKBENCH_VIEW_COUNT];
    for region in regions {
        if !is_valid_layout_size(region.requested_size) {
            return false;
        }
        for view in &region.views {
            assigned[view.index()] += 1;
        }
        if region
            .active_view_id
            .is_some_and(|active| !region.views.contains(&active))
        {
            return false;
        }
    }
    if assigned.iter().any(|count| *count != 1) {
        return false;
    }
    let mut collapsed = [false; WORKBENCH_VIEW_COUNT];
    for view in &layout.collapsed_views {
        if std::mem::replace(&mut collapsed[view.index()], true) {
            return false;
        }
    }
    layout
        .view_sizes
        .sizes()
        .into_iter()
        .flatten()
        .all(is_valid_layout_size)
        && is_valid_layout_size(layout.panel_cross_size)
}

fn is_valid_layout_size(size: u32) -> bool {
    (1..=MAX_LAYOUT_SIZE).contains(&size)
}

/// `<owner>.<rest>`: a lowercase owner (`workbench`, or a custom block kind's
/// format), a dot, then the rest in a block kind's own characters — ASCII
/// letters, digits, `.` and `-` — so every kind a plugin may declare
/// (`<formatId>.<name>`) can scope its renderer's choices.
fn is_valid_presentation_key(key: &str) -> bool {
    if key.len() < 3 || key.len() > MAX_PRESENTATION_KEY_BYTES {
        return false;
    }
    let Some((owner, rest)) = key.split_once('.') else {
        return false;
    };
    let mut owner_characters = owner.chars();
    owner_characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase())
        && owner_characters
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
        && !rest.is_empty()
        && rest
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '-'))
}

/// A short token: ASCII letters, digits, `.`, `_` and `-`, starting with a
/// letter or digit.
fn is_valid_presentation_choice(choice: &str) -> bool {
    let mut characters = choice.chars();
    !choice.is_empty()
        && choice.len() <= MAX_PRESENTATION_CHOICE_BYTES
        && characters
            .next()
            .is_some_and(|first| first.is_ascii_alphanumeric())
        && characters.all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn region(
        views: &[WorkbenchViewId],
        active: Option<WorkbenchViewId>,
        size: u32,
    ) -> WorkbenchRegionState {
        WorkbenchRegionState {
            views: views.to_vec(),
            active_view_id: active,
            visible: true,
            requested_size: size,
        }
    }

    fn layout() -> WorkbenchLayoutState {
        use WorkbenchViewId::*;
        WorkbenchLayoutState {
            regions: WorkbenchLayoutRegions {
                primary_sidebar: region(&[WorkspaceExplorer], Some(WorkspaceExplorer), 280),
                secondary_sidebar: region(
                    &[ActiveTabOutline, Properties],
                    Some(ActiveTabOutline),
                    360,
                ),
                bottom_panel: region(
                    &[Preview, PhysicalEntries, SelectedBytes, RunResult],
                    Some(Preview),
                    220,
                ),
            },
            collapsed_views: vec![],
            view_sizes: WorkbenchViewSizes {
                active_tab_outline: Some(412),
                properties: Some(188),
                ..WorkbenchViewSizes::default()
            },
            panel_position: WorkbenchPanelPosition::Bottom,
            panel_alignment: WorkbenchPanelAlignment::Justify,
            panel_cross_size: 320,
            panel_maximized: false,
        }
    }

    fn file(directory: &Path) -> std::path::PathBuf {
        directory.join(FILE_NAME)
    }

    #[test]
    fn first_run_reads_nothing_and_writes_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let store = WorkbenchStateStore::open(directory.path()).unwrap();
        assert_eq!(store.startup(), WorkbenchStateStartup::FirstRun);
        assert_eq!(
            store.view(),
            WorkbenchStateView {
                layout: None,
                presentation: BTreeMap::new()
            }
        );
        assert!(!file(directory.path()).exists());
    }

    #[test]
    fn a_remembered_layout_and_choice_survive_a_restart() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = WorkbenchStateStore::open(directory.path()).unwrap();
        assert!(store.remember_layout(layout()).unwrap());
        assert!(
            store
                .remember_presentation_choice("parquet.quick-look.metric", Some("records"))
                .unwrap()
        );
        let mode = fs::metadata(file(directory.path()))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);

        let restored = WorkbenchStateStore::open(directory.path()).unwrap();
        assert_eq!(restored.startup(), WorkbenchStateStartup::Restored);
        let view = restored.view();
        assert_eq!(view.layout, Some(layout()));
        assert_eq!(
            view.presentation
                .get("parquet.quick-look.metric")
                .map(String::as_str),
            Some("records")
        );
        // No candidate is left behind.
        let children: Vec<_> = fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(children, vec![FILE_NAME.to_owned()]);
    }

    #[test]
    fn an_unchanged_write_is_not_a_write() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = WorkbenchStateStore::open(directory.path()).unwrap();
        assert!(store.remember_layout(layout()).unwrap());
        fs::remove_file(file(directory.path())).unwrap();
        assert!(!store.remember_layout(layout()).unwrap());
        assert!(
            store
                .remember_presentation_choice("workbench.plan-map.zoom", None)
                .is_ok_and(|changed| !changed)
        );
        assert!(!file(directory.path()).exists());
    }

    #[test]
    fn forgetting_a_choice_removes_its_key() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = WorkbenchStateStore::open(directory.path()).unwrap();
        store
            .remember_presentation_choice("workbench.plan-map.zoom", Some("110"))
            .unwrap();
        assert!(
            store
                .remember_presentation_choice("workbench.plan-map.zoom", None)
                .unwrap()
        );
        let restored = WorkbenchStateStore::open(directory.path()).unwrap();
        assert!(restored.view().presentation.is_empty());
        let text = fs::read_to_string(file(directory.path())).unwrap();
        assert!(!text.contains("presentation"), "{text}");
    }

    #[test]
    fn an_unusable_layout_is_refused_before_anything_is_written() {
        use WorkbenchViewId::*;
        let directory = tempfile::tempdir().unwrap();
        let mut store = WorkbenchStateStore::open(directory.path()).unwrap();
        let mut duplicated = layout();
        duplicated.regions.primary_sidebar.views.push(Preview);
        let mut missing = layout();
        missing
            .regions
            .bottom_panel
            .views
            .retain(|view| *view != RunResult);
        missing.regions.bottom_panel.active_view_id = Some(Preview);
        let mut foreign_active = layout();
        foreign_active.regions.primary_sidebar.active_view_id = Some(Properties);
        let mut collapsed_twice = layout();
        collapsed_twice.collapsed_views = vec![Preview, Preview];
        let mut empty_size = layout();
        empty_size.regions.secondary_sidebar.requested_size = 0;
        let mut huge_cross = layout();
        huge_cross.panel_cross_size = MAX_LAYOUT_SIZE + 1;
        let mut empty_view = layout();
        empty_view.view_sizes.workspace_explorer = Some(0);
        let mut huge_view = layout();
        huge_view.view_sizes.run_result = Some(MAX_LAYOUT_SIZE + 1);
        for candidate in [
            duplicated,
            missing,
            foreign_active,
            collapsed_twice,
            empty_size,
            huge_cross,
            empty_view,
            huge_view,
        ] {
            assert!(matches!(
                store.remember_layout(candidate),
                Err(WorkbenchStateError::InvalidLayout)
            ));
        }
        assert!(!file(directory.path()).exists());
    }

    #[test]
    fn keys_and_choices_keep_their_grammar() {
        // Every custom block kind a plugin may declare can scope a key,
        // including the dots and hyphens its grammar admits.
        for key in [
            "workbench.plan-map.zoom",
            "parquet.quick-look.metric",
            "csv.someBlock.order",
            "parquet.x..y.metric",
            "parquet.-gauge.order",
            "a1.b",
        ] {
            assert!(is_valid_presentation_key(key), "{key}");
        }
        for key in [
            "",
            "ab",
            "workbench",
            "workbench.",
            "Workbench.zoom",
            "1x.zoom",
            "work-bench.zoom",
            "workbench.zo om",
            "workbench.zoom/x",
            "workbench.zoom_x",
            &format!("workbench.{}", "a".repeat(MAX_PRESENTATION_KEY_BYTES)),
        ] {
            assert!(!is_valid_presentation_key(key), "{key}");
        }
        for choice in ["on", "4x", "planOrder", "100", "v1.2", "a_b-c"] {
            assert!(is_valid_presentation_choice(choice), "{choice}");
        }
        for choice in ["", "-on", ".x", "on off", "é", &"a".repeat(33)] {
            assert!(!is_valid_presentation_choice(choice), "{choice}");
        }
        let directory = tempfile::tempdir().unwrap();
        let mut store = WorkbenchStateStore::open(directory.path()).unwrap();
        assert!(matches!(
            store.remember_presentation_choice("workbench", Some("on")),
            Err(WorkbenchStateError::InvalidPresentationKey)
        ));
        assert!(matches!(
            store.remember_presentation_choice("workbench.zoom", Some("x y")),
            Err(WorkbenchStateError::InvalidPresentationChoice)
        ));
    }

    #[test]
    fn remembered_choices_are_bounded_but_a_known_key_can_still_change() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = WorkbenchStateStore::open(directory.path()).unwrap();
        for index in 0..MAX_PRESENTATION_CHOICES {
            store
                .remember_presentation_choice(&format!("workbench.choice-{index}"), Some("on"))
                .unwrap();
        }
        assert!(matches!(
            store.remember_presentation_choice("workbench.one-more", Some("on")),
            Err(WorkbenchStateError::PresentationFull)
        ));
        assert!(
            store
                .remember_presentation_choice("workbench.choice-0", Some("off"))
                .unwrap()
        );
        assert_eq!(
            WorkbenchStateStore::open(directory.path())
                .unwrap()
                .view()
                .presentation
                .len(),
            MAX_PRESENTATION_CHOICES
        );
    }

    #[test]
    fn a_damaged_document_is_discarded_and_replaced_by_the_next_write() {
        for damaged in [
            b"{".as_slice(),
            br#"{"format":"prisena.workbench-state","schemaVersion":1,"extra":true}"#,
            br#"{"format":"something-else","schemaVersion":1}"#,
            br#"{"format":"prisena.workbench-state","schemaVersion":0}"#,
            br#"{"format":"prisena.workbench-state","schemaVersion":1,"presentation":{"bad key":"on"}}"#,
            br#"{"format":"prisena.workbench-state","schemaVersion":2,"extra":true}"#,
            br#"{"format":"prisena.workbench-state","schemaVersion":3,"extra":true}"#,
        ] {
            let directory = tempfile::tempdir().unwrap();
            fs::write(file(directory.path()), damaged).unwrap();
            let mut store = WorkbenchStateStore::open(directory.path()).unwrap();
            assert_eq!(store.startup(), WorkbenchStateStartup::Discarded);
            assert_eq!(store.view().layout, None);
            store.remember_layout(layout()).unwrap();
            assert_eq!(
                WorkbenchStateStore::open(directory.path())
                    .unwrap()
                    .startup(),
                WorkbenchStateStartup::Restored
            );
        }
    }

    /// ADR-0173's schema 1 document, as the build before ADR-0174 wrote it:
    /// its placements and choices are read, its stacked Views take their
    /// default shares, the Selected bytes Tool joins Physical entries, and the
    /// next write rewrites it as the current schema.
    #[test]
    fn a_schema_1_document_is_read_and_rewritten_as_the_current_schema() {
        let directory = tempfile::tempdir().unwrap();
        let legacy = serde_json::json!({
            "format": DOCUMENT_FORMAT,
            "schemaVersion": 1,
            "layout": {
                "regions": {
                    "primarySidebar": {
                        "views": ["workspaceExplorer", "activeTabOutline"],
                        "activeViewId": "workspaceExplorer",
                        "visible": true,
                        "requestedSize": 280,
                    },
                    "secondarySidebar": {
                        "views": ["properties"],
                        "activeViewId": "properties",
                        "visible": true,
                        "requestedSize": 360,
                    },
                    "bottomPanel": {
                        "views": ["preview", "physicalEntries", "runResult"],
                        "activeViewId": "preview",
                        "visible": true,
                        "requestedSize": 274,
                    },
                },
                "collapsedViews": [],
                "panelPosition": "bottom",
                "panelAlignment": "justify",
                "panelCrossSize": 320,
                "panelMaximized": false,
            },
            "presentation": { "parquet.quick-look.metric": "records" },
        });
        fs::write(
            file(directory.path()),
            serde_json::to_vec_pretty(&legacy).unwrap(),
        )
        .unwrap();
        let mut store = WorkbenchStateStore::open(directory.path()).unwrap();
        assert_eq!(store.startup(), WorkbenchStateStartup::Restored);
        let view = store.view();
        let restored = view.layout.clone().unwrap();
        assert_eq!(
            restored.regions.primary_sidebar.views,
            vec![
                WorkbenchViewId::WorkspaceExplorer,
                WorkbenchViewId::ActiveTabOutline
            ]
        );
        assert_eq!(
            restored.regions.bottom_panel.views,
            vec![
                WorkbenchViewId::Preview,
                WorkbenchViewId::PhysicalEntries,
                WorkbenchViewId::SelectedBytes,
                WorkbenchViewId::RunResult
            ]
        );
        assert_eq!(restored.regions.bottom_panel.requested_size, 274);
        assert_eq!(restored.view_sizes, WorkbenchViewSizes::default());
        assert_eq!(
            view.presentation
                .get("parquet.quick-look.metric")
                .map(String::as_str),
            Some("records")
        );
        // Reading is not writing: the file stays as schema 1 until a change.
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(file(directory.path())).unwrap())
                .unwrap(),
            legacy
        );

        let mut resized = restored;
        resized.view_sizes.workspace_explorer = Some(300);
        assert!(store.remember_layout(resized.clone()).unwrap());
        let written: serde_json::Value =
            serde_json::from_slice(&fs::read(file(directory.path())).unwrap()).unwrap();
        assert_eq!(
            written["schemaVersion"],
            serde_json::json!(CURRENT_SCHEMA_VERSION)
        );
        assert_eq!(
            written["layout"]["viewSizes"],
            serde_json::json!({ "workspaceExplorer": 300 })
        );
        assert_eq!(
            written["presentation"],
            serde_json::json!({ "parquet.quick-look.metric": "records" })
        );
        let reopened = WorkbenchStateStore::open(directory.path()).unwrap();
        assert_eq!(reopened.startup(), WorkbenchStateStartup::Restored);
        assert_eq!(reopened.view().layout, Some(resized));
    }

    /// ADR-0174's schema 2 document, as the build before ADR-0178 wrote it.
    fn schema_2_document(layout: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "format": DOCUMENT_FORMAT,
            "schemaVersion": 2,
            "layout": layout,
            "presentation": { "workbench.bytes.base": "binary" },
        })
    }

    fn schema_2_layout(
        bottom: &[&str],
        secondary: &[&str],
        collapsed: &[&str],
        sizes: serde_json::Value,
    ) -> serde_json::Value {
        serde_json::json!({
            "regions": {
                "primarySidebar": {
                    "views": ["workspaceExplorer", "activeTabOutline"],
                    "activeViewId": "workspaceExplorer",
                    "visible": true,
                    "requestedSize": 280,
                },
                "secondarySidebar": {
                    "views": secondary,
                    "activeViewId": secondary.first(),
                    "visible": true,
                    "requestedSize": 360,
                },
                "bottomPanel": {
                    "views": bottom,
                    "activeViewId": bottom.first(),
                    "visible": false,
                    "requestedSize": 240,
                },
            },
            "collapsedViews": collapsed,
            "viewSizes": sizes,
            "panelPosition": "bottom",
            "panelAlignment": "center",
            "panelCrossSize": 320,
            "panelMaximized": false,
        })
    }

    /// A schema 2 document keeps every placement, size and choice the reader
    /// made; the Selected bytes Tool joins whichever Region holds Physical
    /// entries, right after it, neither collapsed nor sized; and the next
    /// write rewrites the document as the current schema.
    #[test]
    fn a_schema_2_document_gains_the_selected_bytes_tool_beside_physical_entries() {
        use WorkbenchViewId::*;
        for (bottom, secondary, expected_bottom, expected_secondary) in [
            (
                vec!["preview", "physicalEntries", "runResult"],
                vec!["properties"],
                vec![Preview, PhysicalEntries, SelectedBytes, RunResult],
                vec![Properties],
            ),
            (
                vec!["runResult", "preview"],
                vec!["physicalEntries", "properties"],
                vec![RunResult, Preview],
                vec![PhysicalEntries, SelectedBytes, Properties],
            ),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let legacy = schema_2_document(schema_2_layout(
                &bottom,
                &secondary,
                &["physicalEntries"],
                serde_json::json!({ "physicalEntries": 140, "properties": 200 }),
            ));
            fs::write(
                file(directory.path()),
                serde_json::to_vec_pretty(&legacy).unwrap(),
            )
            .unwrap();
            let mut store = WorkbenchStateStore::open(directory.path()).unwrap();
            assert_eq!(store.startup(), WorkbenchStateStartup::Restored);
            let view = store.view();
            let restored = view.layout.clone().unwrap();
            assert_eq!(restored.regions.bottom_panel.views, expected_bottom);
            assert_eq!(restored.regions.secondary_sidebar.views, expected_secondary);
            assert!(!restored.regions.bottom_panel.visible);
            assert_eq!(restored.regions.bottom_panel.requested_size, 240);
            assert_eq!(restored.collapsed_views, vec![PhysicalEntries]);
            assert_eq!(restored.view_sizes.physical_entries, Some(140));
            assert_eq!(restored.view_sizes.selected_bytes, None);
            assert_eq!(restored.panel_alignment, WorkbenchPanelAlignment::Center);
            assert_eq!(
                view.presentation
                    .get("workbench.bytes.base")
                    .map(String::as_str),
                Some("binary")
            );
            // Reading is not writing: the file stays as schema 2 until a change.
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(
                    &fs::read(file(directory.path())).unwrap()
                )
                .unwrap(),
                legacy
            );
            assert!(
                store
                    .remember_presentation_choice("workbench.bytes.offsets", Some("file"))
                    .unwrap()
            );
            let written: serde_json::Value =
                serde_json::from_slice(&fs::read(file(directory.path())).unwrap()).unwrap();
            assert_eq!(
                written["schemaVersion"],
                serde_json::json!(CURRENT_SCHEMA_VERSION)
            );
            let reopened = WorkbenchStateStore::open(directory.path()).unwrap();
            assert_eq!(reopened.startup(), WorkbenchStateStartup::Restored);
            assert_eq!(reopened.view().layout, Some(restored));
        }
    }

    #[test]
    fn a_schema_2_document_that_names_the_selected_bytes_tool_is_damaged() {
        let standard = ["preview", "physicalEntries", "runResult"];
        for layout in [
            schema_2_layout(
                &["preview", "physicalEntries", "selectedBytes", "runResult"],
                &["properties"],
                &[],
                serde_json::json!({}),
            ),
            schema_2_layout(
                &standard,
                &["properties"],
                &["selectedBytes"],
                serde_json::json!({}),
            ),
            schema_2_layout(
                &standard,
                &["properties"],
                &[],
                serde_json::json!({ "selectedBytes": 120 }),
            ),
        ] {
            let directory = tempfile::tempdir().unwrap();
            fs::write(
                file(directory.path()),
                serde_json::to_vec(&schema_2_document(layout)).unwrap(),
            )
            .unwrap();
            assert_eq!(
                WorkbenchStateStore::open(directory.path())
                    .unwrap()
                    .startup(),
                WorkbenchStateStartup::Discarded
            );
        }
    }

    #[test]
    fn a_schema_1_document_with_a_schema_2_field_is_damaged() {
        let directory = tempfile::tempdir().unwrap();
        let mut document = WorkbenchStateDocument::empty();
        document.layout = Some(layout());
        document.schema_version = SCHEMA_WITHOUT_VIEW_SIZES;
        fs::write(
            file(directory.path()),
            serde_json::to_vec(&document).unwrap(),
        )
        .unwrap();
        assert_eq!(
            WorkbenchStateStore::open(directory.path())
                .unwrap()
                .startup(),
            WorkbenchStateStartup::Discarded
        );
    }

    #[test]
    fn a_view_size_for_an_unknown_view_refuses_the_document() {
        let directory = tempfile::tempdir().unwrap();
        let mut document = serde_json::to_value({
            let mut document = WorkbenchStateDocument::empty();
            document.layout = Some(layout());
            document
        })
        .unwrap();
        document["layout"]["viewSizes"]["terminal"] = serde_json::json!(200);
        fs::write(
            file(directory.path()),
            serde_json::to_vec(&document).unwrap(),
        )
        .unwrap();
        assert_eq!(
            WorkbenchStateStore::open(directory.path())
                .unwrap()
                .startup(),
            WorkbenchStateStartup::Discarded
        );
    }

    #[test]
    fn an_invalid_remembered_layout_discards_the_document() {
        let directory = tempfile::tempdir().unwrap();
        let mut document = WorkbenchStateDocument::empty();
        let mut invalid = layout();
        invalid.regions.secondary_sidebar.views.clear();
        invalid.regions.secondary_sidebar.active_view_id = None;
        document.layout = Some(invalid);
        fs::write(
            file(directory.path()),
            serde_json::to_vec(&document).unwrap(),
        )
        .unwrap();
        let store = WorkbenchStateStore::open(directory.path()).unwrap();
        assert_eq!(store.startup(), WorkbenchStateStartup::Discarded);
    }

    #[test]
    fn a_newer_document_is_neither_read_nor_overwritten() {
        let directory = tempfile::tempdir().unwrap();
        let newer = br#"{"format":"prisena.workbench-state","schemaVersion":4,"future":{}}"#;
        fs::write(file(directory.path()), newer).unwrap();
        let mut store = WorkbenchStateStore::open(directory.path()).unwrap();
        assert_eq!(store.startup(), WorkbenchStateStartup::Newer);
        assert_eq!(store.view().layout, None);
        assert!(matches!(
            store.remember_layout(layout()),
            Err(WorkbenchStateError::NewerDocument)
        ));
        assert!(matches!(
            store.remember_presentation_choice("workbench.plan-map.zoom", Some("90")),
            Err(WorkbenchStateError::NewerDocument)
        ));
        assert_eq!(fs::read(file(directory.path())).unwrap(), newer);
    }

    #[test]
    fn an_oversized_or_linked_document_is_never_read() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(
            file(directory.path()),
            vec![b' '; (MAX_DOCUMENT_BYTES + 1) as usize],
        )
        .unwrap();
        assert_eq!(
            WorkbenchStateStore::open(directory.path())
                .unwrap()
                .startup(),
            WorkbenchStateStartup::Discarded
        );

        let linked = tempfile::tempdir().unwrap();
        let target = linked.path().join("elsewhere.json");
        let mut document = WorkbenchStateDocument::empty();
        document.layout = Some(layout());
        fs::write(&target, serde_json::to_vec(&document).unwrap()).unwrap();
        symlink(&target, file(linked.path())).unwrap();
        let mut store = WorkbenchStateStore::open(linked.path()).unwrap();
        assert_eq!(store.startup(), WorkbenchStateStartup::Discarded);
        // The next write replaces the link itself, never its target.
        store
            .remember_presentation_choice("workbench.plan-map.zoom", Some("90"))
            .unwrap();
        assert!(
            !fs::symlink_metadata(file(linked.path()))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            fs::read(&target).unwrap(),
            serde_json::to_vec(&document).unwrap()
        );
    }

    #[test]
    fn the_document_serializes_its_absent_parts_away() {
        let document = WorkbenchStateDocument::empty();
        assert_eq!(
            serde_json::to_value(&document).unwrap(),
            serde_json::json!({ "format": DOCUMENT_FORMAT, "schemaVersion": 3 })
        );
        // A View the reader never sized is absent, not zero.
        assert_eq!(
            serde_json::to_value(layout().view_sizes).unwrap(),
            serde_json::json!({ "activeTabOutline": 412, "properties": 188 })
        );
        assert_eq!(
            serde_json::to_value(WorkbenchViewSizes::default()).unwrap(),
            serde_json::json!({})
        );
        let view = WorkbenchStateView {
            layout: None,
            presentation: BTreeMap::new(),
        };
        assert_eq!(
            serde_json::to_value(&view).unwrap(),
            serde_json::json!({ "layout": null, "presentation": {} })
        );
    }
}
