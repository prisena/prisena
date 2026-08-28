import { useEffect, useMemo, useRef, useState } from "react";
import type { PointerEvent, ReactNode } from "react";
import type { PrototypeVariant } from "../PrototypeSwitcher";
import { PrototypeHarness } from "../harness/PrototypeHarness";

// PROPOSED · MOCK — Wayfinder ticket "Prototype the settings page information
// architecture and disclosure" (prisena/prisena#194). Fixture data only: no
// Tauri command, no Application Settings Document I/O, no production contract.

type DomainId = "appearance" | "queryEngine" | "openBudget";
type CategoryId = "all" | DomainId;
type TimingClass = "immediate" | "nextRun" | "nextOpen";
type SettingValue = string | number | boolean | null;

type ControlSpec =
  | { kind: "enum"; default: string; options: ReadonlyArray<{ value: string; label: string }> }
  | { kind: "boolean"; default: boolean }
  | { kind: "number"; default: number; min: number; max: number; unit?: string }
  | { kind: "nullableNumber"; default: null; min: number; unit: string; emptyLabel: string };

interface SettingDescriptor {
  readonly key: string;
  readonly domain: DomainId;
  readonly label: string;
  readonly description: string;
  readonly timing: TimingClass;
  readonly scopeNote?: string;
  readonly control: ControlSpec;
}

interface DomainMeta {
  readonly id: DomainId;
  readonly label: string;
  readonly guarded: boolean;
}

const DOMAINS: ReadonlyArray<DomainMeta> = [
  { id: "appearance", label: "Appearance", guarded: false },
  { id: "queryEngine", label: "Query Engine", guarded: false },
  { id: "openBudget", label: "Opening & Resources", guarded: true },
];

// Opening & Resources numbers are representative fixtures, not the shipped
// OpenBudgetPolicy values.
const SETTINGS: ReadonlyArray<SettingDescriptor> = [
  {
    key: "appearance.mode",
    domain: "appearance",
    label: "Mode",
    description:
      "Follow the system appearance or force light or dark. Applies to every Prisena window as soon as the change commits.",
    timing: "immediate",
    control: {
      kind: "enum",
      default: "system",
      options: [
        { value: "system", label: "System" },
        { value: "light", label: "Light" },
        { value: "dark", label: "Dark" },
      ],
    },
  },
  {
    key: "queryEngine.memoryLimitMiB",
    domain: "queryEngine",
    label: "Memory Limit",
    description:
      "Upper bound for one query run's execution memory. Unlimited keeps today's behavior; a bound turns runaway memory into visible disk spill or a typed resources-exhausted error naming the top consumers.",
    timing: "nextRun",
    control: { kind: "nullableNumber", default: null, min: 256, unit: "MiB", emptyLabel: "Unlimited" },
  },
  {
    key: "queryEngine.diskSpill",
    domain: "queryEngine",
    label: "Disk Spill",
    description:
      "Allow operators that exceed the memory limit to spill to the OS temporary directory. Off means a strict fail-fast run.",
    timing: "nextRun",
    scopeNote: "No effect while Memory Limit is Unlimited.",
    control: { kind: "boolean", default: true },
  },
  {
    key: "queryEngine.targetPartitions",
    domain: "queryEngine",
    label: "Target Partitions",
    description:
      "Intra-query parallelism bound for scans and repartitions. 0 means Automatic (all cores). Partition counts are visible in the executed-plan evidence.",
    timing: "nextRun",
    control: { kind: "number", default: 0, min: 0, max: 64 },
  },
  {
    key: "queryEngine.batchSize",
    domain: "queryEngine",
    label: "Batch Size",
    description:
      "Rows per record batch. Smaller batches reduce memory granularity but reach the fixed 64-batch-summary cap earlier in run evidence.",
    timing: "nextRun",
    control: { kind: "number", default: 8192, min: 512, max: 65536, unit: "rows" },
  },
  {
    key: "queryEngine.parquetPushdownFilters",
    domain: "queryEngine",
    label: "Parquet Filter Pushdown",
    description:
      "Evaluate filters while decoding Parquet pages instead of afterwards. A scan-diagnostic toggle; its pruning shows up in run metrics.",
    timing: "nextRun",
    scopeNote: "Applies to local Parquet Sessions only; remote Parquet and Paimon providers ignore it.",
    control: { kind: "boolean", default: false },
  },
  {
    key: "openBudget.sessionRetainedMiB",
    domain: "openBudget",
    label: "Session Retained Memory",
    description:
      "How much structure evidence one Inspection Session may retain after opening. Lowering it can make large sources fail to open.",
    timing: "nextOpen",
    control: { kind: "number", default: 60, min: 16, max: 1024, unit: "MiB" },
  },
  {
    key: "openBudget.processRetainedMiB",
    domain: "openBudget",
    label: "Process Retained Memory",
    description:
      "Total retained structure evidence across every open Session in this process. New Sessions are refused once the pool is exhausted.",
    timing: "nextOpen",
    control: { kind: "number", default: 256, min: 64, max: 4096, unit: "MiB" },
  },
  {
    key: "openBudget.processSessions",
    domain: "openBudget",
    label: "Open Sessions",
    description: "Maximum concurrently open Inspection Sessions in this process.",
    timing: "nextOpen",
    control: { kind: "number", default: 16, min: 1, max: 64 },
  },
  {
    key: "openBudget.openDeadlineSeconds",
    domain: "openBudget",
    label: "Open Deadline",
    description:
      "Time budget for capturing one source's structure snapshot. An attempt that misses the deadline fails rather than loading partially.",
    timing: "nextOpen",
    control: { kind: "number", default: 20, min: 5, max: 120, unit: "s" },
  },
];

const TIMING_BADGE: Record<TimingClass, string | null> = {
  immediate: null,
  nextRun: "Next Run",
  nextOpen: "Next Open",
};

type VariantKey = "A" | "B";

const VARIANTS: ReadonlyArray<PrototypeVariant<VariantKey>> = [
  { key: "A", name: "Filtered TOC", stance: "Adapted Code-OSS two-pane shape: category TOC beside one flat list" },
  { key: "B", name: "Single Column", stance: "No TOC; sticky category chips over the same flat list" },
];

function defaultValue(setting: SettingDescriptor): SettingValue {
  return setting.control.default;
}

function domainMeta(id: DomainId): DomainMeta {
  const found = DOMAINS.find((domain) => domain.id === id);
  if (!found) {
    throw new Error(`unknown domain ${id}`);
  }
  return found;
}

// `?desktop=1` marks a run inside the native Tauri window (overlay title bar):
// the real macOS traffic lights render there, so the mock ones step aside.
const DESKTOP_HOST = new URLSearchParams(window.location.search).has("desktop");

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

function matchesQuery(setting: SettingDescriptor, query: string): boolean {
  const terms = query.toLowerCase().split(/\s+/).filter((term) => term.length > 0);
  if (terms.length === 0) {
    return true;
  }
  const haystack = [
    setting.key,
    setting.label,
    domainMeta(setting.domain).label,
    setting.description,
    setting.scopeNote ?? "",
  ]
    .join(" ")
    .toLowerCase();
  return terms.every((term) => haystack.includes(term));
}

interface DocumentSections {
  readonly format: string;
  readonly schemaVersion: number;
  readonly revision: number;
  readonly sections: Record<string, Record<string, SettingValue>>;
}

function projectDocument(configured: ReadonlyMap<string, SettingValue>, revision: number): DocumentSections {
  const sections: Record<string, Record<string, SettingValue>> = {};
  for (const setting of SETTINGS) {
    const value = configured.get(setting.key);
    if (value === undefined) {
      continue;
    }
    const [sectionId, field] = setting.key.split(".", 2) as [string, string];
    sections[sectionId] = { ...(sections[sectionId] ?? {}), [field]: value };
  }
  return {
    format: "prisena.application-settings",
    schemaVersion: 2,
    revision,
    sections,
  };
}

export function SettingsPagePrototype(): ReactNode {
  const [configured, setConfigured] = useState<ReadonlyMap<string, SettingValue>>(new Map());
  const [revision, setRevision] = useState(1);
  const [query, setQuery] = useState("");
  const [modifiedOnly, setModifiedOnly] = useState(false);
  const [category, setCategory] = useState<CategoryId>("all");
  const [advancedRevealed, setAdvancedRevealed] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(true);
  const [maximized, setMaximized] = useState(false);
  const [offset, setOffset] = useState({ x: 0, y: 0 });
  const [dragging, setDragging] = useState(false);
  const dragOrigin = useRef<{ pointerX: number; pointerY: number; x: number; y: number } | null>(null);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      // ⌘, opens the settings window from anywhere, mirroring the decided entry point.
      if (event.metaKey && event.key === ",") {
        event.preventDefault();
        setSettingsOpen(true);
        return;
      }
      // Esc closes from anywhere, like ⌘, opens from anywhere. It used to sit
      // behind a guard that counted BUTTON as a text field, so the window
      // stopped closing after any click on a chip, a TOC entry or a row action.
      if (event.key === "Escape") {
        setSettingsOpen(false);
        setAdvancedRevealed(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const effective = (setting: SettingDescriptor): SettingValue => {
    const value = configured.get(setting.key);
    return value === undefined ? defaultValue(setting) : value;
  };

  const isConfigured = (setting: SettingDescriptor): boolean => configured.has(setting.key);

  // The adapted Code-OSS write rule: committing the default unsets the key, so
  // "modified" is exactly "present in the document".
  const commit = (setting: SettingDescriptor, value: SettingValue) => {
    setConfigured((previous) => {
      const next = new Map(previous);
      if (value === defaultValue(setting)) {
        if (!next.delete(setting.key)) {
          return previous;
        }
      } else {
        next.set(setting.key, value);
      }
      return next;
    });
    setRevision((previous) => previous + 1);
  };

  const reset = (setting: SettingDescriptor) => {
    if (isConfigured(setting)) {
      commit(setting, defaultValue(setting));
    }
  };

  // The header is a real title bar: the window moves by it, so the floating
  // presentation can be judged as a window rather than a modal wearing window
  // chrome. Maximizing re-docks it to the centre.
  const startDrag = (event: PointerEvent<HTMLElement>) => {
    if (maximized || (event.target as Element).closest("button")) {
      return;
    }
    dragOrigin.current = { pointerX: event.clientX, pointerY: event.clientY, x: offset.x, y: offset.y };
    event.currentTarget.setPointerCapture(event.pointerId);
    setDragging(true);
  };

  const moveDrag = (event: PointerEvent<HTMLElement>) => {
    const origin = dragOrigin.current;
    if (!origin) {
      return;
    }
    setOffset({
      x: clamp(origin.x + event.clientX - origin.pointerX, -window.innerWidth / 2, window.innerWidth / 2),
      y: clamp(origin.y + event.clientY - origin.pointerY, -12, window.innerHeight - 140),
    });
  };

  const endDrag = (event: PointerEvent<HTMLElement>) => {
    if (!dragOrigin.current) {
      return;
    }
    dragOrigin.current = null;
    setDragging(false);
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  };

  const searchMode = query.trim().length > 0 || modifiedOnly;

  const visibleByFilters = useMemo(
    () =>
      SETTINGS.filter(
        (setting) =>
          (category === "all" || setting.domain === category) &&
          (!modifiedOnly || configured.has(setting.key)) &&
          matchesQuery(setting, query),
      ),
    [category, configured, modifiedOnly, query],
  );

  const guardHiddenMatches = advancedRevealed
    ? 0
    : visibleByFilters.filter((setting) => domainMeta(setting.domain).guarded).length;

  const visible = advancedRevealed
    ? visibleByFilters
    : visibleByFilters.filter((setting) => !domainMeta(setting.domain).guarded);

  // Guard-aware: a category whose matches are withheld reports "0/2" rather than
  // a bare "0" that contradicts the guard card's own "2 matches hidden".
  const countLabelForDomain = (domain: DomainId): string => {
    const matched = visibleByFilters.filter((setting) => setting.domain === domain).length;
    const shown = visible.filter((setting) => setting.domain === domain).length;
    return shown === matched ? `(${matched})` : `(${shown}/${matched})`;
  };

  const modeValue = effective(SETTINGS[0]!);
  const themeAttribute = modeValue === "light" || modeValue === "dark" ? modeValue : undefined;

  const categoryEntries: ReadonlyArray<{ id: CategoryId; label: string; guarded: boolean }> = [
    { id: "all", label: "All Settings", guarded: false },
    ...DOMAINS.map((domain) => ({ id: domain.id, label: domain.label, guarded: domain.guarded })),
  ];

  const renderGroup = (domain: DomainMeta): ReactNode => {
    const rows = visible.filter((setting) => setting.domain === domain.id);
    const matchedBehindGuard = domain.guarded && !advancedRevealed
      ? visibleByFilters.filter((setting) => setting.domain === domain.id).length
      : 0;
    if (domain.guarded && !advancedRevealed) {
      if (category !== "all" && category !== domain.id) {
        return null;
      }
      return (
        <section key={domain.id} className="spp-group" aria-label={domain.label}>
          <h2 className="spp-group-title">{domain.label}</h2>
          <div className="spp-guard" role="note">
            <p className="spp-guard-title">Advanced capacity settings</p>
            <p>
              These limits bound what an Open Attempt may retain. Lowering them can make large
              sources fail to open; raising them lets one source hold more memory. Changes apply
              at the next Open. Revealing them lasts until the Settings window closes.
            </p>
            <button type="button" className="spp-guard-reveal" onClick={() => setAdvancedRevealed(true)}>
              Show advanced capacity settings
              {searchMode && matchedBehindGuard > 0 ? ` (${matchedBehindGuard} match${matchedBehindGuard === 1 ? "" : "es"} hidden)` : ""}
            </button>
          </div>
        </section>
      );
    }
    if (rows.length === 0) {
      return null;
    }
    return (
      <section key={domain.id} className="spp-group" aria-label={domain.label}>
        <h2 className="spp-group-title">
          {domain.label}
          {domain.guarded ? (
            <button type="button" className="spp-group-hide" onClick={() => setAdvancedRevealed(false)}>
              Hide advanced capacity settings
            </button>
          ) : null}
        </h2>
        {rows.map((setting) => (
          <SettingRow
            key={setting.key}
            setting={setting}
            value={effective(setting)}
            configured={isConfigured(setting)}
            onCommit={(value) => commit(setting, value)}
            onReset={() => reset(setting)}
          />
        ))}
      </section>
    );
  };

  const categoryPicker = (kind: "toc" | "chips"): ReactNode => (
    <nav className={kind === "toc" ? "spp-toc" : "spp-chips"} aria-label="Setting categories">
      {categoryEntries.map((entry) => (
        <button
          key={entry.id}
          type="button"
          className={entry.id === category ? "is-selected" : undefined}
          aria-pressed={entry.id === category}
          onClick={() => setCategory(entry.id)}
        >
          <span className="spp-cat-label">{entry.label}</span>
          {entry.guarded ? <span className="spp-cat-guard">advanced</span> : null}
          {searchMode && entry.id !== "all" ? (
            <span className="spp-cat-count">{countLabelForDomain(entry.id as DomainId)}</span>
          ) : null}
        </button>
      ))}
    </nav>
  );

  const listEmpty = visible.length === 0 && guardHiddenMatches === 0;

  return (
    <PrototypeHarness variants={VARIANTS} switcherClassName="spp-prototype-switcher">
      {(variant) => (
        <div
          className={DESKTOP_HOST ? "spp-page is-desktop" : "spp-page"}
          data-spp-theme={themeAttribute}
        >
          {/* Mock Workbench shell: transparent title/status strips over the backdrop,
              per the floating-panels treatment (bars blend into the shell). */}
          <div className="spp-shell-titlebar" role="presentation">
            <span className="spp-traffic">
              <i />
              <i />
              <i />
            </span>
            <span className="spp-command-pill">prisena — Search</span>
          </div>
          <div className="spp-shell-content">
            <div className="spp-backdrop-card" role="presentation" aria-hidden="true">
              <div className="spp-backdrop-tabs">
                <span className="spp-tab is-active">orders.parquet</span>
                <span className="spp-tab">plan · Run 14</span>
              </div>
              <div className="spp-backdrop-lines">
                <i style={{ width: "42%" }} />
                <i style={{ width: "63%" }} />
                <i style={{ width: "55%" }} />
                <i style={{ width: "71%" }} />
                <i style={{ width: "38%" }} />
              </div>
            </div>
            {settingsOpen ? (
              <section
                className={maximized ? "spp-window is-maximized" : "spp-window"}
                role="dialog"
                aria-label="Settings"
                style={
                  maximized
                    ? undefined
                    : { transform: `translateX(-50%) translate(${offset.x}px, ${offset.y}px)` }
                }
              >
                <header
                  className={dragging ? "spp-window-header is-dragging" : "spp-window-header"}
                  onPointerDown={startDrag}
                  onPointerMove={moveDrag}
                  onPointerUp={endDrag}
                  onPointerCancel={endDrag}
                >
                  <span className="spp-window-title">
                    <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
                      <path
                        fill="currentColor"
                        d="M3 4.5h6.05a1.75 1.75 0 0 0 3.4 0H14v-1h-1.55a1.75 1.75 0 0 0-3.4 0H3v1Zm0 8h1.55a1.75 1.75 0 0 0 3.4 0H14v-1H7.95a1.75 1.75 0 0 0-3.4 0H3v1Zm8-4.75a.75.75 0 1 1 0 .01ZM2 8h6.05a1.75 1.75 0 0 0 3.4 0H14v1h-2.55a.76.76 0 0 1 0-.01A1.75 1.75 0 0 0 8.05 9H2V8Z"
                      />
                    </svg>
                    Settings
                  </span>
                  <span className="spp-window-controls">
                    <button
                      type="button"
                      onClick={() => {
                        setMaximized((previous) => !previous);
                        setOffset({ x: 0, y: 0 });
                      }}
                      title={maximized ? "Restore window size" : "Maximize"}
                      aria-pressed={maximized}
                    >
                      {maximized ? "⤡" : "⤢"}
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        setSettingsOpen(false);
                        setAdvancedRevealed(false);
                      }}
                      title="Close (Esc)"
                    >
                      ✕
                    </button>
                  </span>
                </header>
                <div className="spp-editor">
            <header className="spp-header">
              <div className="spp-search-row">
                <input
                  type="search"
                  className="spp-search"
                  placeholder="Search settings"
                  aria-label="Search settings"
                  value={query}
                  onChange={(event) => setQuery(event.target.value)}
                />
                <button
                  type="button"
                  className={modifiedOnly ? "spp-filter-chip is-selected" : "spp-filter-chip"}
                  aria-pressed={modifiedOnly}
                  onClick={() => setModifiedOnly((previous) => !previous)}
                  title="Show only settings configured in the document (@modified)"
                >
                  Modified
                </button>
                {searchMode ? (
                  <span className="spp-count" role="status">
                    {guardHiddenMatches > 0
                      ? `${visible.length} of ${visibleByFilters.length} Settings Found`
                      : `${visible.length} Setting${visible.length === 1 ? "" : "s"} Found`}
                  </span>
                ) : null}
              </div>
            </header>
            <div className={variant === "A" ? "spp-editor-body has-toc" : "spp-editor-body"}>
              {variant === "A" ? categoryPicker("toc") : categoryPicker("chips")}
              <main className="spp-list" aria-label="Settings">
                {listEmpty ? (
                  <div className="spp-empty">
                    <p>No Settings Found</p>
                    <button
                      type="button"
                      onClick={() => {
                        setQuery("");
                        setModifiedOnly(false);
                        setCategory("all");
                      }}
                    >
                      Clear Filters
                    </button>
                  </div>
                ) : (
                  DOMAINS.map((domain) =>
                    category === "all" || category === domain.id ? renderGroup(domain) : null,
                  )
                )}
                {category === "all" && !searchMode ? (
                  <section className="spp-group spp-connections" aria-label="Connections">
                    <h2 className="spp-group-title">Connections</h2>
                    <p>
                      Connection registry settings (export, import, reset) stay in the Connections
                      sidebar. <a href="#connections" onClick={(event) => event.preventDefault()}>Open Connections</a>
                    </p>
                  </section>
                ) : null}
              </main>
            </div>
          </div>
              </section>
            ) : (
              <div className="spp-reopen">
                <p>The Settings window is closed.</p>
                <button type="button" onClick={() => setSettingsOpen(true)}>
                  Open Settings <kbd>⌘,</kbd>
                </button>
              </div>
            )}
          </div>
          <div className="spp-shell-statusbar" role="presentation">
            <span>read-only</span>
            <span className="spp-shell-spacer" />
            <span>orders.parquet · Parquet · Revision 7f3a</span>
          </div>
          <DocumentPanel document={projectDocument(configured, revision)} />
        </div>
      )}
    </PrototypeHarness>
  );
}

function SettingRow({
  setting,
  value,
  configured,
  onCommit,
  onReset,
}: {
  setting: SettingDescriptor;
  value: SettingValue;
  configured: boolean;
  onCommit(value: SettingValue): void;
  onReset(): void;
}): ReactNode {
  const badge = TIMING_BADGE[setting.timing];
  // The description is a paragraph, not a label. Held to one line the row stays
  // skimmable and the value stays near the title instead of under three lines
  // of prose; the full text is one click (or a hover) away.
  const [described, setDescribed] = useState(false);
  const copy = (text: string) => {
    void navigator.clipboard?.writeText(text).catch(() => undefined);
  };
  return (
    <article className={configured ? "spp-row is-configured" : "spp-row"} aria-label={setting.key}>
      <div className="spp-row-head">
        <span className="spp-row-title">{setting.label}</span>
        {badge ? <span className="spp-timing">{badge}</span> : null}
        <button
          type="button"
          className="spp-row-more"
          aria-expanded={described}
          title={described ? "Collapse description" : "Expand description"}
          onClick={() => setDescribed((previous) => !previous)}
        >
          {described ? "Less" : "More"}
        </button>
        <span className="spp-row-tools" role="toolbar" aria-label={`${setting.label} actions`}>
          <button type="button" onClick={onReset} disabled={!configured} title="Reset to default">
            Reset
          </button>
          <button type="button" onClick={() => copy(setting.key)} title="Copy setting ID">
            Copy ID
          </button>
          <button
            type="button"
            onClick={() => copy(JSON.stringify({ [setting.key]: value }))}
            title="Copy setting as JSON"
          >
            Copy JSON
          </button>
        </span>
      </div>
      <p className={described ? "spp-row-description is-open" : "spp-row-description"}>{setting.description}</p>
      <SettingControl setting={setting} value={value} onCommit={onCommit} />
      {setting.scopeNote ? <p className="spp-row-scope">{setting.scopeNote}</p> : null}
    </article>
  );
}

function SettingControl({
  setting,
  value,
  onCommit,
}: {
  setting: SettingDescriptor;
  value: SettingValue;
  onCommit(value: SettingValue): void;
}): ReactNode {
  const control = setting.control;
  if (control.kind === "boolean") {
    return (
      <label className="spp-bool">
        <input
          type="checkbox"
          checked={value === true}
          onChange={(event) => onCommit(event.target.checked)}
        />
        <span>{value === true ? "On" : "Off"}</span>
      </label>
    );
  }
  if (control.kind === "enum") {
    return (
      <select
        className="spp-select"
        value={typeof value === "string" ? value : control.default}
        aria-label={setting.label}
        onChange={(event) => onCommit(event.target.value)}
      >
        {control.options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
            {option.value === control.default ? " (default)" : ""}
          </option>
        ))}
      </select>
    );
  }
  if (control.kind === "number") {
    return (
      <NumberField
        ariaLabel={setting.label}
        value={typeof value === "number" ? String(value) : ""}
        min={control.min}
        max={control.max}
        unit={control.unit}
        allowEmpty={false}
        emptyLabel=""
        onCommit={(next) => {
          if (next !== null) {
            onCommit(next);
          }
        }}
      />
    );
  }
  return (
    <NumberField
      ariaLabel={setting.label}
      value={typeof value === "number" ? String(value) : ""}
      min={control.min}
      max={null}
      unit={control.unit}
      allowEmpty
      emptyLabel={control.emptyLabel}
      onCommit={onCommit}
    />
  );
}

function NumberField({
  ariaLabel,
  value,
  min,
  max,
  unit,
  allowEmpty,
  emptyLabel,
  onCommit,
}: {
  ariaLabel: string;
  value: string;
  min: number;
  max: number | null;
  unit: string | undefined;
  allowEmpty: boolean;
  emptyLabel: string;
  onCommit(value: number | null): void;
}): ReactNode {
  const [draft, setDraft] = useState(value);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setDraft(value);
    setError(null);
  }, [value]);

  // Mirrors the decided validation stance: typed rejection, never clamping.
  const tryCommit = () => {
    const trimmed = draft.trim();
    if (trimmed === "") {
      if (allowEmpty) {
        setError(null);
        onCommit(null);
      } else {
        setDraft(value);
        setError(null);
      }
      return;
    }
    const parsed = Number(trimmed);
    if (!Number.isInteger(parsed)) {
      setError("Enter a whole number.");
      return;
    }
    if (parsed < min || (max !== null && parsed > max)) {
      setError(max === null ? `Must be at least ${min}.` : `Must be between ${min} and ${max}.`);
      return;
    }
    setError(null);
    onCommit(parsed);
  };

  return (
    <span className="spp-number">
      <input
        type="text"
        inputMode="numeric"
        aria-label={ariaLabel}
        aria-invalid={error !== null}
        placeholder={allowEmpty ? emptyLabel : undefined}
        value={draft}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={tryCommit}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            tryCommit();
          }
        }}
      />
      {unit ? <span className="spp-unit">{unit}</span> : null}
      {error ? <span className="spp-error" role="alert">{error}</span> : null}
    </span>
  );
}

function DocumentPanel({ document }: { document: DocumentSections }): ReactNode {
  return (
    <details className="spp-document">
      <summary>Application Settings Document (mock) · revision {document.revision}</summary>
      <pre>{JSON.stringify(document, null, 2)}</pre>
    </details>
  );
}
