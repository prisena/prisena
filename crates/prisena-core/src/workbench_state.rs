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
//! nothing is written over it.
//!
//! Schema 5 adds the Run Results and Plan operator Tool Views, placed in the
//! bottom Panel and Secondary Side Bar respectively when reading an older
//! document. Existing placement, sizes, collapse and presentation are kept.
//! A document of an earlier schema is read as schema 5, and the next write
//! replaces it as one. The earlier migrations still apply:
//!
//! - schema 1 (ADR-0173, before stacked Views had sizes) and schema 2
//!   (ADR-0174, before the Selected bytes Tool) gain that Tool beside Physical
//!   entries, as ADR-0178 reads them;
//! - schemas 1 to 3 lose `runResult` from its Region, every other placement,
//!   size, collapsed View and presentation choice kept, and the Run Result
//!   context rail's choice is dropped. Where it was a Region's active View,
//!   the Region's first remaining View becomes active.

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
const CURRENT_SCHEMA_VERSION: u64 = 5;
/// ADR-0182's schema, before Results and Plan operator became Tool Views.
const SCHEMA_WITHOUT_RUN_TOOLS: u64 = 4;
/// ADR-0173's first schema, before stacked Views had sizes.
const SCHEMA_WITHOUT_VIEW_SIZES: u64 = 1;
/// ADR-0174's schema, before the Selected bytes Tool (ADR-0178).
const SCHEMA_WITHOUT_SELECTED_BYTES: u64 = 2;
/// ADR-0178's schema, whose closed View set still held the Run Result Tool.
const SCHEMA_WITH_RUN_RESULT: u64 = 3;
/// The Run Result Tool's remembered context rail (ADR-0173 decision 5), which
/// left with the Tool (ADR-0182).
const RUN_RESULT_CONTEXT_CHOICE: &str = "workbench.run-result.context";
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
const WORKBENCH_VIEW_COUNT: usize = 8;

const PRESENTATION_KEY_PATTERN: &str = r"^[a-z][a-z0-9]*\.[A-Za-z0-9.-]+$";
const PRESENTATION_CHOICE_PATTERN: &str = r"^[A-Za-z0-9][A-Za-z0-9._-]*$";

/// One Tool View the Workbench owns: the closed set of eight.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkbenchViewId {
    WorkspaceExplorer,
    ActiveTabOutline,
    Properties,
    Preview,
    PhysicalEntries,
    SelectedBytes,
    RunResults,
    PlanOperator,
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
            Self::RunResults => 6,
            Self::PlanOperator => 7,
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
    #[schemars(length(max = 8))]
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
    pub run_results: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = "MAX_LAYOUT_SIZE"))]
    pub plan_operator: Option<u32>,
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
            self.run_results,
            self.plan_operator,
        ]
    }
}

/// The Tool Dock layout one Workspace window requests: the frontend's
/// `WorkbenchLayoutState`, defined here because it now crosses the boundary.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkbenchLayoutState {
    pub regions: WorkbenchLayoutRegions,
    #[schemars(length(max = 8))]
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

impl WorkbenchLayoutState {
    /// The two Run Tools join the default Regions without rearranging any
    /// remembered Tool. An older schema could not name either one, including
    /// a size, collapse or active-View reference to it.
    fn with_run_tools(mut self) -> Option<Self> {
        let is_run_tool = |view: &WorkbenchViewId| {
            matches!(
                view,
                WorkbenchViewId::RunResults | WorkbenchViewId::PlanOperator
            )
        };
        let regions = [
            &self.regions.primary_sidebar,
            &self.regions.secondary_sidebar,
            &self.regions.bottom_panel,
        ];
        if regions.iter().any(|region| {
            region.views.iter().any(is_run_tool)
                || region.active_view_id.as_ref().is_some_and(is_run_tool)
        }) || self.collapsed_views.iter().any(is_run_tool)
            || self.view_sizes.run_results.is_some()
            || self.view_sizes.plan_operator.is_some()
        {
            return None;
        }
        // Refuse a damaged older layout before adding its new Views.
        let mut previous = [0usize; WORKBENCH_VIEW_COUNT - 2];
        for view in regions.iter().flat_map(|region| region.views.iter()) {
            previous[view.index()] += 1;
        }
        if previous.iter().any(|count| *count != 1) {
            return None;
        }
        for (region, view) in [
            (&mut self.regions.bottom_panel, WorkbenchViewId::RunResults),
            (
                &mut self.regions.secondary_sidebar,
                WorkbenchViewId::PlanOperator,
            ),
        ] {
            if region.views.is_empty() {
                region.active_view_id = Some(view);
            }
            region.views.push(view);
        }
        Some(self)
    }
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
}

/// One Tool View of schemas 1 to 3, whose closed set still held the Run
/// Result Tool (ADR-0182 took it out).
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
enum LegacyWorkbenchViewId {
    WorkspaceExplorer,
    ActiveTabOutline,
    Properties,
    Preview,
    PhysicalEntries,
    SelectedBytes,
    RunResult,
}

impl LegacyWorkbenchViewId {
    /// The View as schema 4 names it; the Run Result Tool has no successor.
    fn current(self) -> Option<WorkbenchViewId> {
        match self {
            Self::WorkspaceExplorer => Some(WorkbenchViewId::WorkspaceExplorer),
            Self::ActiveTabOutline => Some(WorkbenchViewId::ActiveTabOutline),
            Self::Properties => Some(WorkbenchViewId::Properties),
            Self::Preview => Some(WorkbenchViewId::Preview),
            Self::PhysicalEntries => Some(WorkbenchViewId::PhysicalEntries),
            Self::SelectedBytes => Some(WorkbenchViewId::SelectedBytes),
            Self::RunResult => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyWorkbenchRegionState {
    views: Vec<LegacyWorkbenchViewId>,
    #[serde(default)]
    active_view_id: Option<LegacyWorkbenchViewId>,
    visible: bool,
    requested_size: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyWorkbenchLayoutRegions {
    primary_sidebar: LegacyWorkbenchRegionState,
    secondary_sidebar: LegacyWorkbenchRegionState,
    bottom_panel: LegacyWorkbenchRegionState,
}

impl LegacyWorkbenchLayoutRegions {
    fn all(&self) -> [&LegacyWorkbenchRegionState; 3] {
        [
            &self.primary_sidebar,
            &self.secondary_sidebar,
            &self.bottom_panel,
        ]
    }

    fn all_mut(&mut self) -> [&mut LegacyWorkbenchRegionState; 3] {
        [
            &mut self.primary_sidebar,
            &mut self.secondary_sidebar,
            &mut self.bottom_panel,
        ]
    }
}

/// Schemas 2 and 3's stacked View sizes, the Run Result Tool's among them.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyWorkbenchViewSizes {
    #[serde(default)]
    workspace_explorer: Option<u32>,
    #[serde(default)]
    active_tab_outline: Option<u32>,
    #[serde(default)]
    properties: Option<u32>,
    #[serde(default)]
    preview: Option<u32>,
    #[serde(default)]
    physical_entries: Option<u32>,
    #[serde(default)]
    selected_bytes: Option<u32>,
    /// Admitted so the strict document reads, then dropped with its Tool.
    #[serde(default, rename = "runResult")]
    _run_result: Option<u32>,
}

/// A schema 2 or 3 layout: the current shape over the legacy View set.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyWorkbenchLayoutState {
    regions: LegacyWorkbenchLayoutRegions,
    collapsed_views: Vec<LegacyWorkbenchViewId>,
    view_sizes: LegacyWorkbenchViewSizes,
    panel_position: WorkbenchPanelPosition,
    panel_alignment: WorkbenchPanelAlignment,
    panel_cross_size: u32,
    panel_maximized: bool,
}

/// A schema 1 layout, as ADR-0173 wrote it: before stacked Views had sizes.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UnsizedLegacyWorkbenchLayoutState {
    regions: LegacyWorkbenchLayoutRegions,
    collapsed_views: Vec<LegacyWorkbenchViewId>,
    panel_position: WorkbenchPanelPosition,
    panel_alignment: WorkbenchPanelAlignment,
    panel_cross_size: u32,
    panel_maximized: bool,
}

impl From<UnsizedLegacyWorkbenchLayoutState> for LegacyWorkbenchLayoutState {
    /// The same placements; every stacked View takes its default share until
    /// the reader sizes it.
    fn from(layout: UnsizedLegacyWorkbenchLayoutState) -> Self {
        Self {
            regions: layout.regions,
            collapsed_views: layout.collapsed_views,
            view_sizes: LegacyWorkbenchViewSizes::default(),
            panel_position: layout.panel_position,
            panel_alignment: layout.panel_alignment,
            panel_cross_size: layout.panel_cross_size,
            panel_maximized: layout.panel_maximized,
        }
    }
}

impl LegacyWorkbenchLayoutState {
    /// A layout from before the Selected bytes Tool (ADR-0178): the Tool joins
    /// the Region that holds Physical entries, right after it, so a reader's
    /// arrangement keeps its order and the default one becomes the default
    /// again. A layout that already names the Tool was never written by a
    /// build of its schema, so it is damaged.
    fn with_selected_bytes(mut self) -> Option<Self> {
        let named = self
            .regions
            .all()
            .iter()
            .any(|region| region.views.contains(&LegacyWorkbenchViewId::SelectedBytes))
            || self
                .collapsed_views
                .contains(&LegacyWorkbenchViewId::SelectedBytes)
            || self.view_sizes.selected_bytes.is_some();
        if named {
            return None;
        }
        // A layout without Physical entries is refused by its validation,
        // which this leaves to judge it.
        for region in self.regions.all_mut() {
            if let Some(position) = region
                .views
                .iter()
                .position(|view| *view == LegacyWorkbenchViewId::PhysicalEntries)
            {
                region
                    .views
                    .insert(position + 1, LegacyWorkbenchViewId::SelectedBytes);
                break;
            }
        }
        Some(self)
    }

    /// The layout without the Run Result Tool (ADR-0182): it leaves its
    /// Region, its collapse and its size, and where it was its Region's
    /// active View the Region's first remaining View becomes active. Every
    /// other placement, size and collapse is kept. Every schema before 4
    /// placed the Tool exactly once; a layout that does not was never written
    /// by a build of its schema, so it is damaged.
    fn without_run_result(self) -> Option<WorkbenchLayoutState> {
        let placed: usize = self
            .regions
            .all()
            .iter()
            .map(|region| {
                region
                    .views
                    .iter()
                    .filter(|view| **view == LegacyWorkbenchViewId::RunResult)
                    .count()
            })
            .sum();
        if placed != 1 {
            return None;
        }
        let LegacyWorkbenchLayoutRegions {
            primary_sidebar,
            secondary_sidebar,
            bottom_panel,
        } = self.regions;
        Some(WorkbenchLayoutState {
            regions: WorkbenchLayoutRegions {
                primary_sidebar: region_without_run_result(primary_sidebar),
                secondary_sidebar: region_without_run_result(secondary_sidebar),
                bottom_panel: region_without_run_result(bottom_panel),
            },
            collapsed_views: self
                .collapsed_views
                .into_iter()
                .filter_map(LegacyWorkbenchViewId::current)
                .collect(),
            view_sizes: WorkbenchViewSizes {
                workspace_explorer: self.view_sizes.workspace_explorer,
                active_tab_outline: self.view_sizes.active_tab_outline,
                properties: self.view_sizes.properties,
                preview: self.view_sizes.preview,
                physical_entries: self.view_sizes.physical_entries,
                selected_bytes: self.view_sizes.selected_bytes,
                run_results: None,
                plan_operator: None,
            },
            panel_position: self.panel_position,
            panel_alignment: self.panel_alignment,
            panel_cross_size: self.panel_cross_size,
            panel_maximized: self.panel_maximized,
        })
    }
}

/// One Region without the Run Result Tool. Its active View stays where it is
/// a remaining View, and falls to the first remaining one where it was the
/// Run Result Tool, so a Region the reader left showing a Tool shows one.
fn region_without_run_result(region: LegacyWorkbenchRegionState) -> WorkbenchRegionState {
    let views: Vec<WorkbenchViewId> = region
        .views
        .iter()
        .copied()
        .filter_map(LegacyWorkbenchViewId::current)
        .collect();
    let active_view_id = match region.active_view_id {
        None => None,
        Some(LegacyWorkbenchViewId::RunResult) => views.first().copied(),
        // A View of another Region stays named, so validation refuses it.
        Some(active) => active.current(),
    };
    WorkbenchRegionState {
        views,
        active_view_id,
        visible: region.visible,
        requested_size: region.requested_size,
    }
}

/// A document of schema 1, 2 or 3: the same document over the legacy View
/// set and, for schema 1, a layout without stacked View sizes.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyWorkbenchStateDocument<Layout> {
    format: String,
    /// Already probed; named so the strict document admits it.
    #[serde(rename = "schemaVersion")]
    _schema_version: u64,
    #[serde(default = "Option::default")]
    layout: Option<Layout>,
    #[serde(default)]
    presentation: BTreeMap<String, String>,
}

impl<Layout> LegacyWorkbenchStateDocument<Layout>
where
    Layout: Into<LegacyWorkbenchLayoutState>,
{
    /// The document as schema 4 reads it (ADR-0182): a schema 1 or 2 layout
    /// first gains the Selected bytes Tool as ADR-0178 reads it, then every
    /// legacy layout loses the Run Result Tool, and the Run Result context
    /// rail's remembered choice goes with it. Every other choice is kept.
    fn into_current(self, gains_selected_bytes: bool) -> Option<WorkbenchStateDocument> {
        let layout = match self.layout {
            None => None,
            Some(layout) => {
                let layout: LegacyWorkbenchLayoutState = layout.into();
                let layout = if gains_selected_bytes {
                    layout.with_selected_bytes()?
                } else {
                    layout
                };
                Some(layout.without_run_result()?.with_run_tools()?)
            }
        };
        let mut presentation = self.presentation;
        presentation.remove(RUN_RESULT_CONTEXT_CHOICE);
        Some(WorkbenchStateDocument {
            format: self.format,
            schema_version: CURRENT_SCHEMA_VERSION,
            layout,
            presentation,
        })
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
        SCHEMA_WITHOUT_RUN_TOOLS => serde_json::from_slice::<WorkbenchStateDocument>(bytes)
            .ok()
            .and_then(|mut document| {
                document.layout = match document.layout {
                    Some(layout) => Some(layout.with_run_tools()?),
                    None => None,
                };
                document.schema_version = CURRENT_SCHEMA_VERSION;
                Some(document)
            }),
        SCHEMA_WITH_RUN_RESULT => serde_json::from_slice::<
            LegacyWorkbenchStateDocument<LegacyWorkbenchLayoutState>,
        >(bytes)
        .ok()
        .and_then(|legacy| legacy.into_current(false)),
        SCHEMA_WITHOUT_SELECTED_BYTES => serde_json::from_slice::<
            LegacyWorkbenchStateDocument<LegacyWorkbenchLayoutState>,
        >(bytes)
        .ok()
        .and_then(|legacy| legacy.into_current(true)),
        SCHEMA_WITHOUT_VIEW_SIZES => serde_json::from_slice::<
            LegacyWorkbenchStateDocument<UnsizedLegacyWorkbenchLayoutState>,
        >(bytes)
        .ok()
        .and_then(|legacy| legacy.into_current(true)),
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
                    &[ActiveTabOutline, Properties, PlanOperator],
                    Some(ActiveTabOutline),
                    360,
                ),
                bottom_panel: region(
                    &[Preview, PhysicalEntries, SelectedBytes, RunResults],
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
            .retain(|view| *view != SelectedBytes);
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
        huge_view.view_sizes.selected_bytes = Some(MAX_LAYOUT_SIZE + 1);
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
            br#"{"format":"prisena.workbench-state","schemaVersion":4,"extra":true}"#,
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
    /// default shares, the Selected bytes Tool joins Physical entries, the Run
    /// Result Tool leaves (ADR-0182), and the next write rewrites it as the
    /// current schema.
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
            "presentation": {
                "parquet.quick-look.metric": "records",
                "workbench.run-result.context": "off",
            },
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
                WorkbenchViewId::RunResults,
            ]
        );
        assert_eq!(
            restored.regions.bottom_panel.active_view_id,
            Some(WorkbenchViewId::Preview)
        );
        assert_eq!(restored.regions.bottom_panel.requested_size, 274);
        assert_eq!(restored.view_sizes, WorkbenchViewSizes::default());
        // The Run Result rail's choice left with its Tool; every other stays.
        assert_eq!(
            view.presentation,
            BTreeMap::from([("parquet.quick-look.metric".to_owned(), "records".to_owned())])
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

    /// A schema 2 or 3 document, as the builds before ADR-0178 and ADR-0182
    /// wrote it.
    fn legacy_document(
        schema: u64,
        layout: serde_json::Value,
        presentation: serde_json::Value,
    ) -> serde_json::Value {
        serde_json::json!({
            "format": DOCUMENT_FORMAT,
            "schemaVersion": schema,
            "layout": layout,
            "presentation": presentation,
        })
    }

    /// ADR-0174's schema 2 document, as the build before ADR-0178 wrote it.
    fn schema_2_document(layout: serde_json::Value) -> serde_json::Value {
        legacy_document(
            SCHEMA_WITHOUT_SELECTED_BYTES,
            layout,
            serde_json::json!({ "workbench.bytes.base": "binary" }),
        )
    }

    fn schema_2_layout(
        bottom: &[&str],
        secondary: &[&str],
        collapsed: &[&str],
        sizes: serde_json::Value,
    ) -> serde_json::Value {
        legacy_layout(
            &["workspaceExplorer", "activeTabOutline"],
            secondary,
            bottom,
            collapsed,
            sizes,
        )
    }

    /// A sized legacy layout; each Region's first View is its active one.
    fn legacy_layout(
        primary: &[&str],
        secondary: &[&str],
        bottom: &[&str],
        collapsed: &[&str],
        sizes: serde_json::Value,
    ) -> serde_json::Value {
        serde_json::json!({
            "regions": {
                "primarySidebar": {
                    "views": primary,
                    "activeViewId": primary.first(),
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

    /// Write `document` and open the store over it.
    fn restored_from(document: &serde_json::Value) -> (tempfile::TempDir, WorkbenchStateStore) {
        let directory = tempfile::tempdir().unwrap();
        fs::write(
            file(directory.path()),
            serde_json::to_vec_pretty(document).unwrap(),
        )
        .unwrap();
        let store = WorkbenchStateStore::open(directory.path()).unwrap();
        (directory, store)
    }

    /// A schema 2 document keeps every placement, size and choice the reader
    /// made; the Selected bytes Tool joins whichever Region holds Physical
    /// entries, right after it, neither collapsed nor sized; the Run Result
    /// Tool leaves its Region; and the next write rewrites the document as the
    /// current schema.
    #[test]
    fn a_schema_2_document_gains_the_selected_bytes_tool_beside_physical_entries() {
        use WorkbenchViewId::*;
        for (bottom, secondary, expected_bottom, expected_secondary, expected_active) in [
            (
                vec!["preview", "physicalEntries", "runResult"],
                vec!["properties"],
                vec![Preview, PhysicalEntries, SelectedBytes, RunResults],
                vec![Properties, PlanOperator],
                Some(Preview),
            ),
            (
                vec!["runResult", "preview"],
                vec!["physicalEntries", "properties"],
                vec![Preview, RunResults],
                vec![PhysicalEntries, SelectedBytes, Properties, PlanOperator],
                // The Run Result Tool was the Panel's active View.
                Some(Preview),
            ),
        ] {
            let legacy = schema_2_document(schema_2_layout(
                &bottom,
                &secondary,
                &["physicalEntries"],
                serde_json::json!({ "physicalEntries": 140, "properties": 200 }),
            ));
            let (directory, mut store) = restored_from(&legacy);
            assert_eq!(store.startup(), WorkbenchStateStartup::Restored);
            let view = store.view();
            let restored = view.layout.clone().unwrap();
            assert_eq!(restored.regions.bottom_panel.views, expected_bottom);
            assert_eq!(
                restored.regions.bottom_panel.active_view_id,
                expected_active
            );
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

    /// ADR-0182: a schema 3 document is read as schema 4. The Run Result Tool
    /// leaves its Region, its collapse and its size; every other placement,
    /// size, collapsed View and presentation choice stays; the Run Result
    /// context rail's choice is dropped; and the next write replaces the
    /// document as schema 4.
    #[test]
    fn a_schema_3_document_loses_the_run_result_tool_and_keeps_the_rest() {
        use WorkbenchViewId::*;
        let legacy = legacy_document(
            SCHEMA_WITH_RUN_RESULT,
            legacy_layout(
                &["workspaceExplorer", "activeTabOutline"],
                &["properties"],
                &["preview", "physicalEntries", "selectedBytes", "runResult"],
                &["runResult", "physicalEntries"],
                serde_json::json!({ "activeTabOutline": 412, "runResult": 300 }),
            ),
            serde_json::json!({
                "parquet.quick-look.metric": "records",
                "workbench.plan.representation": "raw",
                "workbench.run-result.context": "off",
            }),
        );
        let (directory, mut store) = restored_from(&legacy);
        assert_eq!(store.startup(), WorkbenchStateStartup::Restored);
        let view = store.view();
        let restored = view.layout.clone().unwrap();
        assert_eq!(
            restored.regions.bottom_panel.views,
            vec![Preview, PhysicalEntries, SelectedBytes, RunResults]
        );
        assert_eq!(restored.regions.bottom_panel.active_view_id, Some(Preview));
        assert!(!restored.regions.bottom_panel.visible);
        assert_eq!(restored.regions.bottom_panel.requested_size, 240);
        assert_eq!(
            restored.regions.primary_sidebar.views,
            vec![WorkspaceExplorer, ActiveTabOutline]
        );
        assert_eq!(
            restored.regions.secondary_sidebar.views,
            vec![Properties, PlanOperator]
        );
        assert_eq!(restored.collapsed_views, vec![PhysicalEntries]);
        assert_eq!(
            restored.view_sizes,
            WorkbenchViewSizes {
                active_tab_outline: Some(412),
                ..WorkbenchViewSizes::default()
            }
        );
        assert_eq!(restored.panel_alignment, WorkbenchPanelAlignment::Center);
        assert_eq!(restored.panel_cross_size, 320);
        assert_eq!(
            view.presentation,
            BTreeMap::from([
                ("parquet.quick-look.metric".to_owned(), "records".to_owned()),
                ("workbench.plan.representation".to_owned(), "raw".to_owned()),
            ])
        );
        // Reading is not writing: the file stays as schema 3 until a change.
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(file(directory.path())).unwrap())
                .unwrap(),
            legacy
        );

        let mut resized = restored;
        resized.view_sizes.properties = Some(220);
        assert!(store.remember_layout(resized.clone()).unwrap());
        let written: serde_json::Value =
            serde_json::from_slice(&fs::read(file(directory.path())).unwrap()).unwrap();
        assert_eq!(
            written["schemaVersion"],
            serde_json::json!(CURRENT_SCHEMA_VERSION)
        );
        assert_eq!(
            written["layout"]["regions"]["bottomPanel"]["views"],
            serde_json::json!(["preview", "physicalEntries", "selectedBytes", "runResults"])
        );
        assert_eq!(
            written["layout"]["viewSizes"],
            serde_json::json!({ "activeTabOutline": 412, "properties": 220 })
        );
        assert_eq!(
            written["presentation"],
            serde_json::json!({
                "parquet.quick-look.metric": "records",
                "workbench.plan.representation": "raw",
            })
        );
        let reopened = WorkbenchStateStore::open(directory.path()).unwrap();
        assert_eq!(reopened.startup(), WorkbenchStateStartup::Restored);
        assert_eq!(reopened.view().layout, Some(resized));
    }

    /// Where the Run Result Tool was a Region's active View, the Region's
    /// first remaining View becomes active; a Region it held alone is left
    /// empty, with no active View, as the reader may leave one.
    #[test]
    fn the_run_result_tool_hands_its_region_to_the_first_remaining_view() {
        use WorkbenchViewId::*;
        let shared = legacy_document(
            SCHEMA_WITH_RUN_RESULT,
            legacy_layout(
                &["workspaceExplorer", "activeTabOutline"],
                &["runResult", "properties", "selectedBytes"],
                &["preview", "physicalEntries"],
                &[],
                serde_json::json!({ "runResult": 180, "properties": 120 }),
            ),
            serde_json::json!({}),
        );
        let (_directory, store) = restored_from(&shared);
        assert_eq!(store.startup(), WorkbenchStateStartup::Restored);
        let secondary = store.view().layout.unwrap().regions.secondary_sidebar;
        assert_eq!(
            secondary.views,
            vec![Properties, SelectedBytes, PlanOperator]
        );
        assert_eq!(secondary.active_view_id, Some(Properties));

        let alone = legacy_document(
            SCHEMA_WITH_RUN_RESULT,
            legacy_layout(
                &["workspaceExplorer", "activeTabOutline", "properties"],
                &["preview", "physicalEntries", "selectedBytes"],
                &["runResult"],
                &[],
                serde_json::json!({}),
            ),
            serde_json::json!({}),
        );
        let (_directory, store) = restored_from(&alone);
        assert_eq!(store.startup(), WorkbenchStateStartup::Restored);
        let layout = store.view().layout.unwrap();
        assert_eq!(layout.regions.bottom_panel.views, vec![RunResults]);
        assert_eq!(layout.regions.bottom_panel.active_view_id, Some(RunResults));
        assert_eq!(
            layout.regions.secondary_sidebar.views,
            vec![Preview, PhysicalEntries, SelectedBytes, PlanOperator]
        );
    }

    /// Every schema before 4 placed the Run Result Tool exactly once, so a
    /// document of one that does not was never written by its build.
    #[test]
    fn a_legacy_document_without_exactly_one_run_result_tool_is_damaged() {
        let without = ["preview", "physicalEntries", "selectedBytes"];
        let twice = ["preview", "physicalEntries", "selectedBytes", "runResult"];
        for document in [
            legacy_document(
                SCHEMA_WITH_RUN_RESULT,
                legacy_layout(
                    &["workspaceExplorer", "activeTabOutline"],
                    &["properties"],
                    &without,
                    &[],
                    serde_json::json!({}),
                ),
                serde_json::json!({}),
            ),
            legacy_document(
                SCHEMA_WITH_RUN_RESULT,
                legacy_layout(
                    &["workspaceExplorer", "activeTabOutline", "runResult"],
                    &["properties"],
                    &twice,
                    &[],
                    serde_json::json!({}),
                ),
                serde_json::json!({}),
            ),
            schema_2_document(schema_2_layout(
                &["preview", "physicalEntries"],
                &["properties"],
                &[],
                serde_json::json!({}),
            )),
        ] {
            let (_directory, store) = restored_from(&document);
            assert_eq!(store.startup(), WorkbenchStateStartup::Discarded);
        }
    }

    /// Schema 4's closed View set has no Run Result Tool: a schema 4 document
    /// that names it is damaged, wherever it names it.
    #[test]
    fn a_schema_4_document_that_names_the_run_result_tool_is_damaged() {
        for (bottom, collapsed, sizes) in [
            (
                vec!["preview", "physicalEntries", "selectedBytes", "runResult"],
                vec![],
                serde_json::json!({}),
            ),
            (
                vec!["preview", "physicalEntries", "selectedBytes"],
                vec!["runResult"],
                serde_json::json!({}),
            ),
            (
                vec!["preview", "physicalEntries", "selectedBytes"],
                vec![],
                serde_json::json!({ "runResult": 120 }),
            ),
        ] {
            let document = legacy_document(
                SCHEMA_WITHOUT_RUN_TOOLS,
                legacy_layout(
                    &["workspaceExplorer", "activeTabOutline"],
                    &["properties"],
                    &bottom,
                    &collapsed,
                    sizes,
                ),
                serde_json::json!({}),
            );
            let (_directory, store) = restored_from(&document);
            assert_eq!(store.startup(), WorkbenchStateStartup::Discarded);
        }
        // The same layout without it is schema 4's own.
        let current = legacy_document(
            SCHEMA_WITHOUT_RUN_TOOLS,
            legacy_layout(
                &["workspaceExplorer", "activeTabOutline"],
                &["properties"],
                &["preview", "physicalEntries", "selectedBytes"],
                &[],
                serde_json::json!({}),
            ),
            serde_json::json!({}),
        );
        let (_directory, store) = restored_from(&current);
        assert_eq!(store.startup(), WorkbenchStateStartup::Restored);
    }

    #[test]
    fn a_schema_4_document_adds_run_tools_without_rearranging_the_remembered_tools() {
        use WorkbenchViewId::*;
        let previous = legacy_document(
            SCHEMA_WITHOUT_RUN_TOOLS,
            legacy_layout(
                &["workspaceExplorer", "activeTabOutline", "properties"],
                &[],
                &["preview", "physicalEntries", "selectedBytes"],
                &["properties", "physicalEntries"],
                serde_json::json!({ "properties": 340, "physicalEntries": 180 }),
            ),
            serde_json::json!({ "workbench.plan.representation": "raw" }),
        );
        let (directory, mut store) = restored_from(&previous);
        assert_eq!(store.startup(), WorkbenchStateStartup::Restored);
        let restored = store.view().layout.unwrap();
        assert_eq!(
            restored.regions.primary_sidebar.views,
            vec![WorkspaceExplorer, ActiveTabOutline, Properties]
        );
        assert_eq!(restored.regions.secondary_sidebar.views, vec![PlanOperator]);
        assert_eq!(
            restored.regions.secondary_sidebar.active_view_id,
            Some(PlanOperator)
        );
        assert_eq!(
            restored.regions.bottom_panel.views,
            vec![Preview, PhysicalEntries, SelectedBytes, RunResults]
        );
        assert_eq!(restored.regions.bottom_panel.active_view_id, Some(Preview));
        assert!(!restored.regions.bottom_panel.visible);
        assert_eq!(restored.collapsed_views, vec![Properties, PhysicalEntries]);
        assert_eq!(restored.view_sizes.properties, Some(340));
        assert_eq!(restored.view_sizes.physical_entries, Some(180));
        assert_eq!(restored.view_sizes.run_results, None);
        assert_eq!(restored.view_sizes.plan_operator, None);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(file(directory.path())).unwrap())
                .unwrap(),
            previous
        );
        let mut resized = restored;
        resized.view_sizes.plan_operator = Some(280);
        assert!(store.remember_layout(resized.clone()).unwrap());
        let written: serde_json::Value =
            serde_json::from_slice(&fs::read(file(directory.path())).unwrap()).unwrap();
        assert_eq!(
            written["schemaVersion"],
            serde_json::json!(CURRENT_SCHEMA_VERSION)
        );
        assert_eq!(written["presentation"], previous["presentation"]);
        let reopened = WorkbenchStateStore::open(directory.path()).unwrap();
        assert_eq!(reopened.startup(), WorkbenchStateStartup::Restored);
        assert_eq!(reopened.view().layout, Some(resized));
    }

    #[test]
    fn an_older_document_cannot_predeclare_a_new_run_tool() {
        for view in ["runResults", "planOperator"] {
            let base = legacy_layout(
                &["workspaceExplorer", "activeTabOutline"],
                &["properties"],
                &["preview", "physicalEntries", "selectedBytes"],
                &[],
                serde_json::json!({}),
            );
            let mut placed = base.clone();
            placed["regions"]["bottomPanel"]["views"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!(view));
            let mut active = base.clone();
            active["regions"]["secondarySidebar"]["activeViewId"] = serde_json::json!(view);
            let mut collapsed = base.clone();
            collapsed["collapsedViews"] = serde_json::json!([view]);
            let mut sized = base;
            sized["viewSizes"][view] = serde_json::json!(180);
            for candidate in [placed, active, collapsed, sized] {
                let document =
                    legacy_document(SCHEMA_WITHOUT_RUN_TOOLS, candidate, serde_json::json!({}));
                let (_directory, store) = restored_from(&document);
                assert_eq!(store.startup(), WorkbenchStateStartup::Discarded);
            }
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
        let newer = br#"{"format":"prisena.workbench-state","schemaVersion":6,"future":{}}"#;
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
            serde_json::json!({ "format": DOCUMENT_FORMAT, "schemaVersion": CURRENT_SCHEMA_VERSION })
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
