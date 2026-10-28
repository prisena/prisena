/**
 * Component specimens: the product's own markup, styled by the product's own
 * stylesheet, with sample values.
 *
 * Every class here is one the shipped components render, copied from the
 * component that renders it (cited per specimen). Interface words come from
 * the English catalog (`src/i18n/en.ts`) through the product's interpolation
 * rule, and every number, size and factor goes through the product's
 * formatters (`src/format.ts`), so a specimen cannot spell a label or a byte
 * size differently from the product. The values themselves are samples — no
 * specimen is read from a file — and each specimen that carries them says so.
 *
 * Icons are written as `<i data-ds-icon="name"></i>` and classified marks as
 * `<i data-ds-mark="id"></i>`; the page draws them through the same compiled
 * catalog `WorkbenchIcon` and `DocumentMarkGlyph` use, and the Markup
 * disclosure shows them as those component calls.
 */
import { en } from "../../src/i18n/en";
import { createFormatters } from "../../src/format";

export interface Specimen {
  readonly id: string;
  readonly title: string;
  /** What the specimen shows and the rule it follows. */
  readonly note: string;
  /** The files the markup and its rules come from. */
  readonly cite: string;
  readonly html: string;
  /** The specimen carries sample values rather than only interface words. */
  readonly sample?: boolean;
  /** The plane the component sits on in the Shell. */
  readonly plane?: "editor" | "tool" | "backdrop";
  /** `row` lays children side by side; `block` stacks them full width; `column` stacks them at their own width. */
  readonly layout?: "row" | "block" | "column";
  readonly wide?: boolean;
}

type MessageKey = keyof typeof en;

const f = createFormatters("en");

/** The product's interpolation (`src/i18n/index.tsx`): `{name}`, String(value), a missing parameter stays literal. */
function t(key: MessageKey, params: Readonly<Record<string, string | number>> = {}): string {
  return escapeHtml(
    en[key].replace(/\{([A-Za-z][A-Za-z0-9]*)\}/g, (whole, name: string) => (Object.hasOwn(params, name) ? String(params[name]) : whole)),
  );
}

function escapeHtml(text: string): string {
  return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");
}

const icon = (name: string) => `<i data-ds-icon="${name}"></i>`;
const mark = (id: string) => `<i data-ds-mark="${id}"></i>`;
/** A bare compiled Workbench mark, as `CompiledGlyph` draws it (Glyphs.tsx). */
const glyph = (id: string, variant?: string) => `<i data-ds-glyph="${id}"${variant ? ` data-ds-variant="${variant}"` : ""}></i>`;

/* ── Sample readings, formatted the product's way ─────────────────────────── */

const FILE_BYTES = 50_532_118;
const UNCOMPRESSED_BYTES = 162_212_000;
const FOOTER_BYTES = 18_842;
const ROWS = 1_048_576;
const ROW_GROUPS = 8;
const ROW_GROUP_COMPRESSED = [6_336_000, 6_301_224, 6_288_512, 6_310_208];
const ROW_GROUP_UNCOMPRESSED = [20_330_112, 20_283_904, 20_241_536, 20_301_312];
const COLUMN_COMPRESSED = 1_642_118;
const COLUMN_UNCOMPRESSED = 5_242_880;

/* ── Shared fragments ─────────────────────────────────────────────────────── */

function pageAction(tone: string, iconName: string, label: string, description: string, disabled = false): string {
  return `<button type="button" class="document-page-action is-${tone}" title="${description}" aria-description="${description}"${disabled ? " disabled" : ""}>
    ${icon(iconName)}
    <span class="document-page-action__label">${label}</span>
  </button>`;
}

function pageReads(fileTone = "file"): string {
  return `<span class="document-page-actions control-row" role="group" aria-label="${t("document.pageActions")}">
  ${pageAction("data", "preview", "Preview data", t("document.linkRows", { label: "the file's rows" }))}
  ${pageAction("data", "bytes", t("document.readBytes"), t("document.readBytesDescription"))}
  ${pageAction("data", "query", t("document.readQuery"), t("document.readQueryDescription"))}
  ${pageAction(fileTone, "properties", t("document.readProperties"), t("document.readPropertiesDescription"))}
</span>`;
}

function accountAction(kind: "retry" | "reveal" | "openTab", label: string, extra = ""): string {
  const presentation = { retry: { icon: "refresh", primary: true }, reveal: { icon: "evidence", primary: false }, openTab: { icon: "duplicate", primary: false } }[kind];
  const kindWords = { retry: t("accountAction.retry"), reveal: t("accountAction.reveal"), openTab: t("accountAction.openTab") }[kind];
  return `<button type="button" class="account-action is-${kind}${presentation.primary ? " is-primary" : ""}" data-account-action="${kind}" aria-label="${label}" title="${label}"${extra}>
  <span class="account-action__icon" aria-hidden="true">${icon(presentation.icon)}</span>
  <span class="account-action__label">${label}</span>
  <span class="visually-hidden">${kindWords}</span>
</button>`;
}

function tag(tone: "neutral" | "positive" | "accent" | "warning", label: string): string {
  return `<span class="tag tag--${tone}" title="${label}"><span class="tag__label">${label}</span></span>`;
}

function coverageChip(tone: string, text: string): string {
  return `<span class="account-chip account-chip--coverage is-${tone}">${text}</span>`;
}

const provenance = (key: MessageKey) => `<span class="account-chip account-chip--provenance">${t(key)}</span>`;

function ratioBand(ratio: number): string {
  if (!Number.isFinite(ratio) || ratio <= 0) return "unavailable";
  if (ratio < 1) return "below-one";
  if (ratio < 1.5) return "low";
  if (ratio < 3) return "moderate";
  if (ratio < 6) return "elevated";
  return "high";
}

function ratioIndicator(ratio: number): string {
  const band = ratioBand(ratio);
  return `<span class="compression-ratio-indicator compression-ratio-indicator--${band}" data-ratio-band="${band}" title="${f.factor(ratio)}"><i class="compression-ratio-indicator__mark" aria-hidden="true"></i><span>${f.factor(ratio)}</span></span>`;
}

/** `MarkedWords` for a Storage mark: the exact source label after its glyph, in its registry colour. */
function storageTag(text: string, id: string, extraClass = ""): string {
  const colorOwner = id.startsWith("storage.data-type.") ? id : id.replace(/\.[^.]+$/, "");
  const unnamed = id.endsWith(".other") && !id.startsWith("storage.data-type.");
  return `<span class="document-marked is-tag${unnamed ? " is-unnamed" : ""}${extraClass}" data-mark="${id}" data-mark-namespace="storage" data-color-owner="${colorOwner}" title="${unnamed ? t("document.markUnnamed", { token: text }) : text}">
  ${mark(id)}
  <span class="document-marked__text">${text}</span>
</span>`;
}

function kpi(tone: string, iconName: string, label: string, value: string, caption: string, extra: { actionable?: string; badge?: string } = {}): string {
  const classes = ["kpi", "overview-metric", `is-${tone}`, extra.actionable ? "is-actionable" : "", extra.badge ? "has-badge" : ""].filter(Boolean).join(" ");
  return `<div class="${classes}" role="listitem">
    <span class="kpi__icon" aria-hidden="true">${icon(iconName)}</span>
    <span class="kpi__label">${label}</span>
    <span class="kpi__reading"><strong title="${value}">${value}</strong></span>
    <small title="${caption}">${caption}</small>${extra.badge ? `
    <span class="kpi__badge" aria-hidden="true">${extra.badge}</span>` : ""}${extra.actionable ? `
    <button type="button" class="overview-metric__open" aria-label="${extra.actionable}"></button>` : ""}
  </div>`;
}

function kpiStrip(): string {
  return `<div class="kpi-strip overview-metric-strip" role="list">
  ${kpi("data", "results", "Rows", f.number(ROWS), `across ${ROW_GROUPS} Row Groups`)}
  ${kpi("level-1", "rowGroup", "Row Groups", f.number(ROW_GROUPS), `${f.number(ROWS / ROW_GROUPS)} rows each`, { actionable: t("document.linkPage", { label: "Row Groups" }) })}
  ${kpi("schema", "schema", "Columns", f.number(12), "14 leaf fields")}
  ${kpi("file", "dataFile", "Compressed", f.bytes(FILE_BYTES), `of ${f.bytes(UNCOMPRESSED_BYTES)}`, { badge: ratioIndicator(UNCOMPRESSED_BYTES / FILE_BYTES) })}
  ${kpi("page", "page", "Pages", f.number(1_136), "412 dictionary")}
</div>`;
}

/* ── Actions ──────────────────────────────────────────────────────────────── */

const ACTIONS: readonly Specimen[] = [
  {
    id: "page-reads",
    title: "Page reads",
    note: "A page's reads are one .control-row of separate buttons, each as wide as the widest. Only the icon takes the tone of what it reads; the words stay neutral, and the label is the last child so a Pane under 500px can clip it to the icon. Wrapped under the name, a row wider than its bar shrinks to it and a label that no longer fits elides. A read that cannot be served now is drawn disabled with its reason as the description, never dispatched.",
    cite: "DocumentRenderer.tsx:341-381 · documentWorkbenchReads.tsx · panels.css:62-100 · document.css:392-409",
    layout: "column",
    html: `${pageReads()}
<span class="document-page-actions control-row" role="group" aria-label="${t("document.pageActions")}">
  ${pageAction("data", "preview", "Preview data", t("document.readWaits"), true)}
  ${pageAction("data", "query", t("document.readQuery"), t("document.readQueryDescription"))}
</span>`,
  },
  {
    id: "run",
    title: "Run",
    note: "The Query editor page's one action: Run, or Cancel while the Current Run waits or runs. Run reserves the width of its idle label, so the busy state never moves the row; busy swaps the icon for a spinner, says Running…, sets aria-busy and is disabled (the global .42 disabled opacity applies). Cancel's mark is the stop square that answers Run's triangle, never Close. The editor page's own 576px band, not the 500px Pane rule other pages' actions follow, draws both as their marks alone; the words stay each button's accessible name, and the title says what it does.",
    cite: "DataActionButton.tsx:23-47 · RunStatus.tsx:82-99 · QueryViews.tsx:98-112 · layout-modes.css:15-18 · query-run.css:43-46, 134-137",
    html: `<span class="query-editor-actions control-row">
  <button type="button" class="data-action-button is-run" data-data-action="run" aria-busy="false" title="${t("query.runObserve")}">
    ${icon("run")}
    <span>${t("query.runObserve")}</span>
  </button>
</span>
<span class="query-editor-actions control-row">
  <button type="button" class="data-action-button is-run" data-data-action="run" aria-busy="true" disabled title="${t("query.running")}">
    <span class="spinner" aria-hidden="true"></span>
    <span>${t("query.running")}</span>
  </button>
</span>
<span class="query-editor-actions control-row">
  <button type="button" class="run-cancel-button" title="${t("query.cancelHint")}">
    ${icon("stop")}
    <span>${t("query.cancel")}</span>
  </button>
</span>`,
  },
  {
    id: "account-actions",
    title: "Card actions",
    note: "A section's own controls. Only Retry — the primary action on a failed reading — may spend accent; a toggle states its choice with aria-pressed. In a card narrower than 320px the label hides and the kind stays as words for assistive technology.",
    cite: "AccountAction.tsx · account-grid.css:1042-1113",
    html: `${accountAction("retry", t("document.retry"))}
${accountAction("reveal", "Show all 12 columns", ' aria-pressed="true"')}
${accountAction("reveal", "Show all 12 columns", ' aria-pressed="false"')}
${accountAction("openTab", t("accountAction.openTab"))}`,
  },
  {
    id: "secondary",
    title: "Secondary, read and link",
    note: "Secondary actions take Code-OSS button.secondary colours. A read inside a section is a link on the section's text edge: its words underlined in the colour of what it reads, behind a 2px edge in that colour. A link value is accent-muted and underlined; one that waits for a running Query stays focusable and says why; one with no opener is plain text.",
    cite: "document.css:38-54, 150-176, 401-410 · documentValues.tsx:345-391",
    html: `<button type="button" class="document-action">${icon("preview")}${t("document.previewRead")}</button>
<button type="button" class="document-action is-read">${icon("preview")}<span class="document-action__label">${t("document.rowsRead")}</span></button>
<button type="button" class="document-link is-page" aria-label="${t("document.linkPage", { label: "Row Group 3" })}" title="Row Group 3">${mark("structure.row-group")}Row Group 3<span class="document-link__drill" aria-hidden="true">${icon("chevron")}</span></button>
<button type="button" class="document-link is-page is-waiting" aria-disabled="true" aria-description="${t("document.readWaits")}" title="${t("document.readWaits")}">${mark("structure.row-group")}Row Group 4<span class="document-link__drill" aria-hidden="true">${icon("chevron")}</span></button>
<span class="document-link is-inert">Row Group 5</span>`,
  },
  {
    id: "primary",
    title: "Primary",
    note: "Code-OSS's monaco-text-button for the Explorer's welcome actions; the gradient .primary-button has exactly one use (comparing plan phases). Accent marks a primary action, never a status.",
    cite: "explorer.css:167-173 · WorkspaceExplorer.tsx:422,435 · chrome.css:62-66 · PlanComparePane.tsx:371",
    layout: "column",
    html: `<button type="button" class="workspace-explorer__welcome-button">${t("explorer.openFolder")}</button>
<button type="button" class="primary-button">Compare phases</button>`,
  },
  {
    id: "segmented",
    title: "Segmented control",
    note: "A small group of mutually exclusive choices on a raised track. The choice is stated by aria-pressed (or aria-selected for tabs), and the chosen segment takes the Editor surface and a strong edge, never accent. In forced colours the choice gains a Highlight outline.",
    cite: "panels.css:62-70 · DocumentBytes.tsx:748-818 · FileDataToolPresentation.tsx:162-194",
    html: `<div class="segmented-control" role="group" aria-label="Byte view">
  <button type="button" aria-pressed="true">${t("document.bytesHex")}</button>
  <button type="button" aria-pressed="false">${t("document.bytesBinary")}</button>
</div>
<div class="segmented-control" role="group" aria-label="Byte view">
  <button type="button" aria-pressed="false">${t("document.bytesHex")}</button>
  <button type="button" aria-pressed="true">${t("document.bytesBinary")}</button>
  <button type="button" aria-pressed="false" disabled>Text</button>
</div>`,
  },
  {
    id: "icon-buttons",
    title: "Icon buttons",
    note: "Shell actions: a bare 16px icon in a 24–26px hit area, muted at rest, primary text on a neutral hover fill. Their names live in aria-label and the native title — there is no tooltip component.",
    cite: "panes.css:118-121 · workbench.css:258-262, 312-322",
    plane: "tool",
    html: `<div class="workbench-tool-view__actions">
  <button type="button" aria-label="${t("contextMenu.refresh")}" title="${t("contextMenu.refresh")}">${icon("refresh")}</button>
  <button type="button" aria-label="Collapse All" title="Collapse All">${icon("clearAll")}</button>
  <button type="button" aria-label="More Actions…" title="More Actions…">${icon("more")}</button>
</div>
<div class="pane-tab-bar__actions">
  <button type="button" aria-label="Split" title="Split">${icon("split")}</button>
  <button type="button" aria-label="Maximize" title="Maximize">${icon("maximize")}</button>
  <button type="button" aria-label="Close" title="Close">${icon("close")}</button>
</div>`,
  },
];

/* ── Tags and chips ───────────────────────────────────────────────────────── */

const TAGS: readonly Specimen[] = [
  {
    id: "tags",
    title: "Tags",
    note: "Small uppercase labels for a state or a kind. Neutral has no rule of its own; positive and warning report status; accent marks a remote source. Status values that are neutral render as plain cells, not tags.",
    cite: "Tag.tsx · panels.css:39-47",
    html: `${tag("neutral", "Parquet v2")}
${tag("positive", "Valid")}
${tag("accent", "Remote")}
${tag("warning", "Cleartext HTTP")}`,
  },
  {
    id: "coverage",
    title: "Coverage chips",
    note: "Coverage is stated only where it falls short of a plain complete account — a window, a prefix, a reason, a wait. A declared bound is neutral, not a warning; only refusals and failed reads warn, and only a conflict is danger. Bounded coverage binds the coverage token, never accent.",
    cite: "accountEvidence.ts:80-141 · account-grid.css:842-881 · en.ts:212-227",
    sample: true,
    html: `${coverageChip("bounded", t("coverage.window", { first: f.number(1), last: f.number(200), total: f.number(ROWS) }))}
${coverageChip("bounded", t("coverage.prefix", { shown: f.number(64), total: f.number(512) }))}
${coverageChip("bounded", t("coverage.loadedExact", { loaded: f.bytes(16_384), total: f.bytes(98_304) }))}
${coverageChip("declared", t("coverage.notRetained", { reason: "beyond the footer budget" }))}
${coverageChip("pending", t("coverage.pending"))}
${coverageChip("warning", t("coverage.unavailable", { reason: "the Worker stopped" }))}
${coverageChip("danger", t("coverage.conflict", { reason: "footer and Page Index disagree" }))}`,
  },
  {
    id: "provenance",
    title: "Provenance chips",
    note: "Where a section's reading came from, in the lowercase chip vocabulary. Shared provenance is stated once per page; the decoder's own provenance is never drawn.",
    cite: "AccountCard.tsx:211-271 · en.ts:228-232",
    html: `${provenance("provenance.sourceArtifact")}
${provenance("provenance.accountDerived")}
${provenance("provenance.applicationContract")}
${provenance("provenance.observedRead")}`,
  },
  {
    id: "badges",
    title: "Document badges and semantic labels",
    note: "Badges are a plugin's list of named states, toned by status; semantic labels tell metadata from data in a panel header. Their soft fill, border and text tokens are a triplet that always travels together.",
    cite: "document.css:56-80 · panels.css:35-37",
    sample: true,
    html: `<ul class="document-badges" aria-label="States">
  <li class="document-badge is-neutral">Sorted</li>
  <li class="document-badge is-info">Page Index</li>
  <li class="document-badge is-success">Statistics</li>
  <li class="document-badge is-warning">No Bloom filter</li>
  <li class="document-badge is-danger">Checksum mismatch</li>
</ul>
<span class="panel__semantic-label panel__semantic-label--metadata">${t("surface.metadata")}</span>
<span class="panel__semantic-label panel__semantic-label--data">${t("surface.data")}</span>`,
  },
  {
    id: "storage-tags",
    title: "Storage tags",
    note: "Data types, value encodings and codecs as the source names them, in monospace, never abbreviated, after their Storage mark in its registry colour. A physical type is square-cornered, its logical type rounder. A codec or encoding the vocabulary does not name lands on other, drawn subdued with a tooltip that says so — nothing silently becomes plain or uncompressed.",
    cite: "documentMarks.tsx:75-121 · document.css:195-262, 343-375 · SEMANTIC_MARK_SYSTEM.md:182-204",
    sample: true,
    wide: true,
    layout: "column",
    html: `<span class="document-list">
  ${storageTag("INT64", "storage.data-type.number", " is-type is-physical")}
  ${storageTag("DECIMAL(18,2)", "storage.data-type.number", " is-type is-logical")}
  ${storageTag("BYTE_ARRAY", "storage.data-type.text", " is-type is-physical")}
  ${storageTag("STRING", "storage.data-type.text", " is-type is-logical")}
  ${storageTag("TIMESTAMP(MICROS,true)", "storage.data-type.temporal", " is-type is-logical")}
  ${storageTag("BOOLEAN", "storage.data-type.boolean", " is-type is-physical")}
  ${storageTag("LIST", "storage.data-type.nested", " is-type is-logical")}
  ${storageTag("FIXED_LEN_BYTE_ARRAY", "storage.data-type.binary", " is-type is-physical")}
</span>
<span class="document-list">
  ${storageTag("PLAIN", "storage.value-encoding.plain")}
  ${storageTag("RLE_DICTIONARY", "storage.value-encoding.dictionary")}
  ${storageTag("DELTA_BINARY_PACKED", "storage.value-encoding.delta")}
  ${storageTag("RLE", "storage.value-encoding.rle")}
  ${storageTag("BYTE_STREAM_SPLIT", "storage.value-encoding.byte-stream-split")}
</span>
<span class="document-list">
  ${storageTag("ZSTD", "storage.compression-codec.lz-entropy")}
  ${storageTag("SNAPPY", "storage.compression-codec.lz77")}
  ${storageTag("BZIP2", "storage.compression-codec.block-sort")}
  ${storageTag("UNCOMPRESSED", "storage.compression-codec.uncompressed")}
  ${storageTag("LZMA", "storage.compression-codec.other")}
</span>`,
  },
  {
    id: "ratio",
    title: "Compression ratio",
    note: "Uncompressed over compressed, as a factor. The bands are observational ranges, not health or quality states — but note that below-one and low share the danger and warning tones (see Audit findings).",
    cite: "StorageEvidenceSemantics.tsx:14-26 · panels.css:151-160 · tokens.css:263-267",
    sample: true,
    html: [Number.NaN, 0.92, 1.21, 2.4, UNCOMPRESSED_BYTES / FILE_BYTES, 9.8]
      .map((ratio) => (Number.isNaN(ratio)
        ? `<span class="compression-ratio-indicator compression-ratio-indicator--unavailable" data-ratio-band="unavailable" title="${f.factor(ratio)}"><i class="compression-ratio-indicator__mark" aria-hidden="true"></i><span>${f.factor(ratio)}</span></span>`
        : ratioIndicator(ratio)))
      .join("\n"),
  },
  {
    id: "sort",
    title: "Sort keys",
    note: "A declared sort order, key by key: the column as written in code colour, then the direction and where its nulls land, each a small mark with its word. The marks and the comma after them wrap as one unit, so a key breaks only after its name. ASC, DESC and NULLS are the only uppercase words outside SQL.",
    cite: "StorageEvidenceSemantics.tsx:101-145 · Glyphs.tsx:128-149 · panels.css:169-187",
    sample: true,
    html: [
      { column: "order_date", descending: false, nulls: "first" },
      { column: "amount", descending: true, nulls: "last" },
    ].map(({ column, descending, nulls }) => {
      const words = `${column} ${t(descending ? "document.sortDescending" : "document.sortAscending")} ${t(nulls === "first" ? "document.sortNullsFirst" : "document.sortNullsLast")}`;
      return `<span class="sorting-direction-label" title="${words}">
  <span class="visually-hidden">${words}</span>
  <span class="sorting-direction-label__visual" aria-hidden="true">
    <span class="sorting-direction-label__key">
      <code class="sorting-direction-label__field">${column}</code>
      <span class="sorting-direction-label__marks">
        <span class="sorting-direction-label__direction ${descending ? "is-desc" : "is-asc"}">${glyph("workbench.sort-direction", descending ? "descending" : undefined)}<span>${t(descending ? "document.sortDescending" : "document.sortAscending")}</span></span>
        <span class="sorting-direction-label__nulls is-${nulls}" title="${t(nulls === "first" ? "document.sortNullsFirst" : "document.sortNullsLast")}">${glyph("workbench.null-placement", nulls === "last" ? "last" : undefined)}<span>${t(nulls === "first" ? "document.sortNullsFirstShort" : "document.sortNullsLastShort")}</span></span>
      </span>
    </span>
  </span>
</span>`;
    }).join("\n"),
  },
];

/* ── Figures and readings ─────────────────────────────────────────────────── */

function ledgerRow(rank: "lead" | "support" | "trace", term: string, value: string, share: number | null, basis = false, label = ""): string {
  const words = share === null || basis ? "" : share * 100 < 1
    ? t("ledger.shareBelow", { share: f.decimal(1, 0) })
    : t("ledger.share", { share: f.decimal(share * 100, 0) });
  return `<tr class="structure-ledger__row is-rank-${rank}">${label}
      <th scope="row" class="structure-ledger__term" title="${term}">${term}</th>
      <td class="structure-ledger__value">${value}${words ? `<span class="visually-hidden">${words}</span>` : ""}${share === null ? "" : `<span class="structure-ledger__mark${basis ? " is-basis" : ""}" style="--ledger-share:${Math.max(share, 0.015).toFixed(3)}" aria-hidden="true"></span>`}</td>
    </tr>`;
}

function ledgerLabel(rows: number, iconName: string, title: string, subtitle: string): string {
  return `
      <th scope="rowgroup" rowspan="${rows}" class="structure-ledger__label"><span class="structure-ledger__label-inner"><span class="structure-ledger__label-icon" aria-hidden="true">${icon(iconName)}</span><span class="structure-ledger__label-copy"><strong>${title}</strong><small>${subtitle}</small></span></span></th>`;
}

function coverageBar(fraction: number): string {
  const text = `${f.decimal(fraction * 100, fraction === 0 || fraction === 1 ? 0 : 1)}%`;
  return `<div class="coverage document-coverage" title="${text}"><div aria-hidden="true"><i style="width:${(fraction * 100).toFixed(1)}%"></i></div><span>${text}</span></div>`;
}

function barItem(index: number, compressed: number, uncompressed: number, max: number): string {
  const reading = t("document.barValueOf", { value: f.bytes(compressed), whole: f.bytes(uncompressed) });
  return `<li class="document-bars__item">
      <button type="button" class="document-bars__part is-drill" data-bar="${index}" tabindex="${index === 0 ? 0 : -1}" aria-label="Row Group ${index}, ${reading}" aria-description="${t("document.linkPage", { label: `Row Group ${index}` })}" title="Row Group ${index} · ${reading}">
        <span class="document-bars__name"><span class="document-bars__icon is-level-1" aria-hidden="true">${icon("rowGroup")}</span><span class="document-bars__label">Row Group ${index}</span></span>
        <span class="document-bars__track" aria-hidden="true"><i class="document-bars__whole" style="width:${((uncompressed / max) * 100).toFixed(1)}%"></i><i class="document-bars__bar" style="width:${((compressed / max) * 100).toFixed(1)}%"></i></span>
        <span class="document-bars__value">${f.bytes(compressed)}</span>
        <span class="document-bars__detail">${f.number(ROWS / ROW_GROUPS)} rows${ratioIndicator(uncompressed / compressed)}</span>
      </button>
    </li>`;
}

function rowGroupBars(): string {
  const max = Math.max(...ROW_GROUP_UNCOMPRESSED);
  return `<div class="document-bars is-bars">
  <ol class="document-bars__list" aria-label="Row Group sizes">
    ${ROW_GROUP_COMPRESSED.map((compressed, index) => barItem(index, compressed, ROW_GROUP_UNCOMPRESSED[index], max)).join("\n    ")}
  </ol>
</div>`;
}

/** A deterministic sample series: Page sizes that drift and dip, never random. */
const PAGE_SERIES = Array.from({ length: 28 }, (_, index) => Math.round(98_000 + 34_000 * Math.sin(index / 3.1) + 21_000 * Math.cos(index / 1.7) + (index === 17 ? -61_000 : 0)));

function pageSeries(): string {
  const max = Math.max(...PAGE_SERIES);
  const pointed = PAGE_SERIES.indexOf(max);
  return `<div class="document-bars is-series">
  <p class="document-bars__head" aria-hidden="true"><span class="document-bars__scale">${f.bytes(max)}</span><span class="document-bars__readout">Page ${pointed} <strong>${f.bytes(max)}</strong></span></p>
  <ol class="document-bars__list" aria-label="Page sizes">
    ${PAGE_SERIES.map((size, index) => `<li class="document-bars__item${index === pointed ? " is-pointed" : ""}"><span class="document-bars__part" role="img" aria-label="Page ${index}, ${f.bytes(size)}" title="Page ${index} · ${f.bytes(size)}"><span class="document-bars__track" aria-hidden="true"><i class="document-bars__whole" style="height:100%"></i><i class="document-bars__bar" style="height:${((size / max) * 100).toFixed(1)}%"></i></span></span></li>`).join("\n    ")}
  </ol>
  <p class="document-bars__axis" aria-hidden="true"><span>Page 0</span><span>Page ${PAGE_SERIES.length - 1}</span></p>
</div>`;
}

function propertiesFact(rank: string, term: string, value: string, options: { share?: number; basis?: boolean; band?: boolean; depth?: number; current?: boolean } = {}): string {
  const classes = ["properties-tool__fact", `is-rank-${rank}`, options.band ? "is-band" : "", options.current ? "is-current" : ""].filter(Boolean).join(" ");
  const gauge = options.share === undefined
    ? ""
    : `<span class="properties-tool__gauge${options.basis ? " is-basis" : ""}" aria-hidden="true"><span style="--properties-share:${Math.max(options.share, 0.04).toFixed(3)}"></span></span>`;
  return `<div class="${classes}" style="--properties-depth:${options.depth ?? 1}" title="${term}: ${value.replace(/<[^>]+>/g, "").trim()}">
          <dt class="properties-tool__term"><span class="properties-tool__term-text">${term}</span></dt>
          <dd class="properties-tool__value${gauge ? " is-gauged" : ""}">${gauge}${gauge ? `<span class="properties-tool__reading">${value}</span>` : value}</dd>
        </div>`;
}

const FIGURES: readonly Specimen[] = [
  {
    id: "kpi",
    title: "Figures",
    note: "A page's claims band: one tile per figure, toned by the level it counts. The value and its unit are one formatted string; the caption adds a reading or nothing. A figure that leads somewhere underlines its value in its own tone and is one full-tile button; a badge rides beside the caption.",
    cite: "OverviewMetrics.tsx:57-127 · panels.css:113-166",
    sample: true,
    wide: true,
    layout: "block",
    html: kpiStrip(),
  },
  {
    id: "ledger",
    title: "Ledger",
    note: "Key–value readings in a Tool or card, grouped under a toned label. Rank sets weight: lead in primary text, support secondary, trace faint. A 2px magnitude line under the value shows its share of the declared total (the basis at 32%); the share is also words for assistive technology, and below display precision it reads as less than 1%, never 0%.",
    cite: "StructureLedger.tsx:27-149, 237-257 · panels.css:192-302",
    sample: true,
    wide: true,
    layout: "block",
    html: `<table class="structure-ledger">
  <caption class="visually-hidden">Storage by level</caption>
  <thead><tr><th scope="col">${t("ledger.group")}</th><th scope="col">${t("ledger.term")}</th><th scope="col">${t("ledger.value")}</th></tr></thead>
  <tbody class="structure-ledger__group is-file">
    ${ledgerRow("lead", "Size", f.bytes(FILE_BYTES), 1, true, ledgerLabel(3, "dataFile", "File", "sample.parquet"))}
    ${ledgerRow("support", "Column Chunks", f.bytes(FILE_BYTES - FOOTER_BYTES - 8), (FILE_BYTES - FOOTER_BYTES - 8) / FILE_BYTES)}
    ${ledgerRow("trace", "Footer", f.bytes(FOOTER_BYTES), FOOTER_BYTES / FILE_BYTES)}
  </tbody>
  <tbody class="structure-ledger__group is-level-1">
    ${ledgerRow("lead", "Rows", f.number(ROWS / ROW_GROUPS), null, false, ledgerLabel(3, "rowGroup", "Row Group 0", `${f.number(12)} Column Chunks`))}
    ${ledgerRow("support", "Compressed", f.bytes(ROW_GROUP_COMPRESSED[0]), ROW_GROUP_COMPRESSED[0] / ROW_GROUP_UNCOMPRESSED[0])}
    ${ledgerRow("support", "Uncompressed", f.bytes(ROW_GROUP_UNCOMPRESSED[0]), 1, true)}
  </tbody>
</table>`,
  },
  {
    id: "properties",
    title: "Properties gauge",
    note: "The Properties Tool's one-line facts: term left, reading right in tabular numerals, a 36px gauge before a share-bearing reading (the basis at 40%). Groups take a 16% tint of their level; alternate facts band at 7%; the fact the page is showing carries a 2px accent edge.",
    cite: "PropertiesToolView.tsx:106-169 · PropertiesList.tsx:70-205 · explorer.css:215-338",
    sample: true,
    plane: "tool",
    layout: "block",
    html: `<div class="properties-tool-view" role="region" aria-label="${t("shell.propertiesView")}">
  <header class="properties-tool__identity is-level-2">
    <span class="properties-tool__emblem" aria-hidden="true">${icon("columnChunk")}</span>
    <span class="eyebrow">Column Chunk</span>
    <h2 class="properties-tool__name" title="amount">amount</h2>
    <span class="properties-tool__status">${provenance("provenance.sourceArtifact")}</span>
  </header>
  <div class="properties-tool__list" style="--properties-columns:1">
    <div class="properties-tool__column">
      <section class="properties-tool__group is-level-2" aria-label="Storage">
        <div class="properties-tool__head"><span class="properties-tool__icon" aria-hidden="true">${icon("bytes")}</span><span class="properties-tool__title">Storage</span></div>
        <dl class="properties-tool__facts">
        ${propertiesFact("lead", "Compressed", f.bytes(COLUMN_COMPRESSED), { share: COLUMN_COMPRESSED / COLUMN_UNCOMPRESSED, current: true })}
        ${propertiesFact("support", "Uncompressed", f.bytes(COLUMN_UNCOMPRESSED), { share: 1, basis: true, band: true })}
        ${propertiesFact("support", "Codec", storageTag("ZSTD", "storage.compression-codec.lz-entropy"))}
        ${propertiesFact("support", "Encodings", `<span class="structure-ledger__chips">${storageTag("RLE_DICTIONARY", "storage.value-encoding.dictionary")}${storageTag("PLAIN", "storage.value-encoding.plain")}</span>`, { band: true })}
        ${propertiesFact("trace", "Dictionary page offset", f.number(4))}
        </dl>
      </section>
    </div>
  </div>
</div>`,
  },
  {
    id: "coverage-bar",
    title: "Coverage bar",
    note: "How much of a declared population a reading covers, in the coverage colour on a raised track. Percentages carry at most one decimal; whole and empty are written without one.",
    cite: "documentValues.tsx:198-201 · table.css:145-148 · document.css:121-125",
    sample: true,
    layout: "block",
    html: [1, 0.625, 0.081, 0].map(coverageBar).join("\n"),
  },
  {
    id: "bars",
    title: "Picture: bars",
    note: "One picture of the parts per page, first after the figures. Each bar is a button named by its readings and described by where it leads; the list is one Tab stop walked with the arrow keys, Home and End. The light track is the whole, the solid bar the part.",
    cite: "DocumentBars.tsx:67-281 · document.css:645-708",
    sample: true,
    wide: true,
    layout: "block",
    html: `<article class="account-card is-level-1 is-body-picture" aria-label="Row Group sizes">
  <header class="account-card__header">
    <div class="account-card__disclose">
      <span class="account-card__icon" aria-hidden="true">${icon("rowGroup")}</span>
      <span class="account-card__title">Row Group sizes</span>
      ${coverageChip("bounded", t("coverage.prefix", { shown: f.number(ROW_GROUP_COMPRESSED.length), total: f.number(ROW_GROUPS) }))}
    </div>
  </header>
  <div class="account-card__body">
    ${rowGroupBars()}
  </div>
</article>`,
  },
  {
    id: "series",
    title: "Picture: series",
    note: "The column form of the same picture, for an ordered run such as a Column Chunk's Pages: a dashed ceiling at the scale, the pointed column's reading in the head, first and last in the axis. Over 64 columns the gaps close to 1px.",
    cite: "DocumentBars.tsx:67-281 · document.css:687-708",
    wide: true,
    sample: true,
    layout: "block",
    html: `<article class="account-card is-level-2 is-body-picture" aria-label="Page sizes">
  <header class="account-card__header">
    <div class="account-card__disclose">
      <span class="account-card__icon" aria-hidden="true">${icon("page")}</span>
      <span class="account-card__title">Page sizes</span>
    </div>
  </header>
  <div class="account-card__body">
    ${pageSeries()}
  </div>
</article>`,
  },
];

/* ── Navigation ───────────────────────────────────────────────────────────── */

function editorTab(options: { name: string; iconHtml: string; active?: boolean; run?: boolean; pinned?: boolean; busy?: boolean; context?: string; duplicate?: string; error?: string; title?: string }): string {
  const classes = ["workbench-tab", options.run ? "is-run" : "", options.pinned ? "is-pinned" : "", options.active ? "is-active" : ""].filter(Boolean).join(" ");
  // A pinned Run Tab's close button is its Unpin, drawn with the pin mark.
  const close = options.pinned
    ? `<button type="button" class="workbench-tab__close" aria-label="${t("run.unpinNamedTab", { name: options.name })}" title="${t("run.unpinTab")}">${icon("pin")}</button>`
    : `<button type="button" class="workbench-tab__close" aria-label="${t("workspace.closeTab", { name: options.name })}">${icon("close")}</button>`;
  return `<div class="${classes}">
          <button type="button" role="tab" aria-selected="${options.active ? "true" : "false"}"${options.busy ? ' aria-busy="true"' : ""} tabindex="${options.active ? 0 : -1}" title="${options.title ?? options.name}">
            <span class="workbench-tab__icon" aria-hidden="true">${options.iconHtml}</span>
            <span class="workbench-tab__name">${options.name}</span>${options.pinned ? `
            <span class="visually-hidden">${t("run.pinned")}</span>` : ""}${options.context ? `
            <span class="workbench-tab__context">${options.context}</span>` : ""}${options.error ? `
            <span class="workbench-tab__error" aria-label="${options.error}" title="${options.error}">${icon("error")}</span>` : ""}${options.duplicate ? `
            <span class="workbench-tab__duplicate">${options.duplicate}</span>` : ""}
          </button>
          ${close}
        </div>`;
}

/** An inactive Run Tab names only its Run; its hover holds the state, the Run's id and its whole SQL. */
function runTabTooltip(ordinal: number, state: "stateRunning" | "stateFailed", runId: string, sql: string): string {
  return [
    t("run.displayName", { ordinal: f.number(ordinal), sql }),
    `${t(`run.${state}`)} · ${runId}`,
    sql,
  ].join("&#10;");
}

function crumb(tone: string, iconName: string, label: string, current = false): string {
  return `<li>
              <button type="button" class="structural-breadcrumbs__item is-tone-${tone}"${current ? ` aria-current="page" aria-expanded="false" aria-label="Structure of ${label}"` : ""}>
                <span class="structural-breadcrumbs__item-icon">${icon(iconName)}</span>
                <span class="structural-breadcrumbs__item-label" title="${label}">${label}</span>
              </button>
              <span class="structural-breadcrumbs__separator" aria-hidden="true">${icon("chevron")}</span>
            </li>`;
}

function explorerRow(index: number, depth: number, body: string, file: boolean, aria: string): string {
  return `<div class="${file ? "workspace-explorer-file " : ""}workspace-explorer-tree__row" role="treeitem" ${aria} style="height:22px;transform:translateY(${index * 22}px);--explorer-indent:${Math.min(5, depth) * 8}px">
              ${body}
            </div>`;
}

function explorerFile(index: number, name: string, iconName: string, options: { active?: boolean; openElsewhere?: boolean; checking?: boolean } = {}): string {
  return explorerRow(index, 1, `<button type="button" class="workspace-explorer-entry is-file${options.active ? " is-active-source" : ""}"${options.active ? ' aria-current="true"' : ""} tabindex="${options.active ? 0 : -1}" title="data/${name}">
                <span class="workspace-explorer-entry__spacer" aria-hidden="true"></span>
                ${icon(iconName)}
                <span class="workspace-explorer-entry__label"><span class="workspace-explorer-entry__name">${name}</span>${options.openElsewhere ? `<i class="workspace-explorer-entry__open-dot" aria-hidden="true" title="${t("explorer.openElsewhere")}"></i>` : ""}</span>${options.checking ? `
                <span class="workspace-explorer-entry__recognition is-checking" title="${t("explorer.recognitionChecking")}" aria-label="${t("explorer.recognitionChecking")}"><span class="spinner" aria-hidden="true"></span></span>` : ""}
              </button>`, true, `aria-level="2" aria-posinset="${index}" aria-setsize="4"`);
}

const NAVIGATION: readonly Specimen[] = [
  {
    id: "editor-tabs",
    title: "Editor Tabs and Structural Breadcrumb",
    note: "The Editor's 54px navigation: a 32px Tab strip over a 22px breadcrumb. The selected Tab joins the Editor plane with 5px concave shoulders. An inactive Run Tab names only its Run — Run N, the SQL in its hover — and is as wide as that number, its state and badge need, never cut; the strip scrolls instead. A queued or running Run swaps its icon for a spinner and sets aria-busy; a failed one shows its state light and a danger badge; a pinned one shows its Unpin pin where Close would be, in view at rest. A colliding name gets its path suffix and a session ordinal; a failed open carries a danger badge. There is no dirty marker. Each crumb is a way back, coloured by its level; the current crumb opens the anchored structure picker.",
    cite: "PaneNavigation.tsx:91-355, 489-773, 874-983 · panes.css:50-198",
    sample: true,
    wide: true,
    plane: "backdrop",
    layout: "block",
    html: `<div class="workspace-column is-active" style="height:96px">
  <div class="document-tab-drop-target">
    <div class="pane-managed-navigation">
      <div class="pane-tab-bar">
        <div class="pane-local-tabs" role="tablist" aria-label="Column 1 tabs">
        ${editorTab({ name: "sample.parquet", iconHtml: icon("parquet"), active: true })}
        ${editorTab({ name: t("run.ordinalName", { ordinal: f.number(2) }), iconHtml: '<span class="spinner" aria-hidden="true"></span>', run: true, busy: true, title: runTabTooltip(2, "stateRunning", "01JQ4Q7B", "SELECT count(*) FROM sample") })}
        ${editorTab({ name: t("run.ordinalName", { ordinal: f.number(1_234) }), iconHtml: '<span class="run-state-light is-failed" aria-hidden="true"></span>', run: true, pinned: true, error: t("workspace.tabHasError"), title: runTabTooltip(1_234, "stateFailed", "01JQ4Q9C", "SELECT amount FROM sample") })}
        ${editorTab({ name: "events.parquet", iconHtml: icon("parquet"), context: "data/2026", duplicate: "#2" })}
        ${editorTab({ name: "broken.parquet", iconHtml: icon("dataFile"), error: "Open failed" })}
        </div>
        <div class="pane-tab-bar__group-handle" aria-hidden="true"></div>
        <div class="pane-tab-bar__actions">
          <button type="button" class="pane-tab-overflow__trigger" aria-label="Show Opened Tabs" title="Show Opened Tabs">${icon("more")}</button>
          <button type="button" aria-label="Split" title="Split">${icon("split")}</button>
        </div>
      </div>
      <div class="session-navigation" data-no-text-selection="">
        <div class="session-route-bar">
          <nav class="structural-breadcrumbs" aria-label="Breadcrumb">
            <ol>
            ${crumb("file", "parquet", "sample.parquet")}
            ${crumb("level-1", "rowGroup", "Row Group 3")}
            ${crumb("level-2", "columnChunk", "amount")}
            ${crumb("page", "page", "Page 7", true)}
            </ol>
          </nav>
        </div>
      </div>
    </div>
  </div>
</div>`,
  },
  {
    id: "dock-tabs",
    title: "Panel Tabs",
    note: "A tabbed Dock region (the bottom Panel): Tool Views as 32px pill Tabs, the selected one on the inactive-selection fill. Keyboard focus rings the pill, not the taller hit target. Region actions sit at the strip's end.",
    cite: "WorkbenchDockHost.tsx:650-803 · workbench.css:210-288",
    wide: true,
    plane: "backdrop",
    layout: "block",
    html: `<section class="workbench-dock-region is-bottomPanel is-tabbed" aria-label="Panel" style="height:96px">
  <div class="workbench-dock-tabs">
    <div class="workbench-dock-tabs__tablist" role="tablist" aria-label="Panel · Tool views">
      <div class="workbench-dock-tab is-active" role="presentation"><button type="button" role="tab" aria-selected="true" tabindex="0" class="is-active">${icon("preview")}<span>${t("shell.previewView")}</span></button></div>
      <div class="workbench-dock-tab" role="presentation"><button type="button" role="tab" aria-selected="false" tabindex="-1">${icon("introspect")}<span>${t("shell.physicalEntriesView")}</span></button></div>
      <div class="workbench-dock-tab" role="presentation"><button type="button" role="tab" aria-selected="false" tabindex="-1">${icon("bytes")}<span>${t("shell.selectedBytesView")}</span></button></div>
    </div>
    <div class="workbench-dock-tabs__actions" role="presentation">
      <button type="button" aria-label="More Actions…" title="More Actions…">${icon("more")}</button>
      <button type="button" aria-label="Maximize Panel" aria-pressed="false" title="Maximize Panel">${icon("maximize")}</button>
      <button type="button" aria-label="Hide Panel" title="Hide Panel">${icon("close")}</button>
    </div>
  </div>
  <div class="workbench-dock-region__body"></div>
</section>`,
  },
  {
    id: "side-bar",
    title: "Side Bar views and Explorer rows",
    note: "A stacked Dock region: 28px View headers with a rotating chevron, each View growing by its remembered share. Explorer rows are 22px, absolutely placed by the virtual list, indented 8px a level to five. The active source takes the inactive-selection fill; a file open in another Tab carries a dot; recognition in flight shows an 11px spinner. Only Parquet's mark keeps its identity colour here (see Audit findings).",
    cite: "WorkspaceExplorer.tsx:930-1480 · workbench.css:290-330 · explorer.css:94-137",
    sample: true,
    plane: "backdrop",
    layout: "block",
    html: `<section class="workbench-dock-region is-primarySidebar is-stacked" aria-label="Primary Side Bar" style="height:232px;width:300px">
  <div class="workbench-dock-region__body">
    <article class="workbench-tool-view is-explorer" style="--workbench-tool-view-size:1">
      <header>
        <button type="button" class="workbench-tool-view__collapse" aria-expanded="true" aria-label="Collapse Explorer"><span class="is-expanded">${icon("chevron")}</span></button>
        <strong>${icon("explorer")}<span>${t("shell.explorerActivity")}</span></strong><small></small>
        <div class="workbench-tool-view__actions"><button type="button" aria-label="${t("contextMenu.refresh")}" title="${t("contextMenu.refresh")}">${icon("refresh")}</button><button type="button" aria-label="More Actions…" title="More Actions…">${icon("more")}</button></div>
      </header>
      <div class="workbench-tool-view__body">
        <div class="workspace-explorer-tree" role="tree" aria-label="Files">
          <div class="workspace-explorer-tree__spacer" role="presentation" style="height:110px;width:100%">
            ${explorerRow(0, 0, `<button type="button" class="workspace-explorer-entry is-directory" aria-expanded="true" title="data" tabindex="-1">
                ${icon("chevronDown")}${icon("folder")}<span class="workspace-explorer-entry__name">data</span>
              </button>`, false, 'aria-level="1" aria-posinset="1" aria-setsize="1" aria-expanded="true"')}
            ${explorerFile(1, "sample.parquet", "parquet", { active: true })}
            ${explorerFile(2, "events.parquet", "parquet", { openElsewhere: true })}
            ${explorerFile(3, "staging.parquet", "dataFile", { checking: true })}
            ${explorerFile(4, "notes.txt", "dataFile")}
          </div>
        </div>
      </div>
    </article>
    <article class="workbench-tool-view is-outline is-collapsed">
      <header>
        <button type="button" class="workbench-tool-view__collapse" aria-expanded="false" aria-label="Expand Outline"><span>${icon("chevron")}</span></button>
        <strong>${icon("outline")}<span>Outline</span></strong><small></small>
        <div class="workbench-tool-view__actions"><button type="button" aria-label="More Actions…" title="More Actions…">${icon("more")}</button></div>
      </header>
      <div class="workbench-tool-view__body" hidden></div>
    </article>
  </div>
</section>`,
  },
  {
    id: "activity-rail",
    title: "Activity rail",
    note: "A vertical tablist of Activities in a 36px column inside an 8px lane, 24px icons; the global Settings action sits at the foot. The selected Activity takes the rail's active fill. Outside a shell whose rail is detached, the rail rounds only its leading corners because it joins the Primary card.",
    cite: "ActivityBar.tsx:102-178 · workbench.css:57-79, 380",
    plane: "backdrop",
    html: `<nav class="activity-bar" aria-label="Activity Bar" style="height:204px">
  <div class="activity-bar__views" role="tablist" aria-label="Activities" aria-orientation="vertical">
    <button type="button" role="tab" aria-selected="true" tabindex="0" class="activity-bar__item is-active" aria-label="${t("shell.explorerActivity")}" title="${t("shell.explorerActivity")}">${icon("explorer")}</button>
    <button type="button" role="tab" aria-selected="false" tabindex="-1" class="activity-bar__item" aria-label="${t("shell.connectionsActivity")}" title="${t("shell.connectionsActivity")}">${icon("connections")}</button>
    <button type="button" role="tab" aria-selected="false" tabindex="-1" class="activity-bar__item" aria-label="${t("shell.generatorActivity")}" title="${t("shell.generatorActivity")}">${icon("generator")}</button>
  </div>
  <div class="activity-bar__global">
    <button type="button" class="activity-bar__item" aria-label="Settings" title="Settings">${icon("settings")}</button>
  </div>
</nav>`,
  },
];

/* ── Overlays ─────────────────────────────────────────────────────────────── */

const OVERLAYS: readonly Specimen[] = [
  {
    id: "context-menu",
    title: "Context menu",
    note: "Code-OSS's menu: 24px rows inset 4px, labels padded 2em so a check mark has its own column, a submenu chevron at the end, hairline separators. The highlighted row takes the menu selection colours; a disabled row keeps its place and words. It arrives in 83ms on opacity alone.",
    cite: "ContextMenu.tsx:96-212 · workbenchContextMenus.ts:305-327 · context-menu.css:7-43",
    plane: "backdrop",
    html: `<div class="context-menu" role="menu" aria-label="sample.parquet Explorer actions">
  <div role="menuitem" class="context-menu__item" data-highlighted=""><span class="context-menu__label">${t("contextMenu.open")}</span></div>
  <div role="menuitem" class="context-menu__item"><span class="context-menu__label">${t("contextMenu.openFresh")}</span></div>
  <div role="menuitem" class="context-menu__item"><span class="context-menu__label">${t("contextMenu.openToSide")}</span></div>
  <div role="separator" class="context-menu__separator"></div>
  <div role="menuitem" class="context-menu__item" aria-haspopup="menu" data-state="closed"><span class="context-menu__label">Copy</span><span class="context-menu__submenu-indicator" aria-hidden="true">${icon("chevron")}</span></div>
  <div role="menuitem" class="context-menu__item"><span class="context-menu__label">${t("contextMenu.copyPath")}</span></div>
  <div role="menuitem" class="context-menu__item"><span class="context-menu__label">${t("contextMenu.copyRelativePath")}</span></div>
</div>
<div class="context-menu" role="menu" aria-label="${t("contextMenu.activityBarAria")}">
  <div role="menuitemcheckbox" aria-checked="true" class="context-menu__item" data-state="checked"><span class="context-menu__check">${icon("check")}</span><span class="context-menu__label">${t("shell.explorerActivity")}</span></div>
  <div role="menuitemcheckbox" aria-checked="false" class="context-menu__item" data-state="unchecked"><span class="context-menu__label">${t("shell.connectionsActivity")}</span></div>
  <div role="menuitemcheckbox" aria-checked="false" aria-disabled="true" class="context-menu__item" data-state="unchecked" data-disabled=""><span class="context-menu__label">${t("shell.generatorActivity")} — ${t("plugins.capabilityMissing")}</span></div>
  <div role="separator" class="context-menu__separator"></div>
  <div role="menuitemcheckbox" aria-checked="true" class="context-menu__item" data-state="checked"><span class="context-menu__check">${icon("check")}</span><span class="context-menu__label">${t("shell.primarySidebar")}</span></div>
</div>`,
  },
  {
    id: "appearance",
    title: "Option cards",
    note: "A radio group drawn as cards: the native radio fills each card invisibly, so a click anywhere chooses and the arrow keys still move. The chosen card spends accent — selection is one of accent's four jobs — and focus rings the card.",
    cite: "AppearanceMenu.tsx:100-127 · chrome.css:78-98",
    plane: "backdrop",
    html: `<div class="appearance-popover" role="dialog" aria-label="${t("appearance.ariaLabel")}">
  <fieldset class="appearance-mode-fieldset">
    <legend>${t("appearance.mode")}</legend>
    <div class="appearance-mode-options">
      ${[["system", "appearance.system", "appearance.systemDetail", true], ["light", "appearance.light", "appearance.lightDetail", false], ["dark", "appearance.dark", "appearance.darkDetail", false]]
        .map(([value, label, detail, active]) => `<label class="appearance-mode-option${active ? " is-active" : ""}">
        <input type="radio" name="ds-appearance-mode" value="${value}"${active ? " checked" : ""}>
        <span class="appearance-mode-option__icon" aria-hidden="true">${icon("customizeLayout")}</span>
        <strong>${t(label as MessageKey)}</strong>
        <small>${t(detail as MessageKey)}</small>
        <span class="appearance-mode-option__check" aria-hidden="true">${icon("check")}</span>
      </label>`).join("\n      ")}
    </div>
  </fieldset>
</div>`,
  },
  {
    id: "quick-input",
    title: "Quick Input",
    note: "The command palette and the anchored structure picker: a 26px filter over 22px option rows. Matches are bold in the list highlight colour; the focused row takes the Quick Input focus colours; a group's name sits on its first row above a hairline. It opens over 250ms from the top centre and closes in 150ms.",
    cite: "CommandCenter.tsx:465-594 · StructuralQuickNavigation.tsx:105-192 · quick-input.css:1-66",
    sample: true,
    plane: "backdrop",
    wide: true,
    html: `<div class="quick-input" role="dialog" aria-label="Go to">
  <div class="quick-input__header"><div class="quick-input__filter">
    <input class="quick-input__input" role="combobox" aria-autocomplete="list" aria-expanded="true" placeholder="Search files and structure" value="am">
  </div></div>
  <div class="quick-input__list" role="listbox">
    <button type="button" role="option" tabindex="-1" aria-selected="true" class="quick-input__row is-focused" title="amount">
      <span class="quick-input__icon" aria-hidden="true">${icon("columnChunk")}</span>
      <span class="quick-input__label"><span class="quick-input__name"><span class="quick-input__highlight">am</span>ount</span><span class="quick-input__description">Row Group 3</span></span>
      <span class="quick-input__separator" aria-hidden="true">Column Chunks</span>
    </button>
    <button type="button" role="option" tabindex="-1" aria-selected="false" class="quick-input__row" title="amount_tax">
      <span class="quick-input__icon" aria-hidden="true">${icon("columnChunk")}</span>
      <span class="quick-input__label"><span class="quick-input__name"><span class="quick-input__highlight">am</span>ount_tax</span><span class="quick-input__description">Row Group 3</span></span>
    </button>
    <button type="button" role="option" tabindex="-1" aria-selected="false" class="quick-input__row has-separator" title="sample.parquet">
      <span class="quick-input__icon" aria-hidden="true">${icon("parquet")}</span>
      <span class="quick-input__label"><span class="quick-input__name">s<span class="quick-input__highlight">am</span>ple.parquet</span><span class="quick-input__description">data</span></span>
      <span class="quick-input__separator" aria-hidden="true">Files</span>
    </button>
  </div>
</div>`,
  },
];

/* ── Inputs ───────────────────────────────────────────────────────────────── */

const INPUTS: readonly Specimen[] = [
  {
    id: "settings-controls",
    title: "Settings controls",
    note: "A 320px select and a 200px text field for numbers (there is no type=number input anywhere): raised fill, action border, focus as a 1px accent outline inset. An invalid value turns the border danger and says why beside the unit.",
    cite: "SettingsWindow.tsx:801-925 · settings.css:690-739",
    layout: "column",
    html: `<select class="settings-control settings-control--enum" aria-label="Code theme">
  <option>Workbench</option><option>Solarized</option><option>Gruvbox</option><option>GitHub</option>
</select>
<span class="settings-control settings-control--number"><input type="text" inputmode="numeric" aria-label="Rows per window" value="200"><span class="settings-control__unit">rows</span></span>
<span class="settings-control settings-control--number"><input type="text" inputmode="numeric" aria-label="Rows per window" aria-invalid="true" value="0"><span class="settings-control__unit">rows</span><span class="settings-control__error" role="alert">Use a whole number from 1 to 10,000.</span></span>`,
  },
  {
    id: "checkboxes",
    title: "Checkboxes",
    note: "Native checkboxes; the only styling is accent-color, so the platform draws the box. A label wraps the input so its words are the hit target.",
    cite: "SettingsWindow.tsx:716-724 · GeneratorSidebar.tsx:145 · settings.css:677-688 · generator.css:18-21",
    layout: "column",
    html: `<label class="settings-row__description settings-row__description--bool"><input type="checkbox" class="settings-row__checkbox" checked><span>Restore open Tabs when a Window reopens</span></label>
<div class="generator-sidebar__checks">
  <label><input type="checkbox" checked><span>customer</span></label>
  <label><input type="checkbox" checked><span>lineitem</span></label>
  <label><input type="checkbox"><span>nation</span></label>
  <label><input type="checkbox" checked><span>orders</span></label>
</div>`,
  },
  {
    id: "fields",
    title: "Sidebar fields",
    note: "Connection and generator fields: an 11px label above a 28px control on the code surface. Focus turns the border and a 1px outline accent.",
    cite: "ConnectionsSidebar.tsx:1099-1106 · workbench.css:174-178",
    plane: "tool",
    layout: "block",
    html: `<label class="connections-sidebar__field"><span>Bucket</span><input value="analytics-landing"></label>
<label class="connections-sidebar__field"><span>Region</span><select><option>eu-central-1</option><option>us-east-1</option></select></label>`,
  },
];

/* ── Feedback ─────────────────────────────────────────────────────────────── */

const FEEDBACK: readonly Specimen[] = [
  {
    id: "spinners",
    title: "Spinners",
    note: "One 13px ring at 1.5px, .8s linear, sized by its context: 11px beside an Explorer row or a step marker, 17px in the loading card, 20px on the welcome page. Under reduced motion it stops.",
    cite: "chrome.css:67-72 · explorer.css:130 · layout-modes.css:76, 169-172",
    html: `<span class="spinner" aria-hidden="true" style="width:11px;height:11px"></span>
<span class="spinner" aria-hidden="true"></span>
<span class="spinner" aria-hidden="true" style="width:17px;height:17px;border-width:2px"></span>
<span class="spinner" aria-hidden="true" style="width:20px;height:20px;border-width:2px"></span>`,
  },
  {
    id: "workers",
    title: "Worker status",
    note: "The Status Bar's one Worker summary: a dot in the status colour (busy pulses at 1.4s) and plain words; it opens the Worker panel. A muted state keeps the default dot.",
    cite: "WorkerAvailabilitySummary.tsx:180-212 · worker-availability.css:4-15",
    plane: "tool",
    html: `<button type="button" class="status-bar__workers" data-tone="ready" aria-label="${t("workerAvailability.summaryLabel")}: ${t("workerAvailability.summaryReadyMany", { count: 2 })}" aria-expanded="false"><span class="status-bar__workers-dot" aria-hidden="true"></span><span class="truncate">${t("workerAvailability.summaryReadyMany", { count: 2 })}</span></button>
<button type="button" class="status-bar__workers" data-tone="busy" aria-label="${t("workerAvailability.summaryLabel")}: ${t("workerAvailability.summaryStarting")}" aria-expanded="false"><span class="status-bar__workers-dot" aria-hidden="true"></span><span class="truncate">${t("workerAvailability.summaryStarting")}</span></button>
<button type="button" class="status-bar__workers" data-tone="failed" aria-label="${t("workerAvailability.summaryLabel")}: ${t("workerAvailability.summaryFailed", { workers: "1 Worker", formats: "1 format" })}" aria-expanded="false"><span class="status-bar__workers-dot" aria-hidden="true"></span><span class="truncate">${t("workerAvailability.summaryFailed", { workers: "1 Worker", formats: "1 format" })}</span></button>
<button type="button" class="status-bar__workers" data-tone="muted" aria-label="${t("workerAvailability.summaryLabel")}: ${t("workerAvailability.summaryNotStarted")}" aria-expanded="false"><span class="status-bar__workers-dot" aria-hidden="true"></span><span class="truncate">${t("workerAvailability.summaryNotStarted")}</span></button>`,
  },
  {
    id: "document-states",
    title: "Page and section states",
    note: "A page or section that is reading says so in a status line; one that failed shows the backend's words verbatim in the evidence face, in danger text, with Retry as its primary action. Nothing retries unasked.",
    cite: "DocumentRenderer.tsx:468-595 · document.css:8-36",
    layout: "block",
    html: `<div class="document-state" role="status" aria-busy="true"><span class="spinner" aria-hidden="true"></span><span>${t("document.pageReading")}</span></div>
<div class="document-state is-failed" role="alert"><p class="document-state__evidence">IO error: unexpected end of file reading Page header at offset 4,182,016</p>${accountAction("retry", t("document.retry"))}</div>`,
  },
  {
    id: "run-outcome",
    title: "Run outcome",
    note: "A finished Run is a quiet summary line behind a 6px light in the run colour with a success halo. A failed Query owns its alert: headline and guidance in plain words, the Session's tables in code, and the backend's message verbatim behind a disclosure.",
    cite: "QueryViews.tsx:115-130 · QueryFailureAlert.tsx · plan-phases.css:342-346 · layout-modes.css:107-114",
    sample: true,
    layout: "block",
    html: `<div class="run-summary" role="status"><span class="status-light is-complete" aria-hidden="true"></span><strong title="run-0002">Run 2</strong><span>${f.duration(842)}</span><span>${f.number(1)} row retained</span><span>${f.number(1)} batch</span></div>
<div class="query-error" role="alert" data-error-category="query">
  <strong>${t("query.failurePlanningHeadline")}</strong>
  <p>${t("query.failurePlanningGuidance")}</p>
  <p class="query-error__tables"><span>${t("query.failureTables")}</span><code>sample</code></p>
  <details class="query-error__detail"><summary>${t("query.failureDetails")}</summary><pre>Schema error: No field named amout. Valid fields are sample.order_id, sample.amount, sample.order_date.</pre></details>
</div>`,
  },
  {
    id: "loading-card",
    title: "Loading card",
    note: "A raised card centred on a faint accent glow while a surface waits on work it cannot show yet; its skeleton lines pulse, staggered. Inside a Tool it flattens to a spinner and words.",
    cite: "WorkbenchLoadingState.tsx · layout-modes.css:70-82 · tool-page.css:157-161",
    wide: true,
    layout: "block",
    html: `<div class="workbench-loading-state" role="status" aria-live="polite" aria-busy="true" style="height:230px">
  <div class="workbench-loading-state__card">
    <div class="workbench-loading-state__heading">
      <span class="workbench-loading-state__spinner"><span class="spinner" aria-hidden="true"></span></span>
      <div><strong>${t("workspace.openingTitle")}</strong><p>${t("workspace.openingMessage")}</p></div>
    </div>
    <div class="workbench-loading-state__skeleton" aria-hidden="true"><span></span><span></span><span></span></div>
  </div>
</div>`,
  },
  {
    id: "opening",
    title: "Opening status",
    note: "An Open in progress names its phase, sweeps an indeterminate 2px line (there is no determinate progress bar anywhere), and lists its counters in the evidence face. A failed Open keeps the same card and states the reason in danger text.",
    cite: "OpenAttemptProgress.tsx:139-226 · opening.css",
    sample: true,
    wide: true,
    layout: "block",
    html: `<section class="opening-page__status" aria-label="${t("workspace.openStatus")}">
  <div role="status" aria-live="polite" aria-atomic="true">
    <div class="opening-page__status-heading">
      <span class="opening-page__indicator" aria-hidden="true"><span class="spinner" aria-hidden="true"></span></span>
      <strong>${t("workspace.openPhaseMetadata")}</strong>
      <span class="opening-page__live" aria-hidden="true">${t("workspace.openInProgress")}</span>
    </div>
    <div class="opening-page__activity" aria-hidden="true"><span></span></div>
  </div>
  <dl class="opening-page__details">
    <div><dt>${t("workspace.openRequests")}</dt><dd>${f.number(12)}</dd></div>
    <div><dt>${t("workspace.openDownloaded")}</dt><dd>${f.bytes(FOOTER_BYTES + 65_536)}</dd></div>
    <div><dt>${t("workspace.openElapsed")}</dt><dd>${f.duration(1_480)}</dd></div>
  </dl>
</section>`,
  },
  {
    id: "generation-flow",
    title: "Step rail",
    note: "A generation's steps: done in the generation colour, current in accent with a spinner, pending neutral, stopped in warning. When the job completes, the whole rail turns to success.",
    cite: "GenerationTabPage.tsx:226-264 · generator.css:93-120",
    layout: "block",
    html: `<ol class="generation-flow" aria-label="${t("generator.flowAria")}">
  <li class="generation-flow__step is-done"><span class="generation-flow__marker" aria-hidden="true">${icon("check")}</span><span class="generation-flow__label" aria-hidden="true">${t("generator.step.prepare")}</span><span class="visually-hidden">${t("generator.flowStepDone", { step: t("generator.step.prepare") })}</span></li>
  <li class="generation-flow__step is-current" aria-current="step"><span class="generation-flow__marker" aria-hidden="true"><span class="spinner" aria-hidden="true"></span></span><span class="generation-flow__label" aria-hidden="true">${t("generator.step.generate")}</span><span class="visually-hidden">${t("generator.flowStepCurrent", { step: t("generator.step.generate") })}</span></li>
  <li class="generation-flow__step is-pending"><span class="generation-flow__marker" aria-hidden="true">3</span><span class="generation-flow__label" aria-hidden="true">${t("generator.step.finalize")}</span><span class="visually-hidden">${t("generator.flowStepPending", { step: t("generator.step.finalize") })}</span></li>
</ol>
<ol class="generation-flow is-complete" aria-label="${t("generator.flowAria")}">
  ${(["prepare", "generate", "finalize", "publish"] as const).map((step) => `<li class="generation-flow__step is-done"><span class="generation-flow__marker" aria-hidden="true">${icon("check")}</span><span class="generation-flow__label" aria-hidden="true">${t(`generator.step.${step}`)}</span><span class="visually-hidden">${t("generator.flowStepDone", { step: t(`generator.step.${step}`) })}</span></li>`).join("\n  ")}
</ol>`,
  },
  {
    id: "warnings",
    title: "Caveats",
    note: "Caveats on a reading are a disclosure in warning colours that counts them in its summary. Warning colour is for refusals, failed reads and readings that need a caveat — never for a deliberate bound.",
    cite: "AccountGridPage.tsx:243-274 · layout-modes.css:21-26 · account-grid.css:1026-1030",
    sample: true,
    layout: "block",
    html: `<details class="evidence-warnings is-standalone" open><summary>2 caveats on this reading</summary><ul><li>Statistics are absent for 2 of 12 columns; their bounds are not shown.</li><li>The Page Index covers 6 of 8 Row Groups.</li></ul></details>`,
  },
  {
    id: "banners",
    title: "Banner and surface failure",
    note: "A Window-level error floats 58px under the window top, centred, in danger colours with a popover shadow (shown here in flow). A view that failed to render keeps the rest of the Workbench usable and offers to retry only the display.",
    cite: "ErrorBanner.tsx · WorkbenchSurfaceBoundary.tsx:45 · workbench.css:12-14 · workbenchSurfaceBoundary.css:4-9",
    wide: true,
    layout: "block",
    html: `<div class="error-banner" role="alert" data-error-category="workspace">${glyph("workbench.warning")}<span>${t("workspace.editorWindowUnavailable")}</span><button>${t("error.dismiss")}</button></div>
<section class="workbench-surface-failure" data-surface-failure="file" role="alert">
  <strong>${t("surfaceFailure.fileTitle")}</strong>
  <p>${t("surfaceFailure.body")}</p>
  <button type="button">${t("surfaceFailure.retry")}</button>
  <p class="workbench-surface-failure__hint">${t("surfaceFailure.retryHint")}</p>
</section>`,
  },
  {
    id: "empty",
    title: "Empty and unavailable",
    note: "An empty surface names what is missing and, where one exists, the one action that fills it. A scope the Preview cannot serve says so with its reason and code — absence is a reasoned state, never a blank or a zero.",
    cite: "RunEvidence.tsx RunProfile · query-run.css run-view · document.css:404-419",
    wide: true,
    layout: "block",
    html: `<div class="run-view run-view--empty" role="status" style="min-height:120px"><p>${t("run.profileOff", { name: "Run 3" })}</p><button type="button" class="control-button">${t("run.useThisSqlWithMetrics")}</button></div>
<div class="document-rows-unavailable" role="status">${icon("unavailable")}<div><strong>${t("document.rowsUnavailableTitle")}</strong><p>This scope's rows cannot be located from the retained structure: the Page carries no row range.</p><code>pageRowRangeUnknown</code></div></div>`,
  },
];

/* ── Pattern: the Inspection Document page ────────────────────────────────── */

type Fact = readonly ["lead" | "support" | "trace", string, string];

function factsLine(tone: string, iconName: string, title: string, facts: readonly Fact[], extra: { coverage?: string; provenance?: string } = {}): string {
  return `<article class="account-card is-${tone} is-body-facts" aria-label="${title}">
      <header class="account-card__header">
        <div class="account-card__disclose">
          <span class="account-card__icon" aria-hidden="true">${icon(iconName)}</span>
          <span class="account-card__title">${title}</span>${extra.coverage ? `
          ${extra.coverage}` : ""}
        </div>
      </header>
      <div class="account-card__body">
        <dl class="account-facts is-line" aria-label="${title}">
          ${facts.map(([rank, term, value]) => `<div class="account-fact is-rank-${rank}"><dt class="account-fact__term">${term}</dt><dd class="account-fact__value" title="${value.replace(/<[^>]+>/g, "").replace(/\s+/g, " ").trim()}">${value}</dd></div>`).join("\n          ")}
        </dl>
      </div>${extra.provenance ? `
      <footer class="account-card__footer">${extra.provenance}</footer>` : ""}
    </article>`;
}

const DOCUMENT_PAGE = `<div class="workspace-column is-active is-level-file">
  <div class="document-tab-drop-target">
    <div class="pane-managed-navigation">
      <div class="pane-tab-bar">
        <div class="pane-local-tabs" role="tablist" aria-label="Column 1 tabs">
        ${editorTab({ name: "sample.parquet", iconHtml: icon("parquet"), active: true })}
        </div>
        <div class="pane-tab-bar__group-handle" aria-hidden="true"></div>
        <div class="pane-tab-bar__actions"><button type="button" aria-label="Split" title="Split">${icon("split")}</button></div>
      </div>
      <div class="session-navigation" data-no-text-selection="">
        <div class="session-route-bar">
          <nav class="structural-breadcrumbs" aria-label="Breadcrumb"><ol>
            ${crumb("file", "parquet", "sample.parquet", true)}
          </ol></nav>
        </div>
      </div>
    </div>
  </div>
  <div class="session-page-scroll is-flow">
  <div class="session-page-content is-flow">
  <div class="account-page document-page">
    <div class="account-page__identity">
      <div class="account-subject is-file">
        <span class="account-subject__emblem" aria-hidden="true">${icon("parquet")}</span>
        <span class="account-subject__copy">
          <span class="eyebrow">Parquet file</span>
          <span class="account-subject__name">
            <h1 title="sample.parquet">sample.parquet</h1>
            <span class="account-subject__badges"><span class="document-page-tags">${tag("neutral", "Parquet v2")}</span></span>
          </span>
        </span>
      </div>
      <div class="account-page__actions">
        ${pageReads()}
      </div>
    </div>
    <div class="account-page__claims">
      ${kpiStrip()}
    </div>
    <div class="account-page__grid">
    ${factsLine("file", "dataFile", "File", [
      ["lead", "Size", f.bytes(FILE_BYTES)],
      ["support", "Footer", f.bytes(FOOTER_BYTES)],
      ["support", "Created by", "<code>parquet-rs version 59.3.0</code>"],
      ["trace", "Magic", "<code>PAR1</code>"],
    ], { provenance: provenance("provenance.sourceArtifact") })}
    ${factsLine("schema", "schema", "Schema", [
      ["lead", "Columns", f.number(12)],
      ["support", "Leaf fields", f.number(14)],
      ["support", "Types", `<span class="document-list is-dot">${storageTag("INT64", "storage.data-type.number", " is-type is-physical")}${storageTag("BYTE_ARRAY", "storage.data-type.text", " is-type is-physical")}${storageTag("BOOLEAN", "storage.data-type.boolean", " is-type is-physical")}</span>`],
    ])}
    ${factsLine("level-1", "rowGroup", "Row Groups", [
      ["lead", "Row Groups", f.number(ROW_GROUPS)],
      ["support", "Rows each", f.number(ROWS / ROW_GROUPS)],
      ["trace", "Sorting columns", "none declared"],
    ])}
    <article class="account-card is-level-1 is-body-picture is-wide" aria-label="Row Group sizes">
      <header class="account-card__header">
        <div class="account-card__disclose">
          <span class="account-card__icon" aria-hidden="true">${icon("rowGroup")}</span>
          <span class="account-card__title">Row Group sizes</span>
          ${coverageChip("bounded", t("coverage.prefix", { shown: f.number(ROW_GROUP_COMPRESSED.length), total: f.number(ROW_GROUPS) }))}
        </div>
        <div class="account-card__actions">${accountAction("reveal", "Show all Row Groups", ' aria-pressed="false"')}</div>
      </header>
      <div class="account-card__body">
        ${rowGroupBars()}
        <p class="account-card__cut">${t("account.cutOfDeclared", { declared: f.number(ROW_GROUP_COMPRESSED.length), hidden: f.number(ROW_GROUPS - ROW_GROUP_COMPRESSED.length) })}</p>
      </div>
    </article>
    </div>
    <footer class="account-boundary" aria-label="${t("account.boundary")}">
      <div class="account-boundary__title"><span aria-hidden="true">${icon("evidence")}</span><strong>${t("account.boundary")}</strong><span class="account-boundary__scope">this page's reads</span></div>
      <dl class="account-boundary__reads">
        <div class="is-rank-lead"><dt>Footer read</dt><dd>${f.bytes(FOOTER_BYTES + 8)}</dd></div>
        <div class="is-rank-support"><dt>${t("workspace.openRequests")}</dt><dd>${f.number(2)}</dd></div>
        <div class="is-rank-trace"><dt>Read time</dt><dd>${f.duration(38)}</dd></div>
      </dl>
      <details class="evidence-warnings is-standalone"><summary>1 caveat on this reading</summary><ul><li>Statistics are absent for 2 of 12 columns; their bounds are not shown.</li></ul></details>
    </footer>
  </div>
  </div>
  </div>
</div>`;

const PATTERNS: readonly Specimen[] = [
  {
    id: "inspection-document",
    title: "A Parquet file's landing page",
    note: "Read top to bottom as a descent from conclusions to bytes: identity and reads, the claims band, spec lines (one line per account, a 236px label column, alternate lines banded), one picture of the parts, then the boundary account of what the page itself read. Sections are unframed and open on one rule; nothing is elevated.",
    cite: "AccountGridPage.tsx:56-274 · DocumentRenderer.tsx:237-383 · account-grid.css · ADR-0156, ADR-0157, ADR-0175, ADR-0177",
    sample: true,
    wide: true,
    plane: "backdrop",
    layout: "block",
    html: DOCUMENT_PAGE,
  },
];

export const SPECIMEN_GROUPS: Readonly<Record<string, readonly Specimen[]>> = {
  actions: ACTIONS,
  tags: TAGS,
  figures: FIGURES,
  navigation: NAVIGATION,
  overlays: OVERLAYS,
  inputs: INPUTS,
  feedback: FEEDBACK,
  document: PATTERNS,
};

/* ── Content: the product's formatters, run live ──────────────────────────── */

export interface FormatterExample {
  readonly name: string;
  readonly rule: string;
  readonly examples: readonly (readonly [string, string])[];
}

export const FORMATTER_EXAMPLES: readonly FormatterExample[] = [
  { name: "number", rule: "Grouped integer.", examples: [["1234567", f.number(1_234_567)], ["131072", f.number(131_072)]] },
  { name: "wholeNumber", rule: "Exact, including 64-bit values a JS number cannot hold.", examples: [["9007199254740993n", f.wholeNumber(9_007_199_254_740_993n)]] },
  { name: "compact", rule: "Compact notation, at most one decimal.", examples: [["1234", f.compact(1_234)], ["1500000", f.compact(1_500_000)], ["2.5e9", f.compact(2.5e9)]] },
  {
    name: "bytes",
    rule: "Binary IEC units, never kB or MB. A byte is whole; a scaled value takes two decimals below 10, one below 100, none from 100. Zero is 0 B; a negative or unknown size is an em dash.",
    examples: [["4", f.bytes(4)], ["1023", f.bytes(1_023)], ["1536", f.bytes(1_536)], ["24576", f.bytes(24_576)], ["346300", f.bytes(346_300)], [String(FILE_BYTES), f.bytes(FILE_BYTES)], ["0", f.bytes(0)], ["-1", f.bytes(-1)]],
  },
  { name: "duration", rule: "Whole milliseconds below a second, then seconds with two decimals; never minutes.", examples: [["842", f.duration(842)], ["1500", f.duration(1_500)], ["65000", f.duration(65_000)]] },
  { name: "factor", rule: "Two decimals and ×, no space; not finite is an em dash.", examples: [["3.2109", f.factor(3.2109)], ["0.5", f.factor(0.5)], ["Infinity", f.factor(Number.POSITIVE_INFINITY)]] },
  { name: "ratio", rule: "A zero or missing denominator is an em dash, never Infinity.", examples: [["ratio(162212000, 50532118)", f.ratio(UNCOMPRESSED_BYTES, FILE_BYTES)], ["ratio(10, 0)", f.ratio(10, 0)]] },
  { name: "sourceDateTime", rule: "Medium date and time in the reader's zone; an unparsable string is shown verbatim.", examples: [["2026-10-14T08:30:05Z", f.sourceDateTime("2026-10-14T08:30:05Z")], ["not a date", f.sourceDateTime("not a date")]] },
];

/** Catalog strings shown verbatim in the Content section. */
export const VOCABULARY: readonly (readonly [string, string])[] = (
  [
    "coverage.window",
    "coverage.prefix",
    "coverage.completeOf",
    "coverage.loaded",
    "coverage.notRetained",
    "coverage.unavailable",
    "coverage.conflict",
    "coverage.pending",
    "account.cutOfDeclared",
    "ledger.shareBelow",
    "table.windowRange",
    "table.windowRangeMore",
  ] as const satisfies readonly MessageKey[]
).map((key) => [key, en[key]] as const);
