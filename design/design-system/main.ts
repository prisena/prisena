/// <reference types="vite/client" />
/**
 * Prisena design-system reference: a living page over the application's own
 * stylesheet.
 *
 * Nothing here restates a value. Token names and their source notes are parsed
 * from the token sheets; values are read back from the browser's cascade in one
 * probe document per theme; mark drawings come from the compiled Semantic Mark
 * catalog; usage counts come from the stylesheets themselves.
 *
 * Each probe is its own document because the theme attribute has to sit on the
 * same root the tokens are declared on, exactly as `src/theme/index.tsx` puts it
 * on <html>: an alias such as `--icon-parquet: var(--mark-target-apache-parquet)`
 * is resolved where it is declared and then inherited, so a nested
 * `[data-theme="light"]` container would inherit the dark resolution.
 */
import "@vscode/codicons/dist/codicon.css";
import "../../src/styles.css";
import "./design-system.css";
import tokensSource from "../../src/styles/tokens.css?raw";
import marksSource from "../../src/generated/semanticMarks.css?raw";
import codeThemesSource from "../../src/styles/code-themes.css?raw";
import {
  SEMANTIC_MARK_BY_ID,
  SEMANTIC_MARKS,
  STORAGE_MARK_BINDINGS,
  STRUCTURE_MARK_BINDINGS,
  WORKBENCH_ICON_BINDINGS,
  type SemanticMark,
  type SemanticMarkRendition,
} from "../../src/generated/semanticMarks";
import {
  COLOR_FAMILIES,
  SCALE_GROUPS,
  curatedTokenNames,
  type ColorGroup,
  type TokenNote,
} from "./catalog";
import { FORMATTER_EXAMPLES, SPECIMEN_GROUPS, VOCABULARY, type Specimen } from "./specimens";

/* ── Sources ─────────────────────────────────────────────────────────────── */

const TOKEN_SHEETS = [
  { file: "src/styles/tokens.css", source: tokensSource },
  { file: "src/generated/semanticMarks.css", source: marksSource },
] as const;

/** Every stylesheet the product ships, for usage counts. */
const STYLE_SOURCES = import.meta.glob<string>(
  ["../../src/**/*.css", "../../plugins/formats/*/frontend/**/*.css"],
  { query: "?raw", import: "default", eager: true },
);

const MARK_GRAPH = /graph ([0-9a-f]+)/.exec(marksSource)?.[1] ?? "unknown";

/* ── Parsing the token sheets ────────────────────────────────────────────── */

interface Declaration {
  readonly name: string;
  readonly value: string;
  readonly note: string | null;
  /** The block comment that opens this declaration's run, if any. */
  readonly group: string | null;
  readonly line: number;
}

interface Block {
  readonly selector: string;
  readonly declarations: readonly Declaration[];
}

const DECLARATION = /^(--[\w-]+)\s*:\s*(.*?)\s*;\s*(?:\/\*\s*(.*?)\s*\*\/)?\s*$/;

function cleanComment(lines: readonly string[]): string {
  return lines
    .map((line) => line.replace(/^\s*\/?\*+\s?/, "").replace(/\*+\/\s*$/, "").trim())
    .join(" ")
    .replace(/\s+/g, " ")
    .trim();
}

/**
 * A line reader for the shape the token sheets are written in: one rule per
 * block, one custom property per line, a block comment opening each run and an
 * optional trailing comment naming the declaration's source. A blank line ends
 * a run. Nested blocks are skipped, never misread as tokens.
 */
function parseBlocks(source: string): Block[] {
  const blocks: Block[] = [];
  const lines = source.split("\n");
  let pendingSelector = "";
  let depth = 0;
  let current: { selector: string; declarations: Declaration[] } | null = null;
  let comment: string[] | null = null;
  let group: string | null = null;

  for (let index = 0; index < lines.length; index += 1) {
    let text = lines[index];
    if (comment !== null) {
      const end = text.indexOf("*/");
      if (end === -1) {
        comment.push(text);
        continue;
      }
      comment.push(text.slice(0, end));
      group = cleanComment(comment);
      comment = null;
      text = text.slice(end + 2);
    }
    if (lines[index].trim() === "") {
      group = null;
      continue;
    }
    let trimmed = text.trim();
    while (trimmed.startsWith("/*")) {
      const end = trimmed.indexOf("*/");
      if (end === -1) {
        comment = [trimmed.slice(2)];
        trimmed = "";
        break;
      }
      group = cleanComment([trimmed.slice(2, end)]);
      trimmed = trimmed.slice(end + 2).trim();
    }
    if (trimmed === "") continue;

    if (depth === 0) {
      const open = trimmed.indexOf("{");
      if (open === -1) {
        pendingSelector += ` ${trimmed}`;
        continue;
      }
      const selector = `${pendingSelector} ${trimmed.slice(0, open)}`.trim();
      pendingSelector = "";
      if (trimmed.indexOf("}", open) !== -1) {
        blocks.push({ selector, declarations: [] });
        continue;
      }
      current = { selector, declarations: [] };
      depth = 1;
      group = null;
      continue;
    }
    if (trimmed.startsWith("}")) {
      depth -= 1;
      if (depth === 0 && current !== null) {
        blocks.push(current);
        current = null;
        group = null;
      }
      continue;
    }
    if (depth === 1 && current !== null) {
      const match = DECLARATION.exec(trimmed);
      if (match) {
        current.declarations.push({ name: match[1], value: match[2], note: match[3] ?? null, group, line: index + 1 });
        continue;
      }
    }
    if (trimmed.endsWith("{")) depth += 1;
  }
  return blocks;
}

const ROOT = ":root";
const LIGHT = '[data-theme="light"]';
const INACTIVE = ':root:not([data-theme="light"])[data-window-active="false"]';
const CODE_THEME_SELECTOR = /^:root\[data-code-theme="([\w-]+)"\]\[data-theme="(dark|light)"\]$/;

interface TokenRecord {
  readonly name: string;
  readonly file: string;
  readonly base: Declaration;
  light: Declaration | null;
  inactive: Declaration | null;
  readonly codeThemes: Map<string, Declaration>;
}

interface TokenIndex {
  readonly tokens: readonly TokenRecord[];
  readonly byName: ReadonlyMap<string, TokenRecord>;
  readonly codeThemeNames: readonly string[];
  readonly extraLight: readonly Declaration[];
}

function buildTokenIndex(): TokenIndex {
  const tokens: TokenRecord[] = [];
  const byName = new Map<string, TokenRecord>();
  const extraLight: Declaration[] = [];
  for (const sheet of TOKEN_SHEETS) {
    const blocks = parseBlocks(sheet.source);
    for (const block of blocks.filter((item) => item.selector === ROOT)) {
      for (const declaration of block.declarations) {
        if (byName.has(declaration.name)) continue;
        const record: TokenRecord = {
          name: declaration.name,
          file: sheet.file,
          base: declaration,
          light: null,
          inactive: null,
          codeThemes: new Map(),
        };
        tokens.push(record);
        byName.set(record.name, record);
      }
    }
    for (const block of blocks) {
      if (block.selector !== LIGHT && block.selector !== INACTIVE) continue;
      for (const declaration of block.declarations) {
        const record = byName.get(declaration.name);
        if (record === undefined) {
          if (block.selector === LIGHT) extraLight.push(declaration);
          continue;
        }
        if (block.selector === LIGHT) record.light = declaration;
        else record.inactive = declaration;
      }
    }
  }
  const codeThemeNames = new Set<string>();
  for (const block of parseBlocks(codeThemesSource)) {
    const match = CODE_THEME_SELECTOR.exec(block.selector);
    if (!match) continue;
    codeThemeNames.add(match[1]);
    for (const declaration of block.declarations) {
      byName.get(declaration.name)?.codeThemes.set(`${match[1]}/${match[2]}`, declaration);
    }
  }
  return { tokens, byName, codeThemeNames: ["workbench", ...codeThemeNames], extraLight };
}

/** How many times each custom property is read through `var()` across the shipped CSS. */
function countUses(): Map<string, number> {
  const uses = new Map<string, number>();
  const reference = /var\(\s*(--[\w-]+)/g;
  for (const source of Object.values(STYLE_SOURCES)) {
    for (const match of source.matchAll(reference)) uses.set(match[1], (uses.get(match[1]) ?? 0) + 1);
  }
  return uses;
}

/* ── Probes: the cascade, one document per theme ─────────────────────────── */

type Theme = "dark" | "light";
const THEMES: readonly Theme[] = ["dark", "light"];

interface Probe {
  readonly theme: Theme;
  read(name: string): string;
}

async function openProbe(theme: Theme, codeTheme: string, host: HTMLElement): Promise<Probe> {
  const frame = document.createElement("iframe");
  frame.className = "ds-probe";
  frame.title = `${theme} token probe`;
  frame.tabIndex = -1;
  frame.setAttribute("aria-hidden", "true");
  frame.srcdoc =
    `<!doctype html><html data-theme="${theme}" data-code-theme="${codeTheme}" style="color-scheme:${theme}">` +
    `<head><link rel="stylesheet" href="/src/styles.css"></head><body></body></html>`;
  const loaded = new Promise<void>((resolve) => frame.addEventListener("load", () => resolve(), { once: true }));
  host.append(frame);
  await loaded;
  const view = frame.contentWindow;
  const root = frame.contentDocument?.documentElement;
  if (!view || !root) throw new Error("A token probe did not load.");
  const style = view.getComputedStyle(root);
  if (style.getPropertyValue("--surface-workbench").trim() === "") {
    throw new Error("The token probe found no tokens: is the page served by the Vite dev server?");
  }
  return { theme, read: (name) => style.getPropertyValue(name).trim() };
}

/* ── Colour arithmetic ───────────────────────────────────────────────────── */

interface Rgba {
  readonly r: number;
  readonly g: number;
  readonly b: number;
  readonly a: number;
}

function parseComputedColor(text: string): Rgba | null {
  const rgb = /^rgba?\(([^)]+)\)$/.exec(text);
  if (rgb) {
    const parts = rgb[1].split(/[\s,/]+/).filter(Boolean).map(Number);
    if (parts.length < 3 || parts.some(Number.isNaN)) return null;
    return { r: parts[0], g: parts[1], b: parts[2], a: parts[3] ?? 1 };
  }
  const srgb = /^color\(srgb ([^)]+)\)$/.exec(text);
  if (srgb) {
    const parts = srgb[1].split(/[\s/]+/).filter(Boolean).map(Number);
    if (parts.length < 3 || parts.some(Number.isNaN)) return null;
    return { r: parts[0] * 255, g: parts[1] * 255, b: parts[2] * 255, a: parts[3] ?? 1 };
  }
  return null;
}

let evaluator: HTMLSpanElement | null = null;

/** A token's value as a colour, or null when it is not one. */
function evaluateColor(value: string): Rgba | null {
  if (value === "" || !CSS.supports("color", value)) return null;
  if (evaluator === null) {
    evaluator = document.createElement("span");
    evaluator.hidden = true;
    document.body.append(evaluator);
  }
  evaluator.style.color = "";
  evaluator.style.color = value;
  return parseComputedColor(getComputedStyle(evaluator).color);
}

function over(top: Rgba, ground: Rgba): Rgba {
  const a = top.a;
  return { r: top.r * a + ground.r * (1 - a), g: top.g * a + ground.g * (1 - a), b: top.b * a + ground.b * (1 - a), a: 1 };
}

function luminance({ r, g, b }: Rgba): number {
  const linear = (channel: number) => {
    const value = channel / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
}

function contrast(ink: Rgba, ground: Rgba): number {
  const solidGround = ground.a < 1 ? over(ground, { r: 0, g: 0, b: 0, a: 1 }) : ground;
  const solidInk = ink.a < 1 ? over(ink, solidGround) : ink;
  const [high, low] = [luminance(solidInk), luminance(solidGround)].sort((x, y) => y - x);
  return (high + 0.05) / (low + 0.05);
}

function contrastGrade(ratio: number): string {
  if (ratio >= 7) return "AAA";
  if (ratio >= 4.5) return "AA";
  if (ratio >= 3) return "AA large";
  return "below 3:1";
}

/* ── DOM helpers ─────────────────────────────────────────────────────────── */

type Child = Node | string | null | undefined | false;

function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attributes: Readonly<Record<string, string | undefined>> | null = null,
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  if (attributes) {
    for (const [key, value] of Object.entries(attributes)) if (value !== undefined) element.setAttribute(key, value);
  }
  for (const child of children) if (child !== null && child !== undefined && child !== false) element.append(child);
  return element;
}

function mount(id: string, ...children: Child[]): void {
  const host = document.getElementById(id);
  if (!host) throw new Error(`Missing mount point #${id}`);
  host.replaceChildren(...children.filter((child): child is Node | string => child !== null && child !== undefined && child !== false));
}

const code = (text: string) => h("code", null, text);

/* ── Page state ──────────────────────────────────────────────────────────── */

type Appearance = "system" | Theme;
const APPEARANCE_KEY = "prisena-design-system:appearance";
const CODE_THEME_KEY = "prisena-design-system:code-theme";
const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");

function storedAppearance(): Appearance {
  const stored = localStorage.getItem(APPEARANCE_KEY);
  return stored === "dark" || stored === "light" ? stored : "system";
}

/** The same projection `src/theme/index.tsx` makes onto the document root. */
function applyAppearance(mode: Appearance, codeTheme: string): void {
  const root = document.documentElement;
  const resolved: Theme = mode === "system" ? (darkQuery.matches ? "dark" : "light") : mode;
  root.dataset.theme = resolved;
  root.dataset.themePreference = mode;
  root.dataset.codeTheme = codeTheme;
  root.style.colorScheme = resolved;
}

interface PageState {
  readonly index: TokenIndex;
  readonly uses: ReadonlyMap<string, number>;
  readonly curated: ReadonlyMap<string, { group: string; note: TokenNote }>;
  probes: Record<Theme, Probe>;
  codeTheme: string;
  appearance: Appearance;
}

/* ── Appearance controls ─────────────────────────────────────────────────── */

function renderAppearanceControls(state: PageState, onCodeTheme: (codeTheme: string) => void): void {
  const options: readonly { value: Appearance; label: string }[] = [
    { value: "system", label: "System" },
    { value: "light", label: "Light" },
    { value: "dark", label: "Dark" },
  ];
  const buttons = options.map((option) => {
    const button = h("button", { type: "button", class: "ds-segment", "aria-pressed": String(state.appearance === option.value) }, option.label);
    button.addEventListener("click", () => {
      state.appearance = option.value;
      localStorage.setItem(APPEARANCE_KEY, option.value);
      applyAppearance(state.appearance, state.codeTheme);
      for (const [other, candidate] of buttons.entries()) candidate.setAttribute("aria-pressed", String(options[other].value === option.value));
    });
    return button;
  });
  const select = h("select", { class: "ds-select", "aria-label": "Code theme" });
  for (const name of state.index.codeThemeNames) {
    const option = h("option", { value: name }, name === "workbench" ? "Workbench code" : `${name[0].toUpperCase()}${name.slice(1)} code`);
    option.selected = name === state.codeTheme;
    select.append(option);
  }
  select.addEventListener("change", () => onCodeTheme(select.value));
  mount(
    "ds-appearance",
    h("div", { class: "ds-segmented", role: "group", "aria-label": "Appearance" }, ...buttons),
    select,
  );
  darkQuery.addEventListener("change", () => {
    if (state.appearance === "system") applyAppearance("system", state.codeTheme);
  });
}

/* ── Colour sections ─────────────────────────────────────────────────────── */

function aliasOf(value: string): string | null {
  return /^var\((--[\w-]+)\)$/.exec(value)?.[1] ?? null;
}

function swatch(state: PageState, group: ColorGroup, token: TokenNote): HTMLElement {
  const record = state.index.byName.get(token.name);
  const values = THEMES.map((theme) => state.probes[theme].read(token.name));
  const grounds = THEMES.map((theme) => state.probes[theme].read("--surface-workbench"));
  const chips = THEMES.map((theme, position) => {
    const style = `--ds-ground:${grounds[position]};--ds-ink:${values[position] || "transparent"}`;
    const label = theme === "dark" ? "Dark" : "Light";
    if (group.kind === "text") {
      return h("div", { class: "ds-chip ds-chip--text", style, title: `${label}: ${values[position]}` }, h("span", null, "Aa 0123"));
    }
    if (group.kind === "border") {
      return h("div", { class: "ds-chip ds-chip--border", style, title: `${label}: ${values[position]}` }, h("span", null));
    }
    return h("div", { class: "ds-chip ds-chip--fill", style, title: `${label}: ${values[position]}` });
  });

  const meta = h("dl", { class: "ds-swatch__values" });
  THEMES.forEach((theme, position) => {
    const ink = evaluateColor(values[position]);
    const ground = evaluateColor(grounds[position]);
    const tool = evaluateColor(state.probes[theme].read("--surface-tool"));
    let ratio: Child = null;
    if (group.kind === "text" && ink && ground && tool) {
      const onEditor = contrast(ink, ground);
      const onTool = contrast(ink, tool);
      ratio = h(
        "span",
        { class: "ds-ratio", "data-grade": contrastGrade(Math.min(onEditor, onTool)), title: "Contrast on the Editor plane / on the Tool plane" },
        `${onEditor.toFixed(1)} / ${onTool.toFixed(1)} : 1`,
      );
    }
    meta.append(h("dt", null, theme === "dark" ? "Dark" : "Light"), h("dd", null, values[position] || "—", ratio));
  });

  const alias = record ? aliasOf(record.base.value) : null;
  const missing = record === undefined;
  return h(
    "figure",
    { class: "ds-swatch", id: `token${token.name}`, "data-missing": missing ? "true" : undefined },
    h("div", { class: "ds-swatch__chips" }, ...chips),
    h(
      "figcaption",
      { class: "ds-swatch__meta" },
      h("code", { class: "ds-token-name" }, token.name),
      h("span", { class: "ds-swatch__role" }, token.role),
      alias ? h("span", { class: "ds-swatch__alias" }, "alias of ", code(alias)) : null,
      missing ? h("span", { class: "ds-swatch__alias ds-warning-text" }, "Not declared in the token sheets") : null,
      meta,
    ),
  );
}

function renderColors(state: PageState): void {
  const families = COLOR_FAMILIES.map((family) =>
    h(
      "div",
      { class: "ds-family", id: family.id },
      h("h3", { class: "ds-family__title" }, family.title),
      h("p", { class: "ds-lede ds-lede--small" }, family.lede),
      ...family.groups.map((group) =>
        h(
          "section",
          { class: "ds-group", "aria-labelledby": `group-${group.id}` },
          h("h4", { class: "ds-group__title", id: `group-${group.id}` }, group.title),
          h("p", { class: "ds-group__lede" }, group.lede),
          h("div", { class: group.ramp ? "ds-swatches ds-swatches--ramp" : "ds-swatches" }, ...group.tokens.map((token) => swatch(state, group, token))),
        ),
      ),
    ),
  );
  mount("ds-colors", ...families);
}

/* ── Scales ──────────────────────────────────────────────────────────────── */

function scaleTokens(id: string): readonly TokenNote[] {
  return SCALE_GROUPS.find((group) => group.id === id)?.tokens ?? [];
}

function valuePair(state: PageState, name: string): HTMLElement {
  const dark = state.probes.dark.read(name);
  const light = state.probes.light.read(name);
  return dark === light
    ? h("span", { class: "ds-value" }, dark || "—")
    : h("span", { class: "ds-value" }, h("span", null, `dark ${dark}`), h("span", null, `light ${light}`));
}

function renderTypography(state: PageState): void {
  const rootFamily = getComputedStyle(document.documentElement).fontFamily;
  const sizes = scaleTokens("type-scale").filter((token) => token.name.startsWith("--font-size"));
  const mono = scaleTokens("type-scale").find((token) => token.name === "--font-mono");
  mount(
    "ds-type-families",
    h(
      "div",
      { class: "ds-family-cards" },
      h(
        "figure",
        { class: "ds-type-card" },
        h("div", { class: "ds-type-card__sample" }, "Inspect what the file says."),
        h("figcaption", null, h("span", { class: "eyebrow" }, "Interface"), code(rootFamily), h("span", { class: "ds-muted" }, "The system face at 13px, font-synthesis off, antialiased. Declared on :root, not as a token.")),
      ),
      h(
        "figure",
        { class: "ds-type-card" },
        h("div", { class: "ds-type-card__sample ds-type-card__sample--mono" }, "1,048,576 rows · s3://bucket/part-0.parquet"),
        h("figcaption", null, h("span", { class: "eyebrow" }, "Evidence"), code(state.probes.dark.read("--font-mono")), h("span", { class: "ds-muted" }, mono?.role ?? "")),
      ),
    ),
  );
  mount(
    "ds-type-scale",
    h(
      "table",
      { class: "ds-scale-table" },
      h("thead", null, h("tr", null, h("th", null, "Token"), h("th", null, "Size"), h("th", null, "Role"), h("th", null, "Specimen"), h("th", { class: "is-number" }, "CSS uses"))),
      h(
        "tbody",
        null,
        ...sizes.map((token) =>
          h(
            "tr",
            { id: `token${token.name}` },
            h("td", null, code(token.name)),
            h("td", null, valuePair(state, token.name)),
            h("td", { class: "ds-muted" }, token.role),
            h("td", null, h("span", { class: "ds-type-specimen", style: `font-size:var(${token.name})` }, token.name === "--font-size-figure" ? "4,096" : "Row Group 0 · Column Chunk")),
            h("td", { class: "is-number" }, String(state.uses.get(token.name) ?? 0)),
          ),
        ),
      ),
    ),
  );
}

function renderSpacing(state: PageState): void {
  const bar = (token: TokenNote) =>
    h(
      "div",
      { class: "ds-space-row", id: `token${token.name}` },
      code(token.name),
      valuePair(state, token.name),
      h("span", { class: "ds-space-bar", style: `width:var(${token.name})` }),
      h("span", { class: "ds-muted" }, token.role),
    );
  mount("ds-space-scale", ...scaleTokens("space-scale").map(bar));
  mount("ds-shell-metrics", ...scaleTokens("shell-metrics").map(bar));
}

function renderShape(state: PageState): void {
  mount(
    "ds-radius-scale",
    ...scaleTokens("radius-scale").map((token) =>
      h(
        "figure",
        { class: "ds-radius", id: `token${token.name}` },
        h("div", { class: "ds-radius__box", style: `border-radius:var(${token.name})` }),
        h("figcaption", null, code(token.name), valuePair(state, token.name), h("span", { class: "ds-muted" }, token.role)),
      ),
    ),
  );
}

function renderElevation(state: PageState): void {
  mount(
    "ds-elevation-scale",
    ...scaleTokens("elevation-scale").map((token) =>
      h(
        "figure",
        { class: "ds-elevation", id: `token${token.name}` },
        h("div", { class: "ds-elevation__stage" }, h("div", { class: "ds-elevation__box", style: `box-shadow:var(${token.name})` })),
        h(
          "figcaption",
          null,
          code(token.name),
          h("span", { class: "ds-muted" }, token.role),
          h("span", { class: "ds-value ds-value--block" }, h("span", null, `dark ${state.probes.dark.read(token.name)}`), h("span", null, `light ${state.probes.light.read(token.name)}`)),
        ),
      ),
    ),
  );
  const ledger = scaleTokens("other-tokens");
  mount(
    "ds-other-tokens",
    ...ledger.map((token) =>
      h("div", { class: "ds-space-row", id: `token${token.name}` }, code(token.name), valuePair(state, token.name), h("span", null), h("span", { class: "ds-muted" }, token.role)),
    ),
  );
}

/* ── Semantic Marks ──────────────────────────────────────────────────────── */

const PROFILE_PIXELS: Readonly<Record<string, number>> = {
  "compact-12": 12,
  "compact-16": 16,
  standard: 16,
  "presentation-24": 24,
  "presentation-32": 32,
};

function profilePixels(profile: string): number {
  return PROFILE_PIXELS[profile] ?? (Number(/(\d+)$/.exec(profile)?.[1]) || 16);
}

const SVG_NS = "http://www.w3.org/2000/svg";

/**
 * One rendition, drawn the way `WorkbenchIcon`'s StandardRendition draws it.
 * With a size, the drawing is pinned to it (the mark catalog's profiles);
 * without one, the surrounding component's CSS sizes it, as in the product.
 */
function rendition(drawing: SemanticMarkRendition, pixels: number | null, modifier: string): Element {
  if (drawing.kind === "provider") {
    return h("span", { class: `workbench-icon codicon codicon-${drawing.name}`, "aria-hidden": "true", style: pixels === null ? undefined : `font-size:${pixels}px` });
  }
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("class", `workbench-icon ${modifier}`);
  svg.setAttribute("viewBox", drawing.viewBox);
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("focusable", "false");
  if (pixels !== null) svg.setAttribute("style", `width:${pixels}px;height:${pixels}px`);
  // The catalog's markup passed the compiler's script/handler/reference gate.
  svg.innerHTML = innerMarkup(drawing.svg);
  return svg;
}

function innerMarkup(svg: string): string {
  return svg.replace(/^<svg[^>]*>/, "").replace(/<\/svg>$/, "");
}

const NAMESPACE_NOTES: Readonly<Record<string, string>> = {
  target:
    "A format's identity: a pictorial mark in the format's derived colour (ADR-0099, ADR-0106). Identity carries weight so that structure can stay quiet.",
  structure:
    "Neutral line art for the parts of a file. One silhouette wherever formats share a concept (ADR-0103); structure owns no colour.",
  storage:
    "Data types, value encodings and compression codecs, drawn at their own profiles and coloured once per sub-namespace (ADR-0104).",
  workbench:
    "Shell actions and states. Most bind a pinned VS Code Codicon; a named state is a variant of one mark, never a second name (ADR-0105).",
};

function markBindings(): Map<string, string[]> {
  const bindings = new Map<string, string[]>();
  const add = (mark: string, label: string) => bindings.set(mark, [...(bindings.get(mark) ?? []), label]);
  for (const [name, mark] of Object.entries(WORKBENCH_ICON_BINDINGS)) add(mark, `icon ${name}`);
  for (const binding of STRUCTURE_MARK_BINDINGS) add(binding.mark, `${binding.nativeKind} (${binding.role})`);
  for (const binding of STORAGE_MARK_BINDINGS) add(binding.mark, binding.sourceIdentity);
  return bindings;
}

function markColor(mark: SemanticMark): string | undefined {
  return mark.colorOwner === null ? undefined : `color:var(--mark-${mark.colorOwner.replaceAll(".", "-")})`;
}

function markCard(mark: SemanticMark, bindings: ReadonlyMap<string, readonly string[]>): HTMLElement {
  const modifier = `semantic-mark--${mark.id.replaceAll(".", "-")}`;
  const profiles = Object.entries(mark.renditions);
  const largest = profiles.reduce((best, entry) => (profilePixels(entry[0]) > profilePixels(best[0]) ? entry : best), profiles[0]);
  const stage = h(
    "div",
    { class: "ds-mark__stage", style: markColor(mark) },
    h("div", { class: "ds-mark__zoom", title: `${largest[0]} at 3×` }, rendition(largest[1], profilePixels(largest[0]) * 3, modifier)),
    h(
      "div",
      { class: "ds-mark__profiles" },
      ...profiles.map(([profile, drawing]) =>
        h("span", { class: "ds-mark__profile", title: `${profile}: ${profilePixels(profile)}px` }, rendition(drawing, profilePixels(profile), modifier), h("small", null, profile)),
      ),
    ),
  );
  const variants = Object.entries(mark.variants ?? {});
  const bound = bindings.get(mark.id) ?? [];
  return h(
    "figure",
    { class: "ds-mark", "data-namespace": mark.namespace },
    stage,
    h(
      "figcaption",
      { class: "ds-mark__meta" },
      h("code", { class: "ds-token-name" }, mark.id),
      h("span", { class: "ds-swatch__role" }, mark.meaning),
      mark.colorOwner ? h("span", { class: "ds-muted" }, "colour ", code(`--mark-${mark.colorOwner.replaceAll(".", "-")}`)) : null,
      variants.length > 0
        ? h(
            "span",
            { class: "ds-mark__variants", style: markColor(mark) },
            ...variants.map(([variant, drawings]) => {
              const standard = drawings.standard ?? Object.values(drawings)[0];
              return h("span", { class: "ds-mark__variant", title: `variant ${variant}` }, standard ? rendition(standard, 16, modifier) : null, h("small", null, variant));
            }),
          )
        : null,
      mark.drawnFor && mark.drawnFor.length > 0 ? h("span", { class: "ds-muted ds-mark__bound" }, `Draws for ${mark.drawnFor.join(", ")}`) : null,
      bound.length > 0 ? h("span", { class: "ds-muted ds-mark__bound" }, `Bound to ${bound.join(", ")}`) : null,
    ),
  );
}

function renderMarks(): void {
  const bindings = markBindings();
  const order = ["target", "structure", "storage", "workbench"];
  const namespaces = [...new Set(SEMANTIC_MARKS.map((mark) => mark.namespace))].sort((a, b) => {
    const left = order.indexOf(a);
    const right = order.indexOf(b);
    return (left === -1 ? order.length : left) - (right === -1 ? order.length : right);
  });
  mount(
    "ds-marks",
    ...namespaces.map((namespace) => {
      const marks = SEMANTIC_MARKS.filter((mark) => mark.namespace === namespace);
      const profiles = [...new Set(marks.flatMap((mark) => Object.keys(mark.renditions)))];
      const providers = marks.filter((mark) => Object.values(mark.renditions).some((drawing) => drawing.kind === "provider")).length;
      return h(
        "section",
        { class: "ds-group", id: `marks-${namespace}`, "aria-labelledby": `marks-${namespace}-title` },
        h("h4", { class: "ds-group__title", id: `marks-${namespace}-title` }, `${namespace[0].toUpperCase()}${namespace.slice(1)} `, h("span", { class: "ds-count" }, String(marks.length))),
        h("p", { class: "ds-group__lede" }, NAMESPACE_NOTES[namespace] ?? ""),
        h(
          "p",
          { class: "ds-group__facts" },
          "Profiles ",
          ...profiles.flatMap((profile, position) => [position > 0 ? ", " : "", code(`${profile} (${profilePixels(profile)}px)`)]),
          providers > 0 ? ` · ${providers} drawn by a pinned Codicon` : "",
        ),
        h("div", { class: namespace === "workbench" ? "ds-marks ds-marks--dense" : "ds-marks" }, ...marks.map((mark) => markCard(mark, bindings))),
      );
    }),
  );
  mount("ds-mark-graph", code(MARK_GRAPH));
}

/* ── Component specimens ─────────────────────────────────────────────────── */

function markById(id: string): SemanticMark | undefined {
  return Object.hasOwn(SEMANTIC_MARK_BY_ID, id) ? SEMANTIC_MARK_BY_ID[id] : undefined;
}

/** `WorkbenchIcon`: a Shell name, through its binding, to the mark's `standard` rendition or a named variant. */
function workbenchIcon(name: string, variant: string | null): Element | null {
  const bindings: Readonly<Record<string, string>> = WORKBENCH_ICON_BINDINGS;
  const mark = Object.hasOwn(bindings, name) ? markById(bindings[name]) : undefined;
  const drawing = variant ? mark?.variants?.[variant]?.standard : mark?.renditions.standard;
  return drawing ? rendition(drawing, null, `workbench-icon--${name}`) : null;
}

/** `DocumentMarkGlyph`: a classified mark inside the wrapper whose data attributes pick its colour. */
function documentMarkGlyph(id: string): Element | null {
  const mark = markById(id);
  if (!mark) return null;
  const wrapper = h("span", {
    class: "document-glyph",
    "data-mark": mark.id,
    "data-mark-namespace": mark.namespace,
    "data-color-owner": mark.colorOwner ?? undefined,
    "aria-hidden": "true",
  });
  if (mark.namespace === "storage") {
    // `StorageMark`: the compact-16 profile in a bare 16-unit svg.
    const compact = mark.renditions["compact-16"];
    if (compact?.kind !== "authored") return null;
    const svg = document.createElementNS(SVG_NS, "svg");
    svg.setAttribute("class", "storage-mark");
    svg.setAttribute("viewBox", "0 0 16 16");
    svg.setAttribute("aria-hidden", "true");
    svg.setAttribute("focusable", "false");
    svg.innerHTML = innerMarkup(compact.svg);
    wrapper.append(svg);
    return wrapper;
  }
  const standard = mark.renditions.standard;
  if (!standard) return null;
  wrapper.append(rendition(standard, null, `semantic-mark--${mark.id.replaceAll(".", "-")}`));
  return wrapper;
}

/** `CompiledGlyph` (Glyphs.tsx): an authored Workbench mark in a bare svg. */
function compiledGlyph(id: string, variant: string | null): Element | null {
  const mark = markById(id);
  const drawing = variant ? mark?.variants?.[variant]?.standard : mark?.renditions.standard;
  if (drawing?.kind !== "authored") return null;
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", drawing.viewBox);
  svg.setAttribute("aria-hidden", "true");
  svg.innerHTML = innerMarkup(drawing.svg);
  return svg;
}

/** Draws every placeholder through the seam the product would use. A name the catalog does not bind is flagged, never guessed. */
function hydrateGlyphs(root: HTMLElement): string[] {
  const unbound: string[] = [];
  for (const placeholder of root.querySelectorAll<HTMLElement>("i[data-ds-icon], i[data-ds-mark], i[data-ds-glyph]")) {
    const { dsIcon, dsMark, dsGlyph, dsVariant } = placeholder.dataset;
    const drawn =
      dsIcon !== undefined
        ? workbenchIcon(dsIcon, dsVariant ?? null)
        : dsMark !== undefined
          ? documentMarkGlyph(dsMark)
          : compiledGlyph(dsGlyph ?? "", dsVariant ?? null);
    if (drawn) {
      placeholder.replaceWith(drawn);
      continue;
    }
    const name = dsIcon ?? dsMark ?? dsGlyph ?? "?";
    unbound.push(name);
    placeholder.replaceWith(h("span", { class: "ds-flag" }, `unbound ${name}`));
  }
  return unbound;
}

/**
 * Specimens keep the product's markup but not its live regions: a reference
 * page that announced a dozen alerts as it loaded would be unusable with a
 * screen reader. The Markup disclosure still shows the roles the product sets.
 */
function quietLiveRegions(root: HTMLElement): void {
  for (const element of root.querySelectorAll<HTMLElement>("[role='alert'], [role='status'], [aria-live]")) {
    const role = element.getAttribute("role");
    if (role === "alert" || role === "status") {
      element.dataset.dsRole = role;
      element.removeAttribute("role");
    }
    element.removeAttribute("aria-live");
  }
}

/** The specimen's source, with each placeholder written as the component call that draws it. */
function readableMarkup(html: string): string {
  return html
    .replace(/<i data-ds-icon="([^"]+)"(?: data-ds-variant="([^"]+)")?><\/i>/g, (_, name: string, variant?: string) => `<WorkbenchIcon name="${name}"${variant ? ` variant="${variant}"` : ""}/>`)
    .replace(/<i data-ds-mark="([^"]+)"><\/i>/g, '<DocumentMarkGlyph id="$1"/>')
    .replace(/<i data-ds-glyph="([^"]+)"(?: data-ds-variant="([^"]+)")?><\/i>/g, (_, id: string, variant?: string) => `<CompiledGlyph id="${id}"${variant ? ` variant="${variant}"` : ""}/>`)
    .trim();
}

function specimenFigure(specimen: Specimen): HTMLElement {
  const stage = h("div", { class: "ds-specimen__stage", "data-plane": specimen.plane ?? "editor", "data-layout": specimen.layout ?? "row" });
  // A constant from specimens.ts, written in this repository.
  stage.innerHTML = specimen.html;
  quietLiveRegions(stage);
  for (const name of hydrateGlyphs(stage)) console.warn(`Specimen "${specimen.id}" names a mark the catalog does not bind: ${name}`);
  return h(
    "figure",
    { class: specimen.wide ? "ds-specimen ds-specimen--wide" : "ds-specimen", id: `specimen-${specimen.id}` },
    stage,
    h(
      "figcaption",
      { class: "ds-specimen__meta" },
      h(
        "span",
        { class: "ds-specimen__title" },
        h("strong", null, specimen.title),
        specimen.sample ? h("span", { class: "ds-sample", title: "The values in this specimen are samples, not readings of a file." }, "Sample values") : null,
      ),
      h("p", null, specimen.note),
      h("cite", null, specimen.cite),
      h("details", { class: "ds-specimen__markup" }, h("summary", null, "Markup"), h("pre", { tabindex: "0", "aria-label": `${specimen.title} markup` }, readableMarkup(specimen.html))),
    ),
  );
}

/**
 * A few of the product's behaviours, so a specimen answers a click the way
 * the component does: an exclusive choice moves, a tab selects, a toggle
 * toggles, a menu highlights the row under the pointer. Nothing is dispatched.
 */
function wireSpecimenBehaviour(root: HTMLElement): void {
  root.addEventListener("click", (event) => {
    const target = event.target instanceof Element ? event.target : null;
    const segment = target?.closest<HTMLButtonElement>(".segmented-control > button[aria-pressed]");
    if (segment && !segment.disabled) {
      for (const sibling of segment.parentElement?.querySelectorAll<HTMLButtonElement>(":scope > button[aria-pressed]") ?? []) {
        sibling.setAttribute("aria-pressed", String(sibling === segment));
      }
      return;
    }
    const toggle = target?.closest<HTMLButtonElement>(".account-action[aria-pressed]");
    if (toggle) {
      toggle.setAttribute("aria-pressed", String(toggle.getAttribute("aria-pressed") !== "true"));
      return;
    }
    const tab = target?.closest<HTMLElement>("[role='tab']");
    const list = tab?.closest<HTMLElement>("[role='tablist']");
    if (tab && list) {
      for (const candidate of list.querySelectorAll<HTMLElement>("[role='tab']")) {
        const selected = candidate === tab;
        candidate.setAttribute("aria-selected", String(selected));
        candidate.tabIndex = selected ? 0 : -1;
        for (const holder of [candidate, candidate.parentElement]) {
          if (holder?.matches(".workbench-tab, .workbench-dock-tab, .activity-bar__item, .workbench-dock-tab > button")) holder.classList.toggle("is-active", selected);
        }
      }
    }
  });
  root.addEventListener("change", (event) => {
    const input = event.target instanceof HTMLInputElement && event.target.type === "radio" ? event.target : null;
    const group = input?.closest(".appearance-mode-options");
    if (!input || !group) return;
    for (const label of group.querySelectorAll(".appearance-mode-option")) label.classList.toggle("is-active", label.contains(input));
  });
  root.addEventListener("pointerover", (event) => {
    const item = event.target instanceof Element ? event.target.closest<HTMLElement>(".context-menu__item") : null;
    if (!item || item.hasAttribute("data-disabled")) return;
    for (const sibling of item.parentElement?.querySelectorAll(".context-menu__item") ?? []) sibling.toggleAttribute("data-highlighted", sibling === item);
  });
}

function renderSpecimens(): void {
  for (const host of document.querySelectorAll<HTMLElement>("[data-specimens]")) {
    const group = SPECIMEN_GROUPS[host.dataset.specimens ?? ""];
    if (!group) throw new Error(`No specimen group named "${host.dataset.specimens ?? ""}".`);
    host.replaceChildren(...group.map(specimenFigure));
  }
  const main = document.getElementById("ds-main");
  if (main) wireSpecimenBehaviour(main);
}

/* ── Motion ──────────────────────────────────────────────────────────────── */

/** The product's own keyframes at the product's own timings (quick-input.css, context-menu.css). */
const MOTION: Readonly<Record<string, { animation: string; holdsClosed: boolean }>> = {
  "quick-input-open": { animation: "quick-input-open 250ms cubic-bezier(.22, 1, .36, 1) both", holdsClosed: false },
  "quick-input-close": { animation: "quick-input-close 150ms cubic-bezier(.22, 1, .36, 1) both", holdsClosed: true },
  "context-menu-in": { animation: "context-menu-in 83ms linear both", holdsClosed: false },
};

function wireMotion(): void {
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
  const grid = document.querySelector<HTMLElement>(".ds-motion-grid");
  const sync = () => grid?.toggleAttribute("data-reduced", reduced.matches);
  sync();
  reduced.addEventListener("change", sync);
  for (const figure of document.querySelectorAll<HTMLElement>(".ds-motion")) {
    const target = figure.querySelector<HTMLElement>("[data-motion]");
    const button = figure.querySelector<HTMLButtonElement>("[data-replay]");
    const motion = MOTION[target?.dataset.motion ?? ""];
    if (!target || !button || !motion) continue;
    let reopen = 0;
    button.addEventListener("click", () => {
      window.clearTimeout(reopen);
      target.style.animation = "none";
      void target.offsetWidth;
      // The product drops overlay animation under reduced motion; so does the specimen.
      if (reduced.matches) return;
      target.style.animation = motion.animation;
      if (motion.holdsClosed) reopen = window.setTimeout(() => (target.style.animation = "none"), 900);
    });
  }
}

/* ── Content ─────────────────────────────────────────────────────────────── */

function renderContent(): void {
  mount(
    "ds-formatters",
    h(
      "table",
      { class: "ds-scale-table" },
      h("thead", null, h("tr", null, h("th", null, "Formatter"), h("th", null, "Rule"), h("th", null, "Input → output (computed now)"))),
      h(
        "tbody",
        null,
        ...FORMATTER_EXAMPLES.map((example) =>
          h(
            "tr",
            null,
            h("td", null, code(`formats.${example.name}`)),
            h("td", { class: "ds-muted" }, example.rule),
            h("td", null, h("span", { class: "ds-examples" }, ...example.examples.map(([input, output]) => h("span", null, code(input), " → ", h("strong", null, output))))),
          ),
        ),
      ),
    ),
  );
  mount(
    "ds-vocabulary",
    h(
      "table",
      { class: "ds-scale-table" },
      h("thead", null, h("tr", null, h("th", null, "Catalog key"), h("th", null, "Words, verbatim"))),
      h("tbody", null, ...VOCABULARY.map(([key, words]) => h("tr", null, h("td", null, code(key)), h("td", null, code(words))))),
    ),
  );
}

/* ── Token reference and drift ───────────────────────────────────────────── */

function curatedMap(): Map<string, { group: string; note: TokenNote }> {
  const curated = new Map<string, { group: string; note: TokenNote }>();
  for (const family of COLOR_FAMILIES) {
    for (const group of family.groups) for (const token of group.tokens) curated.set(token.name, { group: `${family.title} › ${group.title}`, note: token });
  }
  const scaleTitles: Readonly<Record<string, string>> = {
    "type-scale": "Typography",
    "space-scale": "Spacing",
    "shell-metrics": "Shell metrics",
    "radius-scale": "Shape",
    "elevation-scale": "Elevation",
    "other-tokens": "Tables",
  };
  for (const group of SCALE_GROUPS) for (const token of group.tokens) curated.set(token.name, { group: scaleTitles[group.id] ?? group.id, note: token });
  return curated;
}

interface Drift {
  readonly undocumented: readonly string[];
  readonly stale: readonly string[];
  readonly unresolved: readonly string[];
  readonly unused: readonly string[];
}

function measureDrift(state: PageState): Drift {
  const names = curatedTokenNames();
  return {
    undocumented: state.index.tokens.map((token) => token.name).filter((name) => !state.curated.has(name)),
    stale: names.filter((name) => !state.index.byName.has(name)),
    unresolved: state.index.tokens.filter((token) => THEMES.some((theme) => state.probes[theme].read(token.name) === "")).map((token) => token.name),
    unused: state.index.tokens.filter((token) => (state.uses.get(token.name) ?? 0) === 0).map((token) => token.name),
  };
}

function renderDrift(state: PageState, drift: Drift): void {
  const problems = drift.undocumented.length + drift.stale.length + drift.unresolved.length;
  mount(
    "ds-drift",
    h(
      "a",
      { href: "#reference", class: "ds-drift-chip", "data-state": problems === 0 ? "ok" : "drift" },
      problems === 0
        ? `${state.index.tokens.length} tokens · all documented`
        : `${drift.undocumented.length} undocumented · ${drift.stale.length} stale · ${drift.unresolved.length} unresolved`,
    ),
  );
  const list = (title: string, names: readonly string[], explanation: string) =>
    h(
      "div",
      { class: "ds-drift-row" },
      h("span", { class: "eyebrow" }, title),
      h("span", { class: "ds-drift-count" }, String(names.length)),
      h("span", { class: "ds-muted" }, explanation),
      names.length > 0 ? h("span", { class: "ds-drift-names" }, ...names.flatMap((name, position) => [position > 0 ? " " : "", code(name)])) : null,
    );
  mount(
    "ds-drift-report",
    list("Undocumented", drift.undocumented, "Declared on :root but placed in no curated section of this page (design/design-system/catalog.ts)."),
    list("Stale", drift.stale, "Named by this page but no longer declared by the token sheets."),
    list("Unresolved", drift.unresolved, "Compute to nothing in at least one theme — a var() chain that ends at an undeclared name."),
    list(
      "Unread",
      drift.unused,
      "Never read through var() by any shipped stylesheet (counted live). At 264ff509 a full-repository scan found no TypeScript, test or script reader for any of them either — candidates for removal, or for the reader they were meant to have.",
    ),
  );
}

function referenceRow(state: PageState, token: TokenRecord): HTMLTableRowElement {
  const cell = (theme: Theme) => {
    const value = state.probes[theme].read(token.name);
    const color = evaluateColor(value);
    return h(
      "td",
      { class: "ds-ref-value" },
      color ? h("span", { class: "ds-mini-chip", style: `--ds-ground:${state.probes[theme].read("--surface-workbench")};--ds-ink:${value}` }) : null,
      h("span", null, value || "—"),
    );
  };
  const overrides: Child[] = [];
  if (token.light) overrides.push(h("span", null, "light ", code(token.light.value)));
  if (token.inactive) overrides.push(h("span", null, "inactive window ", code(token.inactive.value)));
  for (const [key, declaration] of token.codeThemes) overrides.push(h("span", null, `${key} `, code(declaration.value)));
  const curated = state.curated.get(token.name);
  const uses = state.uses.get(token.name) ?? 0;
  const row = h(
    "tr",
    { "data-search": `${token.name} ${token.base.value} ${token.base.note ?? ""} ${curated?.group ?? "undocumented"}`.toLowerCase() },
    h("td", null, code(token.name), curated ? null : h("span", { class: "ds-flag" }, "undocumented")),
    cell("dark"),
    cell("light"),
    h("td", { class: "ds-ref-declared" }, code(token.base.value), ...overrides),
    h("td", { class: "ds-ref-note" }, token.base.note ?? ""),
    h("td", { class: "is-number", "data-unread": uses === 0 ? "true" : undefined }, String(uses)),
    h("td", { class: "ds-ref-section" }, curated?.group ?? "—", h("small", { class: "ds-muted" }, `${token.file}:${token.base.line}`)),
  );
  row.dataset.curated = curated ? "true" : "false";
  row.dataset.unread = uses === 0 ? "true" : "false";
  return row;
}

function renderReference(state: PageState): void {
  const tbody = h("tbody");
  let lastGroup: string | null = null;
  let lastFile: string | null = null;
  for (const token of state.index.tokens) {
    if (token.file !== lastFile) {
      lastFile = token.file;
      lastGroup = null;
      tbody.append(h("tr", { class: "ds-ref-file" }, h("th", { colspan: "7", scope: "colgroup" }, token.file)));
    }
    const group = token.base.group;
    if (group !== null && group !== lastGroup) {
      const sentence = /^(.*?[.:])(\s|$)/.exec(group)?.[1] ?? group;
      tbody.append(
        h(
          "tr",
          { class: "ds-ref-group" },
          h("td", { colspan: "7" }, sentence === group ? h("span", null, group) : h("details", null, h("summary", null, sentence), h("p", null, group))),
        ),
      );
    }
    lastGroup = group;
    tbody.append(referenceRow(state, token));
  }
  const filter = h("input", { type: "search", class: "ds-input", placeholder: "Filter by name, value, note or section", "aria-label": "Filter tokens" });
  const show = h("select", { class: "ds-select", "aria-label": "Show" }, h("option", { value: "all" }, "All tokens"), h("option", { value: "undocumented" }, "Undocumented only"), h("option", { value: "unread" }, "Unread by CSS only"));
  const apply = () => {
    const query = filter.value.trim().toLowerCase();
    for (const row of tbody.querySelectorAll<HTMLTableRowElement>("tr[data-search]")) {
      const matches = query === "" || (row.dataset.search ?? "").includes(query);
      const kept = show.value === "all" || (show.value === "undocumented" ? row.dataset.curated === "false" : row.dataset.unread === "true");
      row.hidden = !(matches && kept);
    }
    const filtering = query !== "" || show.value !== "all";
    for (const row of tbody.querySelectorAll<HTMLTableRowElement>("tr.ds-ref-group")) row.hidden = filtering;
  };
  filter.addEventListener("input", apply);
  show.addEventListener("change", apply);
  mount(
    "ds-reference",
    h("div", { class: "ds-toolbar" }, filter, show),
    h(
      "div",
      { class: "ds-table-frame" },
      h(
        "table",
        { class: "ds-ref-table" },
        h(
          "thead",
          null,
          h("tr", null, h("th", null, "Token"), h("th", null, "Dark"), h("th", null, "Light"), h("th", null, "Declared"), h("th", null, "Source note"), h("th", { class: "is-number" }, "CSS uses"), h("th", null, "Section")),
        ),
        tbody,
      ),
    ),
  );
}

/* ── Export ──────────────────────────────────────────────────────────────── */

function snapshotCss(state: PageState): string {
  const stamp = new Date().toISOString();
  const block = (theme: Theme) =>
    state.index.tokens.map((token) => `  ${token.name}: ${state.probes[theme].read(token.name)};`).join("\n");
  return [
    "/* Prisena design tokens — a resolved snapshot of both themes.",
    ` * Exported ${stamp} from the working tree by design/design-system`,
    ` * (code theme: ${state.codeTheme}; Semantic Mark graph ${MARK_GRAPH}).`,
    " * Every alias is resolved per theme, so the snapshot stands alone. A snapshot",
    " * drifts: src/styles/tokens.css and src/generated/semanticMarks.css stay the",
    " * source of truth. */",
    ':root,\n[data-theme="dark"] {',
    "  color-scheme: dark;",
    block("dark"),
    "}",
    "",
    '[data-theme="light"] {',
    "  color-scheme: light;",
    block("light"),
    "}",
    "",
  ].join("\n");
}

function snapshotJson(state: PageState): string {
  const typed = (value: string) => {
    if (evaluateColor(value) !== null) return { $type: "color", $value: value };
    if (/^-?\d+(\.\d+)?px$/.test(value)) return { $type: "dimension", $value: value };
    return { $value: value };
  };
  const theme = (name: Theme) =>
    Object.fromEntries(state.index.tokens.map((token) => [token.name.slice(2), typed(state.probes[name].read(token.name))]));
  return `${JSON.stringify(
    {
      $description: `Prisena design tokens, resolved per theme. Exported ${new Date().toISOString()} from the working tree (code theme ${state.codeTheme}, Semantic Mark graph ${MARK_GRAPH}); the token sheets stay the source of truth.`,
      dark: theme("dark"),
      light: theme("light"),
    },
    null,
    2,
  )}\n`;
}

function renderExport(state: PageState): void {
  const formats = [
    { label: "CSS custom properties", file: "prisena-tokens.css", type: "text/css", make: () => snapshotCss(state) },
    { label: "JSON (design-token style)", file: "prisena-tokens.json", type: "application/json", make: () => snapshotJson(state) },
  ];
  const preview = h("pre", { class: "ds-export-preview", tabindex: "0", "aria-label": "Snapshot preview" });
  const status = h("span", { class: "ds-muted", role: "status" });
  let selected = formats[0];
  const show = () => {
    preview.textContent = selected.make();
  };
  const choose = h("div", { class: "ds-segmented", role: "group", "aria-label": "Snapshot format" });
  const buttons = formats.map((format) => {
    const button = h("button", { type: "button", class: "ds-segment", "aria-pressed": String(format === selected) }, format.label);
    button.addEventListener("click", () => {
      selected = format;
      for (const [position, candidate] of buttons.entries()) candidate.setAttribute("aria-pressed", String(formats[position] === format));
      show();
    });
    return button;
  });
  choose.append(...buttons);
  const copy = h("button", { type: "button", class: "ds-button" }, "Copy");
  copy.addEventListener("click", () => {
    navigator.clipboard.writeText(selected.make()).then(
      () => (status.textContent = `Copied ${selected.file}.`),
      () => (status.textContent = "The clipboard refused the copy."),
    );
  });
  const download = h("button", { type: "button", class: "ds-button" }, "Download");
  download.addEventListener("click", () => {
    const url = URL.createObjectURL(new Blob([selected.make()], { type: selected.type }));
    const link = h("a", { href: url, download: selected.file });
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 0);
    status.textContent = `Saved ${selected.file}.`;
  });
  show();
  mount("ds-export", h("div", { class: "ds-toolbar" }, choose, copy, download, status), preview);
}

/* ── Navigation ──────────────────────────────────────────────────────────── */

function followSections(): void {
  const main = document.getElementById("ds-main");
  const links = [...document.querySelectorAll<HTMLAnchorElement>(".ds-nav a[href^='#']")];
  if (!main || links.length === 0) return;
  const byId = new Map(links.map((link) => [link.hash.slice(1), link]));
  const sections = [...main.querySelectorAll<HTMLElement>("section.ds-section")].filter((section) => byId.has(section.id));
  let frame = 0;
  // The current section is the last one whose top has passed a line a little
  // below the scroller's top edge — edge-adjacent sections never count.
  const update = () => {
    frame = 0;
    const line = main.getBoundingClientRect().top + 96;
    let current = sections[0];
    for (const section of sections) {
      if (section.getBoundingClientRect().top <= line) current = section;
      else break;
    }
    for (const link of links) link.toggleAttribute("aria-current", false);
    byId.get(current.id)?.setAttribute("aria-current", "true");
  };
  main.addEventListener("scroll", () => {
    if (frame === 0) frame = requestAnimationFrame(update);
  }, { passive: true });
  update();
}

/* ── Boot ────────────────────────────────────────────────────────────────── */

async function openProbes(codeTheme: string): Promise<Record<Theme, Probe>> {
  const host = document.getElementById("ds-probes");
  if (!host) throw new Error("Missing probe host.");
  host.replaceChildren();
  const [dark, light] = await Promise.all(THEMES.map((theme) => openProbe(theme, codeTheme, host)));
  return { dark, light };
}

function renderTokenSections(state: PageState): void {
  renderColors(state);
  renderTypography(state);
  renderSpacing(state);
  renderShape(state);
  renderElevation(state);
  renderReference(state);
  renderExport(state);
  renderDrift(state, measureDrift(state));
  mount("ds-token-count", String(state.index.tokens.length));
}

async function boot(): Promise<void> {
  const index = buildTokenIndex();
  const storedCode = localStorage.getItem(CODE_THEME_KEY);
  const codeTheme = storedCode !== null && index.codeThemeNames.includes(storedCode) ? storedCode : "workbench";
  const state: PageState = {
    index,
    uses: countUses(),
    curated: curatedMap(),
    probes: await openProbes(codeTheme),
    codeTheme,
    appearance: storedAppearance(),
  };
  applyAppearance(state.appearance, state.codeTheme);
  renderAppearanceControls(state, (next) => {
    state.codeTheme = next;
    localStorage.setItem(CODE_THEME_KEY, next);
    applyAppearance(state.appearance, next);
    openProbes(next).then((probes) => {
      state.probes = probes;
      renderTokenSections(state);
    }, fail);
  });
  renderTokenSections(state);
  renderMarks();
  renderSpecimens();
  renderContent();
  wireMotion();
  followSections();
  document.documentElement.dataset.dsReady = "true";
}

function fail(error: unknown): void {
  const message = error instanceof Error ? error.message : String(error);
  mount("ds-fatal", h("div", { class: "ds-fatal", role: "alert" }, h("strong", null, "The reference could not read the stylesheet. "), message));
}

boot().catch(fail);
