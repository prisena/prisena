// Five variants of Prisena's macOS chrome boundary, switchable via ?variant=.
// PROTOTYPE ONLY: static mock evidence, no Tauri bridge, persistence, or native claims.

import { useEffect, useState, type CSSProperties, type ReactNode } from "react";

type VariantKey = "A" | "B" | "C" | "D" | "E";
type Appearance = "system" | "light" | "dark";
type ResolvedAppearance = Exclude<Appearance, "system">;
type ThemePack = "standard" | "emerald" | "neon-noir" | "coral-reef";
type Density = "comfortable" | "compact";
type BackgroundIntensity = "quiet" | "balanced" | "vivid";

interface DemoSettings {
  appearance: Appearance;
  pack: ThemePack;
  backgroundIntensity: BackgroundIntensity;
  density: Density;
  reduceTransparency: boolean;
  increaseContrast: boolean;
  reduceMotion: boolean;
  showOwnership: boolean;
}

const variants: Array<{ key: VariantKey; name: string; stance: string }> = [
  { key: "A", name: "Native Toolbar", stance: "System frame + AppKit toolbar" },
  { key: "B", name: "Hybrid Overlay", stance: "Native controls + WebView toolbar" },
  { key: "C", name: "Custom Canvas", stance: "Fully WebView-drawn chrome" },
  { key: "D", name: "Edge-to-Edge Liquid", stance: "macOS 27 native structure + shared tint" },
  { key: "E", name: "Chromatic Focus", stance: "Xcode 27-inspired plan workspace" },
];

const structureRows = [
  { kind: "Row Group", identity: "row-group:0", range: "0–249,999", size: "18.4 MB", status: "Loaded", mark: "✓" },
  { kind: "Column Chunk", identity: "event_time", range: "0x0000–0x31D2", size: "2.8 MB", status: "Loaded", mark: "✓" },
  { kind: "Column Chunk", identity: "customer_id", range: "0x31D3–0x77A0", size: "4.1 MB", status: "Loaded", mark: "✓" },
  { kind: "Page Index", identity: "customer_id/offset-index", range: "12 pages", size: "8.2 KB", status: "Not loaded", mark: "○" },
  { kind: "Bloom Filter", identity: "region", range: "—", size: "—", status: "Not present", mark: "—" },
];

const planRows = [
  { depth: 0, op: "SortExec", detail: "event_time DESC", metric: "8.4 ms" },
  { depth: 1, op: "ProjectionExec", detail: "8 expressions", metric: "1.3 ms" },
  { depth: 2, op: "FilterExec", detail: "region = 'APAC'", metric: "4.8 ms" },
  { depth: 3, op: "ParquetExec", detail: "1/12 row groups", metric: "31.6 MB" },
];

const initialSettings: DemoSettings = {
  appearance: "dark",
  pack: "neon-noir",
  backgroundIntensity: "vivid",
  density: "comfortable",
  reduceTransparency: false,
  increaseContrast: false,
  reduceMotion: false,
  showOwnership: false,
};

export function ThemeChromePrototype() {
  const [variant, setVariant] = useState<VariantKey>(readVariant);
  const [settings, setSettings] = useState<DemoSettings>(initialSettings);
  const [systemAppearance, setSystemAppearance] = useState<ResolvedAppearance>(readSystemAppearance);
  const resolvedAppearance = settings.appearance === "system" ? systemAppearance : settings.appearance;

  useEffect(() => {
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const update = () => setSystemAppearance(media.matches ? "dark" : "light");
    update();
    media.addEventListener("change", update);
    return () => media.removeEventListener("change", update);
  }, []);

  const moveVariant = (offset: number) => {
    const current = variants.findIndex((item) => item.key === variant);
    const next = variants[(current + offset + variants.length) % variants.length].key;
    setVariantAndUrl(next, setVariant);
  };

  useEffect(() => {
    const handleKey = (event: KeyboardEvent) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      const target = event.target as HTMLElement | null;
      if (target?.closest("input, textarea, select, [contenteditable='true']")) return;
      event.preventDefault();
      moveVariant(event.key === "ArrowLeft" ? -1 : 1);
    };
    window.addEventListener("keydown", handleKey);
    return () => window.removeEventListener("keydown", handleKey);
  });

  const variantMeta = variants.find((item) => item.key === variant) ?? variants[0];
  const rootClasses = [
    "theme-chrome-prototype",
    settings.reduceTransparency && "is-opaque",
    settings.increaseContrast && "is-high-contrast",
    settings.reduceMotion && "is-reduced-motion",
    settings.showOwnership && "shows-ownership",
  ].filter(Boolean).join(" ");

  return (
    <main
      className={rootClasses}
      data-appearance={resolvedAppearance}
      data-appearance-preference={settings.appearance}
      data-pack={settings.pack}
      data-intensity={settings.backgroundIntensity}
      data-density={settings.density}
    >
      <PrototypeLabBar
        settings={settings}
        resolvedAppearance={resolvedAppearance}
        onChange={setSettings}
      />

      <section className="prototype-stage" aria-label={`${variantMeta.name} design variant`}>
        {variant === "A" && <VariantA />}
        {variant === "B" && <VariantB />}
        {variant === "C" && <VariantC />}
        {variant === "D" && <VariantD />}
        {variant === "E" && <VariantE />}
      </section>

      <VariantSwitcher
        variant={variantMeta}
        onPrevious={() => moveVariant(-1)}
        onNext={() => moveVariant(1)}
      />
    </main>
  );
}

function PrototypeLabBar({
  settings,
  resolvedAppearance,
  onChange,
}: {
  settings: DemoSettings;
  resolvedAppearance: ResolvedAppearance;
  onChange(settings: DemoSettings): void;
}) {
  const patch = <K extends keyof DemoSettings>(key: K, value: DemoSettings[K]) => {
    onChange({ ...settings, [key]: value });
  };

  return (
    <aside className="prototype-lab" aria-label="Prototype controls">
      <div className="prototype-lab__identity">
        <span className="prototype-badge">PROPOSED · MOCK</span>
        <div>
          <strong>Theme &amp; Chrome Boundary</strong>
          <small>Browser simulation · macOS 27 reference</small>
        </div>
      </div>

      <div className="prototype-lab__controls">
        <LabeledSelect
          label="Appearance"
          value={settings.appearance}
          options={["system", "light", "dark"]}
          onChange={(value) => patch("appearance", value as Appearance)}
        />
        <LabeledSelect
          label="Theme pack"
          value={settings.pack}
          options={["standard", "emerald", "neon-noir", "coral-reef"]}
          onChange={(value) => patch("pack", value as ThemePack)}
        />
        <LabeledSelect
          label="Background"
          value={settings.backgroundIntensity}
          options={["quiet", "balanced", "vivid"]}
          onChange={(value) => patch("backgroundIntensity", value as BackgroundIntensity)}
        />
        <LabeledSelect
          label="Density"
          value={settings.density}
          options={["comfortable", "compact"]}
          onChange={(value) => patch("density", value as Density)}
        />
        <Toggle label="Opaque" title="Simulate Reduce Transparency" checked={settings.reduceTransparency} onChange={(value) => patch("reduceTransparency", value)} />
        <Toggle label="Contrast+" title="Simulate Increase Contrast" checked={settings.increaseContrast} onChange={(value) => patch("increaseContrast", value)} />
        <Toggle label="Motion−" title="Simulate Reduce Motion" checked={settings.reduceMotion} onChange={(value) => patch("reduceMotion", value)} />
        <Toggle label="Ownership" title="Show native and WebView ownership boundaries" checked={settings.showOwnership} onChange={(value) => patch("showOwnership", value)} />
      </div>

      <output className="prototype-state" aria-label="Current prototype state">
        {settings.appearance}→{resolvedAppearance} · {settings.pack}/{settings.backgroundIntensity} · {settings.density}
      </output>
    </aside>
  );
}

function LabeledSelect({ label, value, options, onChange }: { label: string; value: string; options: string[]; onChange(value: string): void }) {
  return (
    <label className="lab-select">
      <span>{label}</span>
      <select value={value} onChange={(event) => onChange(event.currentTarget.value)}>
        {options.map((option) => <option key={option} value={option}>{capitalize(option)}</option>)}
      </select>
    </label>
  );
}

function Toggle({ label, title, checked, onChange }: { label: string; title: string; checked: boolean; onChange(value: boolean): void }) {
  return (
    <button
      className={`lab-toggle ${checked ? "is-active" : ""}`}
      type="button"
      title={title}
      aria-pressed={checked}
      onClick={() => onChange(!checked)}
    >
      <span aria-hidden="true">{checked ? "✓" : "○"}</span>{label}
    </button>
  );
}

function VariantA() {
  return (
    <article className="simulated-window variant-a" aria-label="Variant A, native toolbar">
      <section className="native-frame owned-native" aria-label="Simulated macOS-owned title bar and toolbar">
        <TrafficLights native />
        <div className="native-leading toolbar-group">
          <ChromeButton glyph="◧" label="Toggle Navigator" />
          <ChromeButton glyph="‹" label="Back" />
          <ChromeButton glyph="›" label="Forward" />
        </div>
        <div className="native-document-title">
          <strong>events.parquet</strong>
          <small>Prisena · Read only</small>
        </div>
        <div className="native-actions">
          <div className="toolbar-group">
            <ChromeButton glyph="＋" label="Open target" />
            <ChromeButton glyph="◫" label="Workspace layout" />
          </div>
          <label className="native-search"><span aria-hidden="true">⌕</span><input aria-label="Search evidence" placeholder="Search" /></label>
          <div className="toolbar-group"><ChromeButton glyph="ⓘ" label="Toggle Inspector" /></div>
        </div>
        <span className="chrome-caption">SIMULATED APPKIT · SYSTEM APPEARANCE ONLY</span>
      </section>

      <section className="web-workspace owned-web" aria-label="Themeable WebView workspace">
        <DocumentTabs mode="content" />
        <div className="a-workspace-grid">
          <TargetNavigator />
          <section className="evidence-column">
            <ModuleHeader compact={false} />
            <StructureEvidence />
            <PlanShelf />
          </section>
          <ContextInspector />
        </div>
      </section>
    </article>
  );
}

function VariantB() {
  return (
    <article className="simulated-window variant-b" aria-label="Variant B, hybrid overlay">
      <section className="hybrid-native-strip owned-native" aria-label="Simulated native window controls">
        <TrafficLights native />
        <span>events.parquet</span>
        <span className="chrome-caption">NATIVE CONTROLS · OVERLAY TITLEBAR</span>
      </section>

      <section className="hybrid-web-shell owned-web" aria-label="Themeable WebView overlay toolbar and workspace">
        <header className="web-overlay-toolbar">
          <div className="product-lockup"><span>P</span><strong>Prisena</strong></div>
          <div className="web-command-group">
            <ChromeButton glyph="◧" label="Navigator" />
            <ChromeButton glyph="‹" label="Back" />
            <ChromeButton glyph="›" label="Forward" />
          </div>
          <DocumentTabs mode="inline" />
          <label className="web-search"><span aria-hidden="true">⌕</span><input aria-label="Search evidence" placeholder="Search structure" /></label>
          <ChromeButton glyph="＋" label="Open target" />
          <ChromeButton glyph="ⓘ" label="Inspector" />
        </header>

        <div className="b-workspace-grid">
          <TargetNavigator />
          <section className="evidence-column">
            <ModuleHeader compact />
            <div className="b-evidence-split">
              <StructureEvidence />
              <PlanShelf vertical />
            </div>
          </section>
          <ContextInspector />
        </div>
        <span className="web-chrome-caption">WEBVIEW TOOLBAR · THEME PACK CONTROLS THIS REGION</span>
      </section>
    </article>
  );
}

function VariantC() {
  return (
    <article className="simulated-window variant-c owned-web" aria-label="Variant C, fully custom canvas">
      <header className="custom-titlebar">
        <TrafficLights native={false} />
        <div className="custom-titlebar__title"><span>P</span><strong>Prisena / events.parquet</strong></div>
        <div className="custom-titlebar__commands">
          <button type="button">Command palette <kbd>⌘K</kbd></button>
          <ChromeButton glyph="＋" label="Open target" />
        </div>
        <span className="chrome-caption">WEBVIEW-DRAWN FRAME · SIMULATED WINDOW CONTROLS</span>
      </header>

      <div className="c-shell">
        <nav className="activity-rail" aria-label="Workspace tools">
          <button className="is-active" type="button" aria-label="Targets">◇</button>
          <button type="button" aria-label="Structure">≣</button>
          <button type="button" aria-label="Runs">⌁</button>
          <button type="button" aria-label="Compare">⇄</button>
          <span />
          <button type="button" aria-label="Appearance">◐</button>
        </nav>
        <section className="c-sidebar">
          <TargetNavigator embedded />
        </section>
        <section className="c-document">
          <DocumentTabs mode="custom" />
          <ModuleHeader compact />
          <div className="c-canvas">
            <StructureEvidence />
            <div className="c-side-stack">
              <ContextInspector embedded />
              <PlanShelf vertical />
            </div>
          </div>
        </section>
      </div>

      <footer className="custom-risk-bar">
        <span><strong>High-control reference</strong> · theme reaches window controls</span>
        <span>Native move/align, active-window styling, accessibility and future macOS behavior must be recreated.</span>
      </footer>
    </article>
  );
}

function VariantD() {
  return (
    <article className="simulated-window variant-d" aria-label="Variant D, edge-to-edge Liquid workbench">
      <div className="liquid-scene" aria-hidden="true"><i /><i /><i /></div>

      <aside className="d-liquid-sidebar liquid-surface owned-native" aria-label="Native edge-to-edge workspace sidebar">
        <div className="d-window-corner">
          <TrafficLights native />
          <span className="d-app-symbol">P</span>
          <div><strong>Prisena</strong><small>Inspection Workspace</small></div>
        </div>

        <nav className="d-sidebar-navigation" aria-label="Workspace navigation">
          <span className="d-section-label">WORKSPACE</span>
          <button className="is-selected" type="button"><i className="nav-color nav-color--blue">◇</i><strong>Open Targets</strong><small>3</small></button>
          <button type="button"><i className="nav-color nav-color--violet">⇄</i><strong>Comparisons</strong><small>1</small></button>
          <button type="button"><i className="nav-color nav-color--green">⌁</i><strong>Execution Runs</strong><small>4</small></button>
          <span className="d-section-label">PINNED</span>
          <button className="d-target-row is-current" type="button"><i className="nav-color nav-color--blue">P</i><span><strong>events.parquet</strong><small>Local · exact revision</small></span><em>✓</em></button>
          <button className="d-target-row" type="button"><i className="nav-color nav-color--cyan">I</i><span><strong>orders@s8472</strong><small>S3 · Iceberg snapshot</small></span><em>✓</em></button>
          <button className="d-target-row" type="button"><i className="nav-color nav-color--amber">PG</i><span><strong>warehouse.orders</strong><small>PostgreSQL snapshot</small></span><em>◌</em></button>
        </nav>

        <div className="d-sidebar-foot">
          <button className="liquid-control" type="button"><span aria-hidden="true">＋</span> Open Target</button>
          <p><b>MOCK</b> Static bounded evidence</p>
        </div>
      </aside>

      <header className="d-liquid-toolbar owned-native" aria-label="Native adaptive Liquid toolbar">
        <LiquidGroup label="Navigation">
          <LiquidIcon glyph="‹" label="Back" />
          <LiquidIcon glyph="›" label="Forward" />
        </LiquidGroup>
        <button className="d-activity-title liquid-control" type="button" aria-label="Document activity and revision">
          <span className="d-revision-orbit" aria-hidden="true"><i /></span>
          <span><strong>events.parquet</strong><small>Ready · revision 9f3a…21c</small></span>
          <b aria-hidden="true">⌄</b>
        </button>
        <LiquidGroup label="View controls">
          <LiquidIcon glyph="▤" label="Structure view" active />
          <LiquidIcon glyph="⌁" label="Plan view" />
          <LiquidIcon glyph="⇄" label="Compare" />
        </LiquidGroup>
        <label className="d-liquid-search liquid-control"><span aria-hidden="true">⌕</span><input aria-label="Search the active target" placeholder="Search evidence" /></label>
        <LiquidGroup label="Window panels">
          <LiquidIcon glyph="◫" label="Split view" />
          <LiquidIcon glyph="ⓘ" label="Toggle inspector" active />
        </LiquidGroup>
      </header>

      <LiquidDocumentDock />

      <main className="d-content-plane owned-web" aria-label="Themeable evidence content plane">
        <div className="d-hard-scroll-edge" aria-hidden="true" />
        <header className="d-content-heading">
          <div>
            <span className="d-breadcrumb">events.parquet <b>›</b> Physical Structure <b>›</b> Row Group 0</span>
            <h1>Physical Structure</h1>
            <p>Native Parquet evidence · pinned local revision · 184.2 MB</p>
          </div>
          <div className="d-heading-actions">
            <button className="liquid-control" type="button">Outline <span aria-hidden="true">⌄</span></button>
            <button className="liquid-control is-prominent" type="button"><span aria-hidden="true">⇄</span> Compare With…</button>
          </div>
        </header>

        <section className="d-evidence-summary" aria-label="Evidence summary">
          <div><span>ROWS</span><strong>3.20M</strong><small>declared</small></div>
          <div><span>ROW GROUPS</span><strong>12</strong><small>footer</small></div>
          <div><span>COLUMNS</span><strong>48</strong><small>physical leaves</small></div>
          <div><span>COVERAGE</span><strong>41%</strong><small>anchor scope partial</small></div>
        </section>

        <div className="d-evidence-layout">
          <StructureEvidence />
          <PlanShelf />
        </div>
      </main>

      <aside className="d-liquid-inspector liquid-surface owned-native" aria-label="Native edge-to-edge inspector">
        <header><span className="nav-color nav-color--blue">▥</span><div><strong>event_time</strong><small>Parquet Column Chunk</small></div><button type="button" aria-label="Hide inspector">×</button></header>
        <div className="d-inspector-preview">
          <span>MIN / MAX</span>
          <strong>2026-07-01</strong>
          <i aria-hidden="true" />
          <strong>2026-07-30</strong>
        </div>
        <dl>
          <div><dt>Node Reference</dt><dd><code>rg:0/col:0</code></dd></div>
          <div><dt>Encoding</dt><dd>DELTA_BINARY</dd></div>
          <div><dt>Compression</dt><dd>ZSTD</dd></div>
          <div><dt>Values</dt><dd>250,000</dd></div>
        </dl>
        <div className="d-native-evidence"><span aria-hidden="true">✓</span><div><strong>Observed</strong><p>Footer evidence from the pinned revision.</p></div></div>
        <button className="liquid-control d-inspector-action" type="button">Reveal in Column View</button>
        <footer>APPKIT INSPECTOR · SHARED SEMANTIC TINT</footer>
      </aside>

      <div className="d-design-caption"><strong>macOS 27</strong><span>Full-edge sidebar · uniform scroll edge · colored icons · concentric surfaces · interactive glass</span></div>
    </article>
  );
}

function VariantE() {
  return (
    <article className="simulated-window variant-e" aria-label="Variant E, chromatic focus workspace">
      <div className="e-chromatic-field" aria-hidden="true"><i /><i /><i /></div>

      <header className="e-floating-toolbar owned-native" aria-label="Native floating toolbar islands">
        <div className="e-traffic-island liquid-surface"><TrafficLights native /><span className="e-app-dot">P</span></div>
        <LiquidGroup label="History and navigation">
          <LiquidIcon glyph="‹" label="Back" />
          <LiquidIcon glyph="›" label="Forward" />
          <LiquidIcon glyph="◇" label="Targets" />
        </LiquidGroup>
        <button className="e-document-title liquid-control" type="button"><span><strong>Run 0042</strong><small>events.parquet · physical plan</small></span><b>⌄</b></button>
        <LiquidGroup label="Plan representation">
          <LiquidIcon glyph="⌁" label="Graph representation" active />
          <LiquidIcon glyph="≣" label="Operation tree" />
          <LiquidIcon glyph="{ }" label="Raw plan" />
        </LiquidGroup>
        <LiquidGroup label="Workspace actions">
          <LiquidIcon glyph="⇄" label="Compare plan" />
          <LiquidIcon glyph="◫" label="Split workspace" />
          <LiquidIcon glyph="ⓘ" label="Toggle context" active />
        </LiquidGroup>
      </header>

      <nav className="e-document-ribbon owned-web" aria-label="Open inspection documents">
        <button type="button"><span className="nav-color nav-color--blue">P</span><span><strong>events.parquet</strong><small>Structure</small></span></button>
        <button className="is-active" type="button"><span className="nav-color nav-color--green">⌁</span><span><strong>Run 0042</strong><small>Physical Plan</small></span></button>
        <button type="button"><span className="nav-color nav-color--cyan">I</span><span><strong>orders@s8472</strong><small>Snapshot</small></span></button>
        <button type="button" aria-label="Open another document">＋</button>
      </nav>

      <nav className="e-tool-orbit liquid-surface owned-native" aria-label="Focused workspace tools">
        <button className="is-active" type="button" aria-label="Select"><span>⌖</span><small>Select</small></button>
        <button type="button" aria-label="Fit graph"><span>⊙</span><small>Fit</small></button>
        <button type="button" aria-label="Find node"><span>⌕</span><small>Find</small></button>
        <button type="button" aria-label="Show scan bindings"><span>↗</span><small>Bindings</small></button>
      </nav>

      <main className="e-plan-plane owned-web" aria-label="Plan graph evidence canvas">
        <header className="e-plan-heading">
          <div><span>DATAFUSION · TERMINAL EXECUTION</span><h1>Physical Plan</h1><p>Authoritative raw artifact available · projection v1</p></div>
          <div className="e-run-facts"><span><b>42.7 ms</b>Total</span><span><b>4 / 4</b>Nodes</span><span><b>1 / 12</b>Row groups</span></div>
        </header>
        <PlanGraph />
        <section className="e-raw-peek" aria-label="Raw plan preview">
          <header><strong>Raw Artifact</strong><span>authoritative · 4 lines</span><button type="button">Expand</button></header>
          <code>SortExec: expr=[event_time@2 DESC] → ProjectionExec → FilterExec → ParquetExec</code>
        </section>
      </main>

      <aside className="e-context-card liquid-surface owned-native" aria-label="Selected plan node context">
        <header><span className="e-node-symbol">⌗</span><div><strong>ParquetExec</strong><small>Observed scan operator</small></div><button type="button" aria-label="Close context">×</button></header>
        <div className="e-runtime-metric"><span>OUTPUT</span><strong>31.6 MB</strong><small>same execution instance</small></div>
        <dl><div><dt>Target</dt><dd>events.parquet</dd></div><div><dt>Projection</dt><dd>8 / 48 columns</dd></div><div><dt>Pruning</dt><dd>11 row groups</dd></div></dl>
        <button className="liquid-control is-prominent" type="button">Reveal Scan Binding</button>
      </aside>

      <div className="e-design-caption"><strong>Xcode 27-inspired theme flow</strong><span>Color reaches the whole window; evidence surfaces remain legible and opaque.</span></div>
    </article>
  );
}

function LiquidGroup({ label, children }: { label: string; children: ReactNode }) {
  return <div className="liquid-group liquid-surface" role="group" aria-label={label}>{children}</div>;
}

function LiquidIcon({ glyph, label, active = false }: { glyph: string; label: string; active?: boolean }) {
  return <button className={`liquid-icon liquid-control ${active ? "is-active" : ""}`} type="button" aria-label={label} title={label}><span aria-hidden="true">{glyph}</span></button>;
}

function LiquidDocumentDock() {
  return (
    <nav className="d-document-dock liquid-surface owned-web" aria-label="Open inspection documents">
      <button className="is-active" type="button"><span className="nav-color nav-color--blue">P</span><span><strong>events.parquet</strong><small>Structure</small></span></button>
      <button type="button"><span className="nav-color nav-color--cyan">I</span><span><strong>orders@s8472</strong><small>Iceberg</small></span></button>
      <button type="button"><span className="nav-color nav-color--amber">PG</span><span><strong>warehouse.orders</strong><small>PostgreSQL</small></span></button>
      <button type="button" aria-label="Open another document">＋</button>
    </nav>
  );
}

function PlanGraph() {
  return (
    <section className="plan-graph" aria-label="Derived physical plan graph">
      <svg className="plan-connectors" viewBox="0 0 900 460" preserveAspectRatio="none" aria-hidden="true">
        <path d="M450 70 C450 105 450 105 450 140" />
        <path d="M450 205 C450 240 450 240 450 274" />
        <path d="M450 338 C450 370 330 372 330 402" />
        <path d="M450 338 C450 370 640 372 640 402" />
      </svg>
      <button className="plan-node plan-node--sort" type="button"><span>01</span><div><strong>SortExec</strong><small>event_time DESC</small></div><b>8.4 ms</b></button>
      <button className="plan-node plan-node--projection" type="button"><span>02</span><div><strong>ProjectionExec</strong><small>8 expressions</small></div><b>1.3 ms</b></button>
      <button className="plan-node plan-node--filter" type="button"><span>03</span><div><strong>FilterExec</strong><small>region = 'APAC'</small></div><b>4.8 ms</b></button>
      <button className="plan-node plan-node--scan is-selected" type="button"><span>04</span><div><strong>ParquetExec</strong><small>events.parquet</small></div><b>31.6 MB</b></button>
      <button className="resource-node" type="button"><span className="nav-color nav-color--blue">P</span><div><strong>Row Group 0</strong><small>Scan Binding · observed</small></div><b>1 / 12</b></button>
      <div className="plan-provenance"><span>✓</span><strong>same_execution_instance</strong><small>Run 0042 · terminal</small></div>
    </section>
  );
}

function TrafficLights({ native }: { native: boolean }) {
  return (
    <div className={`traffic-lights-demo ${native ? "is-native" : "is-simulated"}`} aria-label={native ? "Native macOS window controls (simulated preview)" : "Custom simulated window controls"}>
      <i /><i /><i />
    </div>
  );
}

function ChromeButton({ glyph, label }: { glyph: string; label: string }) {
  return <button className="chrome-button" type="button" aria-label={label} title={label}><span aria-hidden="true">{glyph}</span></button>;
}

function DocumentTabs({ mode }: { mode: "content" | "inline" | "custom" }) {
  return (
    <nav className={`document-tabs document-tabs--${mode}`} aria-label="Inspection documents">
      <button className="document-tab is-active" type="button"><span className="format-mark parquet">P</span><span>events.parquet</span><small>local</small></button>
      <button className="document-tab" type="button"><span className="format-mark iceberg">I</span><span>orders@s8472</span><small>Iceberg</small></button>
      <button className="document-tab" type="button"><span className="format-mark postgres">PG</span><span>warehouse.orders</span><small>PostgreSQL</small></button>
      {mode !== "inline" && <button className="tab-add" type="button" aria-label="Open another target">＋</button>}
    </nav>
  );
}

function TargetNavigator({ embedded = false }: { embedded?: boolean }) {
  return (
    <aside className={`target-navigator ${embedded ? "is-embedded" : ""}`} aria-label="Target navigator">
      {!embedded && <div className="region-title"><strong>Navigator</strong><button type="button" aria-label="Navigator options">•••</button></div>}
      <div className="navigator-section">
        <div className="section-label">OPEN TARGETS <span>3</span></div>
        <button className="target-item is-active" type="button">
          <span className="format-mark parquet">P</span>
          <span><strong>events.parquet</strong><small>Local file · revision pinned</small></span>
          <em>✓</em>
        </button>
        <button className="target-item" type="button">
          <span className="format-mark iceberg">I</span>
          <span><strong>orders@s8472</strong><small>S3 · Iceberg → Parquet</small></span>
          <em>✓</em>
        </button>
        <button className="target-item" type="button">
          <span className="format-mark postgres">PG</span>
          <span><strong>warehouse.orders</strong><small>PostgreSQL · snapshot scoped</small></span>
          <em>◌</em>
        </button>
      </div>
      <div className="navigator-section">
        <div className="section-label">VIEWS</div>
        <button className="nav-view is-active" type="button"><span>≣</span>Physical Structure<kbd>1</kbd></button>
        <button className="nav-view" type="button"><span>⌘</span>Logical Schema<kbd>2</kbd></button>
        <button className="nav-view" type="button"><span>⌁</span>Execution Runs<kbd>3</kbd></button>
        <button className="nav-view" type="button"><span>⇄</span>Comparisons<kbd>4</kbd></button>
      </div>
      <div className="navigator-note"><span>MOCK</span> Evidence is static and bounded.</div>
    </aside>
  );
}

function ModuleHeader({ compact }: { compact: boolean }) {
  return (
    <header className={`module-header ${compact ? "is-compact" : ""}`}>
      <div>
        <span className="eyebrow-demo">PARQUET · TARGET REVISION</span>
        <strong>Physical Structure</strong>
        {!compact && <small>/Users/me/data/events.parquet · 184.2 MB · modified 09:42:18</small>}
      </div>
      <div className="module-actions">
        <div className="segmented-demo" role="group" aria-label="Structure view">
          <button className="is-active" type="button">Outline</button><button type="button">Columns</button><button type="button">Raw</button>
        </div>
        <button className="compare-button" type="button"><span aria-hidden="true">⇄</span> Compare With…</button>
      </div>
    </header>
  );
}

function StructureEvidence() {
  return (
    <section className="structure-panel" aria-label="Parquet structure evidence">
      <header className="panel-bar">
        <div><strong>Structure nodes</strong><span>5 shown · anchor scope partial</span></div>
        <div className="coverage-chip"><span>◔</span> Coverage 41%</div>
      </header>
      <div className="structure-table" role="table" aria-label="Native Parquet structure">
        <div className="structure-row is-header" role="row">
          <span role="columnheader">Native kind</span><span role="columnheader">Identity</span><span role="columnheader">Range / pages</span><span role="columnheader">Size</span><span role="columnheader">Availability</span>
        </div>
        {structureRows.map((row, index) => (
          <button className={`structure-row ${index === 1 ? "is-selected" : ""}`} role="row" type="button" key={row.identity}>
            <span role="cell"><i className="node-glyph" aria-hidden="true">{index === 0 ? "▣" : index === 3 ? "⌗" : "▥"}</i>{row.kind}</span>
            <code role="cell">{row.identity}</code>
            <code role="cell">{row.range}</code>
            <span role="cell" className="number-cell">{row.size}</span>
            <span role="cell" className={`availability availability--${row.status.toLowerCase().replace(" ", "-")}`}><b aria-hidden="true">{row.mark}</b>{row.status}</span>
          </button>
        ))}
      </div>
      <footer className="panel-status"><span>Node References bound to revision <code>local:9f3a…21c</code></span><span>100 item page · max 500</span></footer>
    </section>
  );
}

function ContextInspector({ embedded = false }: { embedded?: boolean }) {
  return (
    <aside className={`context-inspector ${embedded ? "is-embedded" : ""}`} aria-label="Selection inspector">
      {!embedded && <div className="region-title"><strong>Inspector</strong><button type="button" aria-label="Hide inspector">×</button></div>}
      <section>
        <span className="eyebrow-demo">SELECTED NODE</span>
        <h2>event_time</h2>
        <p>Parquet Column Chunk</p>
      </section>
      <dl>
        <div><dt>Node Reference</dt><dd><code>rg:0/col:0</code></dd></div>
        <div><dt>Physical type</dt><dd>INT64</dd></div>
        <div><dt>Logical type</dt><dd>TIMESTAMP(µs)</dd></div>
        <div><dt>Compression</dt><dd>ZSTD</dd></div>
        <div><dt>Values</dt><dd>250,000</dd></div>
        <div><dt>Nulls</dt><dd>0</dd></div>
      </dl>
      <section className="evidence-callout">
        <strong><span aria-hidden="true">✓</span> Observed evidence</strong>
        <p>Read from the pinned Parquet footer. No inferred equivalence.</p>
      </section>
      <section className="inspector-links">
        <button type="button">Reveal in Columns</button><button type="button">Copy Node Reference</button>
      </section>
    </aside>
  );
}

function PlanShelf({ vertical = false }: { vertical?: boolean }) {
  return (
    <section className={`plan-shelf ${vertical ? "is-vertical" : ""}`} aria-label="Execution plan evidence">
      <header className="panel-bar">
        <div><strong>Execution Run 0042</strong><span>DataFusion physical · terminal</span></div>
        <span className="evidence-binding"><b>✓</b> same execution</span>
      </header>
      <div className="plan-content">
        {planRows.map((row) => (
          <div className="plan-row" key={row.op} style={{ "--plan-depth": row.depth } as CSSProperties}>
            <span className="plan-branch" aria-hidden="true">{row.depth ? "└─" : "◆"}</span>
            <strong>{row.op}</strong><span>{row.detail}</span><code>{row.metric}</code>
          </div>
        ))}
      </div>
      <footer className="panel-status"><span>Raw artifact authoritative</span><span>Projection v1 · 4/4 nodes</span></footer>
    </section>
  );
}

function VariantSwitcher({ variant, onPrevious, onNext }: { variant: { key: VariantKey; name: string; stance: string }; onPrevious(): void; onNext(): void }) {
  return (
    <nav className="variant-switcher" aria-label="Design variant switcher">
      <button type="button" onClick={onPrevious} aria-label="Previous design variant">←</button>
      <div><strong>{variant.key} — {variant.name}</strong><span>{variant.stance}</span></div>
      <button type="button" onClick={onNext} aria-label="Next design variant">→</button>
    </nav>
  );
}

function readVariant(): VariantKey {
  const value = new URLSearchParams(window.location.search).get("variant")?.toUpperCase();
  return value === "A" || value === "B" || value === "C" || value === "D" ? value : "E";
}

function readSystemAppearance(): ResolvedAppearance {
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

function setVariantAndUrl(variant: VariantKey, setVariant: (variant: VariantKey) => void) {
  const url = new URL(window.location.href);
  url.searchParams.set("variant", variant);
  window.history.replaceState({}, "", url);
  setVariant(variant);
}

function capitalize(value: string) {
  return value.charAt(0).toUpperCase() + value.slice(1);
}
