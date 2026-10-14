/**
 * The curated reading of the token sheets: which tokens belong together, what
 * each one is for, and how the page should draw it.
 *
 * Only names and words live here. Every value is read back from the browser's
 * cascade at load, so this file cannot restate a colour wrongly; what it can
 * do is forget a token or keep a name the sheets no longer declare, and the
 * page reports both (the drift summary in the top bar and the Token reference).
 */

/** How a colour token is drawn: a filled chip, a text sample, or a rule. */
export type SwatchKind = "fill" | "text" | "border";

export interface TokenNote {
  readonly name: string;
  readonly role: string;
}

export interface ColorGroup {
  readonly id: string;
  readonly title: string;
  readonly lede: string;
  readonly kind: SwatchKind;
  /** An ordered scale reads left to right as one ramp rather than as a set. */
  readonly ramp?: boolean;
  readonly tokens: readonly TokenNote[];
}

export interface ColorFamily {
  readonly id: string;
  readonly title: string;
  readonly lede: string;
  readonly groups: readonly ColorGroup[];
}

const note = (name: string, role: string): TokenNote => ({ name, role });

export const COLOR_FAMILIES: readonly ColorFamily[] = [
  {
    id: "color-planes",
    title: "Surfaces",
    lede:
      "Four role planes (ADR-0031) carry the whole Shell: the backdrop holds chrome and the gutters between floating cards, the Editor plane holds dense evidence, the Tool plane holds Explorer and docked Tools, and the Action plane is reserved for transient menus and pickers. Everything else is an alias or a wash over one of them.",
    groups: [
      {
        id: "planes",
        title: "Role planes",
        lede: "Opaque planes. A card's top edge is the only seam between the title bar and the content beneath it.",
        kind: "fill",
        tokens: [
          note("--surface-backdrop", "Shell backdrop: the title-bar row and the gutters between cards. An inactive dark window repaints it."),
          note("--surface-titlebar", "Title bar. The same plane as the backdrop; no rule or shadow is drawn under it."),
          note("--surface-workbench", "Editor plane: Inspection Documents, tables and the selected Editor Tab, which joins its content."),
          note("--surface-card", "Floating card fill; an alias of the Editor plane."),
          note("--surface-tool", "Tool plane: Explorer and docked Tools."),
          note("--surface-action", "Action plane: context menus, pickers and the Quick Input."),
          note("--surface-action-header", "Header band inside an Action-plane overlay."),
        ],
      },
      {
        id: "derived-surfaces",
        title: "Derived surfaces",
        lede: "Named uses of the planes. Several are aliases, so they follow the plane they name in both themes.",
        kind: "fill",
        tokens: [
          note("--surface-canvas", "The window's own background (the body)."),
          note("--surface-sidebar", "Sidebar fill."),
          note("--surface-panel", "Panel body."),
          note("--surface-header", "Header strips; follows the Tool plane."),
          note("--surface-raised", "A raised block set into a page."),
          note("--surface-code", "Code, SQL and raw-text blocks."),
          note("--surface-table-header", "Table header row; follows the Tool plane."),
          note("--surface-table-footer", "Table footer and paging row."),
          note("--surface-console", "Console output; follows the Tool plane."),
          note("--surface-overlay", "Overlay fill; an alias of the Action plane."),
          note("--surface-overlay-strong", "Opaque overlay band."),
        ],
      },
      {
        id: "washes",
        title: "Washes",
        lede: "Translucent states laid over whatever plane is beneath. They never carry meaning on their own.",
        kind: "fill",
        tokens: [
          note("--surface-hover-neutral", "Neutral hover wash."),
          note("--surface-hover", "Hover; an alias of the neutral wash."),
          note("--surface-selection-neutral", "Neutral selection wash; also the scrollbar thumb."),
          note("--surface-row-hover", "Row hover in lists and tables."),
          note("--surface-stripe", "Zebra band for long tables — barely there by design."),
        ],
      },
    ],
  },
  {
    id: "color-text",
    title: "Text and rules",
    lede:
      "Six text steps from heading to faint, a code ink, and hairlines graded by what they separate. Ratios are measured live against the Editor and Tool planes of each theme.",
    groups: [
      {
        id: "text",
        title: "Text",
        lede: "Faint is for decoration and disabled states only; anything a reader must read sits at muted or above.",
        kind: "text",
        tokens: [
          note("--text-heading", "Page and section headings."),
          note("--text-primary", "Body text and values."),
          note("--text-secondary", "Supporting text, inactive labels."),
          note("--text-muted", "Captions, eyebrows, units."),
          note("--text-faint", "Decoration and disabled text."),
          note("--text-code", "Code and raw text."),
          note("--titlebar-foreground", "Title-bar labels (titleBar.activeForeground)."),
          note("--on-accent", "Text on an accent fill."),
        ],
      },
      {
        id: "borders",
        title: "Borders and rules",
        lede:
          "A section opens with the strong hairline so sections read apart where the subtle one vanishes. Row, cell and definition rules are translucent so they sit on any band.",
        kind: "border",
        tokens: [
          note("--border-subtle", "Default hairline."),
          note("--border-strong", "Stronger hairline; control and input edges."),
          note("--border-section", "The rule that opens a section of a page."),
          note("--border-row", "Between table and list rows."),
          note("--border-cell", "Between table cells."),
          note("--border-definition", "Between term and definition rows."),
          note("--border-window", "Window edge."),
          note("--border-editor", "Editor-plane card edge."),
          note("--border-tool", "Tool-plane card edge."),
          note("--border-action", "Action-plane overlay edge."),
          note("--border-titlebar", "Title-bar edge; transparent in light."),
          note("--card-border", "Floating card edge."),
          note("--border-widget", "Widget edge (Quick Input, find widgets)."),
        ],
      },
    ],
  },
  {
    id: "color-accent",
    title: "Accent",
    lede:
      "Accent is reserved for focus, selection indicators and primary actions. It never stands in for status, evidence or coverage — those have their own hues, deliberately clear of it.",
    groups: [
      {
        id: "accent",
        title: "Accent",
        lede: "The focus ring is the accent itself, so focus and selection read as one colour.",
        kind: "fill",
        tokens: [
          note("--accent", "Accent; selection indicators and links to selection."),
          note("--accent-strong", "Deep accent fill."),
          note("--accent-hover", "Accent fill under the pointer."),
          note("--accent-soft", "Accent wash behind a selected item."),
          note("--accent-border", "Edge of an accent-washed item."),
          note("--accent-fg", "Text on an accent wash."),
          note("--accent-muted", "Quiet accent text."),
          note("--accent-icon-fg", "Icon ink in an accent tile."),
          note("--accent-icon-bg", "Accent tile fill."),
          note("--accent-icon-border", "Accent tile edge."),
          note("--accent-button-top", "Primary evidence-control gradient, top."),
          note("--accent-button-bottom", "Primary evidence-control gradient, bottom."),
          note("--accent-button-border", "Primary evidence-control edge."),
          note("--focus-ring", "Keyboard focus outline: 2px solid, offset 2px."),
          note("--selection-row", "Selected table row."),
        ],
      },
    ],
  },
  {
    id: "color-meaning",
    title: "Status, evidence and coverage",
    lede:
      "Colour that states a fact. Each family keeps its own hue so a reader never has to ask whether blue meant 'selected' or 'declared'. Status says how an operation went; evidence says where a fact came from; coverage says how much of a source a reading saw.",
    groups: [
      {
        id: "status",
        title: "Status",
        lede: "Each status has an ink, a readable foreground, a soft fill and a border.",
        kind: "fill",
        tokens: [
          note("--status-success", "Success ink."),
          note("--status-success-fg", "Success text."),
          note("--status-success-soft", "Success fill."),
          note("--status-success-border", "Success edge."),
          note("--status-warning", "Warning ink."),
          note("--status-warning-fg", "Warning text."),
          note("--status-warning-soft", "Warning fill."),
          note("--status-warning-border", "Warning edge."),
          note("--status-danger", "Danger ink."),
          note("--status-danger-fg", "Danger text."),
          note("--status-danger-soft", "Danger fill (an opaque band in dark)."),
          note("--status-danger-border", "Danger edge."),
          note("--status-danger-action", "A destructive action's label on a danger band."),
        ],
      },
      {
        id: "evidence",
        title: "Evidence and coverage",
        lede: "Provenance of a fact, and how much of the source a reading covered.",
        kind: "fill",
        tokens: [
          note("--evidence-observed", "Observed in the source bytes."),
          note("--evidence-authoritative", "Authoritative: the source's own statement."),
          note("--evidence-declared", "Declared by metadata, not yet observed."),
          note("--evidence-derived", "Derived by Prisena from other facts."),
          note("--evidence-suggestion", "A suggestion, not a fact."),
          note("--evidence-mock", "Browser Mock data — never native evidence."),
          note("--evidence-incomplete", "Incomplete: the reading fell short."),
          note("--coverage-fill", "Coverage bars and gauges."),
          note("--run-marker", "A Run's marker."),
          note("--generation-marker", "A generation's marker; borrows the data-file level hue."),
        ],
      },
      {
        id: "semantic-domains",
        title: "Metadata and data",
        lede: "The two halves of a file: what describes it and what it holds.",
        kind: "fill",
        tokens: [
          note("--semantic-metadata", "Metadata ink."),
          note("--semantic-metadata-fg", "Metadata text."),
          note("--semantic-metadata-soft", "Metadata fill."),
          note("--semantic-metadata-border", "Metadata edge."),
          note("--semantic-data", "Data ink."),
          note("--semantic-data-fg", "Data text."),
          note("--semantic-data-soft", "Data fill."),
          note("--semantic-data-border", "Data edge."),
        ],
      },
    ],
  },
  {
    id: "color-domain",
    title: "Domain palettes",
    lede:
      "Categorical hues for the things a data file is made of. Each palette is self-contained: a hue means something only inside its own palette, and none of them borrows accent.",
    groups: [
      {
        id: "levels",
        title: "Hierarchy levels",
        lede: "Where a fact sits in the file. Plugin-declared levels take the numbered slots in order: Parquet's Row Group, Column Chunk and Page draw 1–3.",
        kind: "fill",
        tokens: [
          note("--level-file", "File."),
          note("--level-schema", "Schema."),
          note("--level-page", "Page."),
          note("--level-manifest", "Manifest."),
          note("--level-data-file", "Data file."),
          note("--level-1", "First plugin-declared level (Parquet: Row Group)."),
          note("--level-2", "Second (Parquet: Column Chunk)."),
          note("--level-3", "Third (Parquet: Page)."),
          note("--level-4", "Fourth."),
        ],
      },
      {
        id: "types",
        title: "Data types",
        lede: "A column's type family.",
        kind: "fill",
        tokens: [
          note("--type-number", "Numbers."),
          note("--type-text", "Text."),
          note("--type-temporal", "Dates and times."),
          note("--type-boolean", "Booleans."),
          note("--type-nested", "Nested: lists, maps, structs."),
          note("--type-binary", "Binary."),
          note("--type-other", "Anything else."),
        ],
      },
      {
        id: "codecs",
        title: "Compression codecs",
        lede: "One hue per codec family.",
        kind: "fill",
        tokens: [
          note("--codec-zstd", "ZSTD."),
          note("--codec-snappy", "Snappy."),
          note("--codec-gzip", "GZIP."),
          note("--codec-brotli", "Brotli."),
          note("--codec-lz4", "LZ4."),
          note("--codec-plain", "Uncompressed."),
        ],
      },
      {
        id: "ratio",
        title: "Compression ratio",
        lede: "An ordered ramp from 'grew' to 'compressed well'. Below one is drawn in the danger hue because the codec made the data larger.",
        kind: "fill",
        ramp: true,
        tokens: [
          note("--ratio-below-one", "Ratio below 1 — the data grew."),
          note("--ratio-low", "Low."),
          note("--ratio-moderate", "Moderate."),
          note("--ratio-elevated", "Elevated."),
          note("--ratio-high", "High."),
        ],
      },
      {
        id: "bytes",
        title: "Stored byte parts",
        lede: "The parts of a Page's stored bytes (ADR-0178), clear of accent, status and coverage. Values and dictionary values never share a Page, so they share a hue.",
        kind: "fill",
        tokens: [
          note("--byte-header", "Page header."),
          note("--byte-repetition", "Repetition levels."),
          note("--byte-definition", "Definition levels."),
          note("--byte-values", "Values and dictionary values."),
          note("--byte-opaque", "Bytes Prisena does not decode."),
        ],
      },
      {
        id: "sort",
        title: "Sort direction",
        lede: "Ascending and descending, distinguishable without the arrow.",
        kind: "fill",
        tokens: [
          note("--sort-ascending", "Ascending."),
          note("--sort-descending", "Descending."),
        ],
      },
      {
        id: "plan",
        title: "Query plan",
        lede: "Operator families in the physical-plan map, plus the plan's grid and search highlight.",
        kind: "fill",
        tokens: [
          note("--plan-node-scan", "Scan."),
          note("--plan-node-filter", "Filter."),
          note("--plan-node-project", "Projection."),
          note("--plan-node-aggregate", "Aggregate."),
          note("--plan-node-sort", "Sort."),
          note("--plan-node-join", "Join."),
          note("--plan-node-exchange", "Exchange / repartition."),
          note("--plan-node-neutral", "Any other operator."),
          note("--plan-grid", "Plan grid lines."),
          note("--plan-track", "Timeline track."),
          note("--plan-search-match", "Search match."),
          note("--plan-search-match-soft", "Search match fill."),
        ],
      },
    ],
  },
  {
    id: "color-code",
    title: "Code",
    lede:
      "Two syntax palettes: structured text (JSON-like evidence, Raw plans) and SQL. A code theme chosen in Settings overrides both — switch it in the top bar to see the alternatives.",
    groups: [
      {
        id: "syntax",
        title: "Structured text",
        lede: "Keys, values and the tree's own branch lines.",
        kind: "text",
        tokens: [
          note("--syntax-key", "Keys."),
          note("--syntax-value", "Plain values."),
          note("--syntax-string", "Strings."),
          note("--syntax-number", "Numbers."),
          note("--syntax-operator", "Operators."),
          note("--syntax-punctuation", "Punctuation."),
          note("--syntax-comment", "Comments."),
          note("--syntax-branch", "Tree branch lines."),
          note("--syntax-line-number", "Line numbers."),
        ],
      },
      {
        id: "sql",
        title: "SQL",
        lede: "The SQL editor's highlighting.",
        kind: "text",
        tokens: [
          note("--sql-syntax-keyword", "Keywords."),
          note("--sql-syntax-identifier", "Identifiers."),
          note("--sql-syntax-string", "Strings."),
          note("--sql-syntax-number", "Numbers."),
          note("--sql-syntax-comment", "Comments."),
          note("--sql-syntax-operator", "Operators."),
          note("--sql-syntax-punctuation", "Punctuation."),
        ],
      },
    ],
  },
  {
    id: "color-chrome",
    title: "Workbench chrome",
    lede:
      "Colours read one-for-one from the Code-OSS 2026 Modern UI themes (2026-dark.json / 2026-light.json). The source comment beside each token names the theme colour id it carries, so a theme update is a lookup, not a judgement.",
    groups: [
      {
        id: "navigation",
        title: "Lists, tabs and the Activity rail",
        lede: "Navigation selection is neutral. Accent appears only as an indicator.",
        kind: "fill",
        tokens: [
          note("--list-active-selection-bg", "Selected row in a focused list."),
          note("--list-inactive-selection-bg", "Selected row in an unfocused list."),
          note("--list-selection-fg", "Selected row text."),
          note("--list-hover-bg", "Row hover."),
          note("--list-hover-fg", "Row hover text."),
          note("--list-highlight-fg", "Matched characters in a filtered list."),
          note("--editor-tabs-strip-bg", "Editor Tab strip."),
          note("--editor-tab-inactive-fg", "Unselected Editor Tab label."),
          note("--editor-tab-hover-bg", "Editor Tab hover: foreground at 6% over the strip."),
          note("--panel-title-inactive-fg", "Unselected Tool Tab label."),
          note("--activity-bar-fg", "Activity rail icon."),
          note("--activity-bar-inactive-fg", "Inactive Activity rail icon."),
          note("--activity-bar-active-bg", "Selected Activity rail square."),
        ],
      },
      {
        id: "title-bar",
        title: "Title bar and Command Center",
        lede: "The title bar's action toolbar and the Command Center pill.",
        kind: "fill",
        tokens: [
          note("--command-center-fg", "Command Center label."),
          note("--command-center-active-fg", "Command Center label, active."),
          note("--command-center-active-bg", "Command Center fill, active."),
          note("--command-center-border", "Command Center edge."),
          note("--command-center-active-border", "Command Center edge, active."),
          note("--toolbar-hover-bg", "Toolbar button hover."),
          note("--toolbar-active-bg", "Toolbar button pressed or checked."),
        ],
      },
      {
        id: "inputs-menus",
        title: "Inputs, menus and pickers",
        lede: "The Action plane's furniture.",
        kind: "fill",
        tokens: [
          note("--input-background", "Input fill."),
          note("--input-border", "Input edge."),
          note("--input-placeholder", "Placeholder text."),
          note("--picker-group-fg", "Picker group label."),
          note("--picker-group-border", "Picker group rule."),
          note("--quick-input-focus-bg", "Focused Quick Input row."),
          note("--quick-input-focus-fg", "Focused Quick Input row text."),
          note("--menu-fg", "Menu item text."),
          note("--menu-border", "Menu edge."),
          note("--menu-separator", "Menu separator."),
          note("--menu-selection-bg", "Menu item under the pointer or keyboard."),
          note("--menu-selection-fg", "Its text."),
          note("--menu-selection-border", "Its edge."),
          note("--menu-disabled-fg", "Disabled menu item."),
          note("--text-link", "Link."),
          note("--text-link-active", "Link, hovered or active."),
          note("--keybinding-bg", "Keybinding label fill."),
          note("--keybinding-fg", "Keybinding label text."),
          note("--keybinding-border", "Keybinding label edge."),
          note("--keybinding-bottom-border", "Keybinding label bottom edge."),
        ],
      },
      {
        id: "buttons",
        title: "Buttons and controls",
        lede:
          "Two families. The flat button.* colours belong to the Explorer welcome actions; the gradient control.* colours belong to Prisena's evidence controls. They are deliberately distinct.",
        kind: "fill",
        tokens: [
          note("--button-primary-background", "Flat primary button."),
          note("--button-primary-hover", "Flat primary button, hover."),
          note("--button-primary-foreground", "Flat primary button label."),
          note("--button-primary-border", "Flat primary button edge."),
          note("--button-primary-separator", "Split-button separator."),
          note("--button-secondary-background", "Flat secondary button (transparent in dark)."),
          note("--button-secondary-hover", "Flat secondary button, hover."),
          note("--button-secondary-foreground", "Flat secondary button label."),
          note("--button-secondary-border", "Flat secondary button edge."),
          note("--control-top", "Evidence control gradient, top."),
          note("--control-bottom", "Evidence control gradient, bottom."),
          note("--control-border", "Evidence control edge."),
          note("--control-hover", "Evidence control, hover."),
          note("--control-text", "Evidence control label."),
        ],
      },
    ],
  },
  {
    id: "color-identity",
    title: "Identity and storage marks",
    lede:
      "Compiled, not written. Each value is derived in OKLab from a seed (ADR-0099/0100): lightness moves until the mark clears 4.5:1 against the Tool plane, hue and chroma stay. The registry under design/icon-system owns them; tokens.css only aliases the format identities.",
    groups: [
      {
        id: "targets",
        title: "Format identity",
        lede: "A format's mark carries its identity colour wherever it is drawn.",
        kind: "fill",
        tokens: [
          note("--mark-target-apache-parquet", "Apache Parquet identity."),
          note("--icon-parquet", "Shell alias of the Parquet identity."),
          note("--mark-target-csv-file", "CSV identity (development plugin)."),
          note("--icon-csv-file", "Shell alias of the CSV identity."),
        ],
      },
      {
        id: "storage-marks",
        title: "Storage marks",
        lede: "One colour per storage sub-namespace (ADR-0104), not per family member.",
        kind: "fill",
        tokens: [
          note("--mark-storage-data-type-number", "Data type: number."),
          note("--mark-storage-data-type-text", "Data type: text."),
          note("--mark-storage-data-type-temporal", "Data type: temporal."),
          note("--mark-storage-data-type-boolean", "Data type: boolean."),
          note("--mark-storage-data-type-nested", "Data type: nested."),
          note("--mark-storage-data-type-binary", "Data type: binary."),
          note("--mark-storage-data-type-other", "Data type: other."),
          note("--mark-storage-value-encoding", "Value encodings."),
          note("--mark-storage-compression-codec", "Compression codecs."),
        ],
      },
    ],
  },
];

export interface ScaleGroup {
  readonly id: string;
  readonly tokens: readonly TokenNote[];
}

/** The non-colour tokens, each drawn by its own section. */
export const SCALE_GROUPS: readonly ScaleGroup[] = [
  {
    id: "type-scale",
    tokens: [
      note("--font-size-2xs", "Smallest step."),
      note("--font-size-xs", "Eyebrows, badges and dense captions."),
      note("--font-size-sm", "Secondary text, table cells, code."),
      note("--font-size-md", "Dense UI labels."),
      note("--font-size-base", "Body text: the window's base size."),
      note("--font-size-lg", "Emphasis and ledes."),
      note("--font-size-figure", "A metric strip's reading: the one number a page states at figure size."),
      note("--font-size-section", "A settings section heading (the Code-OSS group-title step)."),
      note("--font-mono", "Values, paths, code and every number that is evidence."),
    ],
  },
  {
    id: "space-scale",
    tokens: [
      note("--space-1", "Tight gaps: icon to label."),
      note("--space-2", "Default gap; also the shell gutter."),
      note("--space-3", "Group gap."),
      note("--space-4", "Block padding."),
      note("--space-5", "Section padding."),
      note("--space-6", "Large separation."),
      note("--row-height", "A list or table row."),
      note("--shell-gutter", "Space between floating cards."),
    ],
  },
  {
    id: "shell-metrics",
    tokens: [
      note("--titlebar-height", "Custom title bar."),
      note("--titlebar-control-size", "Every title-bar control's box, so they share one centre line."),
      note("--statusbar-height", "A 22px status row plus the 6px gutter beneath it."),
      note("--activitybar-width", "Activity rail action column."),
      note("--activitybar-item-size", "Activity rail item."),
      note("--activitybar-lane", "Lane the rail card sits in."),
      note("--activitybar-item-gap", "Gap between rail items."),
      note("--activitybar-gap", "Rail to Primary card: flush."),
    ],
  },
  {
    id: "radius-scale",
    tokens: [
      note("--radius-control", "Controls: inputs, rows, tabs, icon buttons."),
      note("--radius-inner", "Inner containers."),
      note("--radius-outer", "Floating cards and every Action-plane overlay."),
      note("--card-radius", "Card corner; the outer step."),
    ],
  },
  {
    id: "elevation-scale",
    tokens: [
      note("--shadow-control", "A raised evidence control: a drop plus an inner top highlight."),
      note("--shadow-card", "The lift shared by every evidence card in a scrolling grid."),
      note("--shadow-menu", "Context menu (static in both themes)."),
      note("--shadow-widget", "Quick Input (static in both themes)."),
      note("--shadow-raised", "Raised sheets."),
      note("--shadow-popover", "Popovers: a wide ambient shadow plus a tight contact shadow."),
    ],
  },
  {
    id: "other-tokens",
    tokens: [
      note("--ledger-band", "Row-band tint strength. A dark surface swallows a tint that is loud on white, so the themes differ."),
    ],
  },
];

/** Every token name the curated sections mention, in reading order. */
export function curatedTokenNames(): readonly string[] {
  return [
    ...COLOR_FAMILIES.flatMap((family) => family.groups.flatMap((group) => group.tokens.map((token) => token.name))),
    ...SCALE_GROUPS.flatMap((group) => group.tokens.map((token) => token.name)),
  ];
}
