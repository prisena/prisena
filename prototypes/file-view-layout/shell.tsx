// PROTOTYPE / THROWAWAY. The shell pieces every variant is judged inside:
// the production title row, Status Bar, icons and dock-region styling, plus
// the two surfaces that are new here — a structure tree that selects and
// hovers nodes, and the byte-order strip. Each variant lays these out
// differently; none of this owns a Route, a Session or a read.
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react";
import { AppearanceMenu } from "../../src/components/overlays/AppearanceMenu";
import { WorkbenchIcon, type WorkbenchIconName } from "../../src/components/primitives/WorkbenchIcon";
import { AppChrome } from "../../src/components/workbench/AppChrome";
import { StatusBar } from "../../src/components/workbench/StatusBar";
import { parquetPageDescriptor } from "../../src/formats/frontend/parquetQuickLook";
import { useI18n } from "../../src/i18n";
import { cx } from "../../src/shared/classNames";
import {
  TARGET,
  contains,
  nodeIcon,
  nodeKey,
  nodeTone,
  sameNode,
  trailOf,
  type MockDocument,
  type NodeIdentity,
  type Segment,
} from "./model";

// ---------------------------------------------------------------------------
// Selection: one node every surface selects and one every surface hovers.
// ---------------------------------------------------------------------------

export interface Selection {
  readonly selected: NodeIdentity;
  readonly hovered: NodeIdentity | null;
  select(node: NodeIdentity): void;
  hover(node: NodeIdentity | null): void;
}

/** How a node is named on a crumb, a row or a strip segment. */
export function nodeLabel(node: NodeIdentity, document: MockDocument): string {
  switch (node.kind) {
    case "target": return document.overview.sourceName;
    case "parquetRowGroup": return `Row Group #${node.rowGroup}`;
    case "parquetColumnChunk": return document.structure.columnNames?.[node.column] ?? `Column Chunk #${node.column}`;
    case "parquetPage": return `Page #${node.page}`;
  }
}

// ---------------------------------------------------------------------------
// The window: title row, activity rail, three dock regions, editor, status bar.
// ---------------------------------------------------------------------------

export interface ShellSizes {
  readonly primary: number;
  readonly secondary: number;
  readonly panel: number;
}

const clamp = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value));

export function Shell({
  document,
  variantName,
  sizes,
  onSizes,
  primary,
  secondary,
  panel,
  children,
}: {
  document: MockDocument;
  variantName: string;
  sizes: ShellSizes;
  onSizes(next: ShellSizes): void;
  primary: ReactNode;
  /** `null` draws no Secondary Side Bar at all (Variant C). */
  secondary: ReactNode | null;
  panel: ReactNode;
  children: ReactNode;
}) {
  const style = {
    "--fvp-primary": `${sizes.primary}px`,
    "--fvp-secondary": secondary === null ? "0px" : `${sizes.secondary}px`,
    "--fvp-panel": `${sizes.panel}px`,
  } as CSSProperties;
  return (
    <div className="app-root fvp-root">
      <div className="inspector-workbench fvp-workbench">
        <AppChrome
          center={
            <div className="fvp-command-center" role="status">
              <WorkbenchIcon name="parquet" />
              <strong>File view layout</strong>
              <span>{variantName}</span>
            </div>
          }
          actions={<AppearanceMenu />}
        />
        <div className={cx("workspace-shell fvp-shell", secondary === null && "has-no-secondary")} style={style}>
          <ActivityRail />
          <section className="workbench-dock-region is-primarySidebar fvp-region" aria-label="Primary Side Bar">
            {primary}
          </section>
          <Sash className="is-primary" axis="x" onDelta={(delta) => onSizes({ ...sizes, primary: clamp(sizes.primary + delta, 160, 480) })} />
          <div className="workspace-center-stack fvp-center">
            <div className="workspace-editor-host fvp-editor">{children}</div>
          </div>
          {secondary !== null && (
            <>
              <Sash className="is-secondary" axis="x" onDelta={(delta) => onSizes({ ...sizes, secondary: clamp(sizes.secondary - delta, 200, 560) })} />
              <section className="workbench-dock-region is-secondarySidebar fvp-region" aria-label="Secondary Side Bar">
                {secondary}
              </section>
            </>
          )}
          <Sash className="is-panel" axis="y" onDelta={(delta) => onSizes({ ...sizes, panel: clamp(sizes.panel - delta, 90, 520) })} />
          <section className="workbench-dock-region is-bottomPanel fvp-region" aria-label="Panel">
            {panel}
          </section>
        </div>
        <StatusBar overview={document.overview} queryRunning={false} browserPreview />
      </div>
    </div>
  );
}

function ActivityRail() {
  const items: { name: WorkbenchIconName; label: string; active?: boolean }[] = [
    { name: "explorer", label: "Explorer", active: true },
    { name: "connections", label: "Connections" },
    { name: "generator", label: "Generate" },
  ];
  return (
    <nav className="activity-bar fvp-activity" aria-label="Activity">
      <div className="activity-bar__views">
        {items.map((item) => (
          <button key={item.name} type="button" className={cx("activity-bar__item", item.active && "is-active")} aria-label={item.label} title={item.label}>
            <WorkbenchIcon name={item.name} />
          </button>
        ))}
      </div>
      <div className="activity-bar__global">
        <button type="button" className="activity-bar__item" aria-label="Settings" title="Settings">
          <WorkbenchIcon name="settings" />
        </button>
      </div>
    </nav>
  );
}

/** A drag handle between two tracks; reports pointer movement along its axis. */
export function Sash({ axis, onDelta, className }: { axis: "x" | "y"; onDelta(delta: number): void; className?: string }) {
  const last = useRef<number | null>(null);
  const read = (event: ReactPointerEvent) => (axis === "x" ? event.clientX : event.clientY);
  return (
    <div
      className={cx("fvp-sash", `is-${axis}`, className)}
      role="separator"
      aria-orientation={axis === "x" ? "vertical" : "horizontal"}
      onPointerDown={(event) => {
        event.currentTarget.setPointerCapture(event.pointerId);
        last.current = read(event);
      }}
      onPointerMove={(event) => {
        if (last.current === null) return;
        const now = read(event);
        onDelta(now - last.current);
        last.current = now;
      }}
      onPointerUp={() => { last.current = null; }}
      onPointerCancel={() => { last.current = null; }}
    />
  );
}

/** A stacked Tool View with the production header. */
export function ToolView({ title, icon, actions, className, children }: {
  title: string;
  icon?: WorkbenchIconName;
  actions?: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  return (
    <section className={cx("workbench-tool-view fvp-tool-view", className)} aria-label={title}>
      <header>
        <span className="workbench-tool-view__collapse" aria-hidden="true"><span className="is-expanded"><WorkbenchIcon name="chevron" /></span></span>
        <strong>{icon && <WorkbenchIcon name={icon} />}<span>{title}</span></strong>
        <span className="workbench-tool-view__actions">{actions}</span>
      </header>
      <div className="workbench-tool-view__body fvp-tool-body">{children}</div>
    </section>
  );
}

export interface DockTab { readonly id: string; readonly label: string; readonly icon?: WorkbenchIconName }

/** A tabbed dock region body: the production tab strip over one view. */
export function DockTabs({ tabs, active, onSelect, actions, children }: {
  tabs: readonly DockTab[];
  active: string;
  onSelect(id: string): void;
  actions?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="fvp-tabbed">
      <div className="workbench-dock-tabs">
        <div className="workbench-dock-tabs__tablist" role="tablist">
          {tabs.map((tab) => (
            <div key={tab.id} className={cx("workbench-dock-tab", tab.id === active && "is-active")}>
              <button type="button" role="tab" aria-selected={tab.id === active} onClick={() => onSelect(tab.id)}>
                {tab.icon && <WorkbenchIcon name={tab.icon} />}
                <span>{tab.label}</span>
              </button>
            </div>
          ))}
        </div>
        <div className="workbench-dock-tabs__actions">{actions}</div>
      </div>
      <div className="workbench-dock-region__body">
        <div className="workbench-tool-view is-panel-view">
          <div className="workbench-tool-view__body fvp-tool-body">{children}</div>
        </div>
      </div>
    </div>
  );
}

/** The editor's tab strip and the structural crumbs of one node. */
export function EditorHeader({ document, node, onSelect, trailing }: {
  document: MockDocument;
  node: NodeIdentity;
  onSelect(node: NodeIdentity): void;
  trailing?: ReactNode;
}) {
  return (
    <>
      <div className="pane-tab-bar fvp-tab-bar">
        <div className="pane-local-tabs">
          <div className="workbench-tab is-active">
            <button type="button">
              <span className="workbench-tab__icon"><WorkbenchIcon name="parquet" /></span>
              <span className="workbench-tab__name">{document.overview.sourceName}</span>
            </button>
          </div>
          <div className="workbench-tab">
            <button type="button">
              <span className="workbench-tab__icon"><WorkbenchIcon name="run" /></span>
              <span className="workbench-tab__name">Run · mock-run-seeded</span>
            </button>
          </div>
        </div>
        <div className="pane-tab-bar__actions">{trailing}</div>
      </div>
      <div className="session-navigation">
        <div className="session-route-bar">
          <Crumbs document={document} node={node} onSelect={onSelect} />
        </div>
      </div>
    </>
  );
}

export function Crumbs({ document, node, onSelect }: {
  document: MockDocument;
  node: NodeIdentity;
  onSelect(node: NodeIdentity): void;
}) {
  return (
    <nav className="structural-breadcrumbs" aria-label="Structure">
      <ol>
        {trailOf(node).map((step) => (
          <li key={nodeKey(step)}>
            <button type="button" className={cx("structural-breadcrumbs__item", `is-tone-${nodeTone(step)}`)} onClick={() => onSelect(step)}>
              <span className="structural-breadcrumbs__item-icon"><WorkbenchIcon name={nodeIcon(step)} /></span>
              <span className="structural-breadcrumbs__item-label">{nodeLabel(step, document)}</span>
            </button>
            <span className="structural-breadcrumbs__separator" aria-hidden="true"><WorkbenchIcon name="chevron" /></span>
          </li>
        ))}
      </ol>
    </nav>
  );
}

// ---------------------------------------------------------------------------
// The structure tree: the Outline promoted to a selecting, hovering tree.
// ---------------------------------------------------------------------------

interface TreeRow {
  readonly id: string;
  readonly depth: number;
  readonly label: string;
  readonly count?: number;
  readonly icon: WorkbenchIconName;
  readonly tone: string;
  readonly node: NodeIdentity | null;
  readonly expandable: boolean;
  readonly placeholder?: boolean;
}

export function StructureTree({ document, selection, mode }: {
  document: MockDocument;
  selection: Selection;
  /** `structure`: Row Groups open at start; `outline`: as today, only File open. */
  mode: "structure" | "outline";
}) {
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(() => new Set(mode === "structure" ? ["file", "row-groups"] : ["file"]));
  const { structure, ensurePage, view } = document;
  const listRef = useRef<HTMLDivElement>(null);

  // The listing pages a disclosure opens are projected when it opens, as the
  // Outline lists a node's children lazily.
  useEffect(() => {
    if (expanded.has("row-groups")) ensurePage("row-groups");
  }, [ensurePage, expanded]);

  // A selection made elsewhere reveals its row, as Link-with-Editor does.
  useEffect(() => {
    const trail = trailOf(selection.selected);
    setExpanded((current) => {
      const next = new Set(current);
      next.add("file");
      if (trail.length > 1) next.add("row-groups");
      for (const step of trail.slice(0, -1)) if (step.kind !== "target") next.add(nodeKey(step));
      return next.size === current.size ? current : next;
    });
  }, [selection.selected]);

  const rows = useMemo((): TreeRow[] => {
    const out: TreeRow[] = [];
    const rowGroups = structure.rowGroups;
    out.push({ id: "file", depth: 0, label: "File", icon: "parquet", tone: "file", node: TARGET, expandable: true });
    if (!expanded.has("file")) return out;
    out.push({ id: "schema", depth: 1, label: "Schema", count: 13, icon: "schema", tone: "schema", node: null, expandable: false });
    out.push({ id: "row-groups", depth: 1, label: "Row Groups", count: rowGroups?.length ?? 12, icon: "rowGroup", tone: "row-group", node: null, expandable: true });
    if (expanded.has("row-groups")) {
      if (rowGroups === null) {
        const state = view.pages["row-groups"];
        out.push({ id: "row-groups:state", depth: 2, label: state?.status === "failed" ? state.error : "Listing…", icon: "rowGroup", tone: "row-group", node: null, expandable: false, placeholder: true });
      } else {
        for (const group of rowGroups) {
          const key = nodeKey(group.node);
          out.push({ id: key, depth: 2, label: group.label, icon: "rowGroup", tone: "row-group", node: group.node, expandable: true });
          if (!expanded.has(key) || group.node.kind !== "parquetRowGroup") continue;
          const chunks = structure.chunks[group.node.rowGroup];
          if (chunks === undefined) {
            const state = view.pages[`row-group:${group.node.rowGroup}`];
            out.push({ id: `${key}:state`, depth: 3, label: state?.status === "failed" ? "Not recorded in the Browser Mock" : "Listing…", icon: "columnChunk", tone: "column-chunk", node: null, expandable: false, placeholder: true });
            continue;
          }
          for (const chunk of chunks) {
            const chunkKey = nodeKey(chunk.node);
            out.push({ id: chunkKey, depth: 3, label: chunk.label, icon: "columnChunk", tone: "column-chunk", node: chunk.node, expandable: true });
            if (!expanded.has(chunkKey) || chunk.node.kind !== "parquetColumnChunk") continue;
            const pages = structure.pages[`${chunk.node.rowGroup}:${chunk.node.column}`];
            if (pages === undefined) {
              const state = view.pages[`column-chunk:${chunk.node.rowGroup}:${chunk.node.column}`];
              out.push({ id: `${chunkKey}:state`, depth: 4, label: state?.status === "failed" ? "Not recorded in the Browser Mock" : "Listing…", icon: "page", tone: "page", node: null, expandable: false, placeholder: true });
              continue;
            }
            for (const page of pages) {
              out.push({ id: nodeKey(page.node), depth: 4, label: page.note ? `${page.label} · ${page.note}` : page.label, icon: "page", tone: "page", node: page.node, expandable: false });
            }
          }
        }
      }
    }
    if (mode === "outline") {
      out.push({ id: "revision", depth: 1, label: "Revision", icon: "range", tone: "range", node: null, expandable: false });
      out.push({ id: "query", depth: 1, label: "Query", icon: "query", tone: "query", node: null, expandable: false });
    }
    return out;
  }, [expanded, mode, structure, view.pages]);

  const toggle = useCallback((row: TreeRow) => {
    setExpanded((current) => {
      const next = new Set(current);
      if (next.has(row.id)) next.delete(row.id); else next.add(row.id);
      return next;
    });
    if (row.node !== null && row.node.kind !== "target") {
      // Opening a node lists its children: the page that states them is projected.
      const descriptor = parquetPageDescriptor(row.node);
      ensurePage(descriptor.id, descriptor);
    }
  }, [ensurePage]);

  const selectedKey = nodeKey(selection.selected);
  useLayoutEffect(() => {
    listRef.current?.querySelector<HTMLElement>(`[data-node="${selectedKey}"]`)?.scrollIntoView({ block: "nearest" });
  }, [selectedKey, rows]);

  return (
    <div ref={listRef} className="inspection-session-outline fvp-tree" role="tree" aria-label="Structure">
      <div className="inspection-session-outline__tree">
        {rows.map((row) => {
          const current = row.node !== null && sameNode(row.node, selection.selected);
          const pointed = row.node !== null && sameNode(row.node, selection.hovered);
          return (
            <div
              key={row.id}
              data-node={row.node === null ? undefined : nodeKey(row.node)}
              className={cx("inspection-session-outline__row", current && "is-current", pointed && "is-pointed", row.placeholder && "is-placeholder", row.node !== null && "is-navigable")}
              role="treeitem"
              aria-level={row.depth + 1}
              aria-selected={current}
              aria-expanded={row.expandable ? expanded.has(row.id) : undefined}
              style={{ "--outline-depth": row.depth } as CSSProperties}
              onPointerEnter={row.node === null ? undefined : () => selection.hover(row.node)}
              onPointerLeave={row.node === null ? undefined : () => selection.hover(null)}
              onClick={() => { if (row.node !== null) selection.select(row.node); }}
              onDoubleClick={() => { if (row.expandable) toggle(row); }}
            >
              {row.expandable ? (
                <button type="button" tabIndex={-1} className="inspection-session-outline__disclosure" aria-label={`Toggle ${row.label}`}
                  onClick={(event) => { event.stopPropagation(); toggle(row); }}>
                  <span className={expanded.has(row.id) ? "is-expanded" : ""}><WorkbenchIcon name="chevron" /></span>
                </button>
              ) : <span className="inspection-session-outline__spacer" aria-hidden="true" />}
              <span className={`inspection-session-outline__node-icon is-${row.tone}`} aria-hidden="true"><WorkbenchIcon name={row.icon} /></span>
              {row.node !== null
                ? <button type="button" tabIndex={-1} className="inspection-session-outline__route">{row.label}{row.count !== undefined && <span className="fvp-tree-count"> · {row.count}</span>}</button>
                : <span className="inspection-session-outline__group-label">{row.label}{row.count !== undefined && <span className="fvp-tree-count"> · {row.count}</span>}</span>}
            </div>
          );
        })}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// The byte-order strip: the file in file order, to scale.
// ---------------------------------------------------------------------------

interface Band {
  readonly title: string;
  readonly start: number;
  readonly end: number;
  readonly segments: readonly Segment[];
  /** The parent's segment this band zooms into, for the bracket. */
  readonly parent: NodeIdentity | null;
}

function useWidth(): [React.RefObject<HTMLDivElement | null>, number] {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return undefined;
    const update = () => setWidth(element.getBoundingClientRect().width);
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return [ref, width];
}

const MAGIC = 4;

export function ByteStrip({ document, selection, mode }: {
  document: MockDocument;
  selection: Selection;
  /** `thin`: one band of the file; `master`: the file, then the selected Row Group, then the selected Column Chunk. */
  mode: "thin" | "master";
}) {
  const { formats } = useI18n();
  const { structure, ensurePage } = document;
  const focus = selection.selected;
  const trail = trailOf(focus);
  const focusRowGroup = trail.find((step) => step.kind === "parquetRowGroup") ?? null;
  const focusChunk = trail.find((step) => step.kind === "parquetColumnChunk") ?? null;

  useEffect(() => { ensurePage("row-groups"); }, [ensurePage]);
  // The master bands zoom into pages the selection names; project them.
  useEffect(() => {
    if (mode !== "master") return;
    for (const node of [focusRowGroup, focusChunk]) {
      if (node === null) continue;
      const descriptor = parquetPageDescriptor(node);
      ensurePage(descriptor.id, descriptor);
    }
  }, [ensurePage, focusChunk, focusRowGroup, mode]);

  const bands = useMemo((): Band[] => {
    const rowGroups = structure.rowGroups;
    if (rowGroups === null) return [];
    const fileSegments: Segment[] = [
      { node: TARGET, label: "PAR1", offset: 0, length: MAGIC, note: "magic" },
      ...rowGroups,
    ];
    if (structure.footer !== null) {
      fileSegments.push({ node: TARGET, label: "Indexes · footer", offset: structure.footer.offset, length: structure.footer.length, note: "footer" });
      fileSegments.push({ node: TARGET, label: "len · PAR1", offset: structure.fileSize - 8, length: 8, note: "magic" });
    }
    const out: Band[] = [{ title: "File", start: 0, end: structure.fileSize, segments: fileSegments, parent: null }];
    if (mode !== "master") return out;
    if (focusRowGroup !== null && focusRowGroup.kind === "parquetRowGroup") {
      const group = rowGroups.find((segment) => sameNode(segment.node, focusRowGroup));
      const chunks = structure.chunks[focusRowGroup.rowGroup];
      if (group !== undefined) {
        out.push({ title: group.label, start: group.offset, end: group.offset + group.length, segments: chunks ?? [], parent: focusRowGroup });
      }
      if (focusChunk !== null && focusChunk.kind === "parquetColumnChunk" && chunks !== undefined) {
        const chunk = chunks.find((segment) => sameNode(segment.node, focusChunk));
        const pages = structure.pages[`${focusChunk.rowGroup}:${focusChunk.column}`];
        if (chunk !== undefined) {
          out.push({ title: chunk.label, start: chunk.offset, end: chunk.offset + chunk.length, segments: pages ?? [], parent: focusChunk });
        }
      }
    }
    return out;
  }, [focusChunk, focusRowGroup, mode, structure]);

  const [ref, width] = useWidth();

  if (bands.length === 0) {
    const state = document.view.pages["row-groups"];
    return <div className={cx("fvp-strip-host", `is-${mode}`)} ref={ref}><p className="fvp-strip-state">{state?.status === "failed" ? state.error : "Projecting the Row Groups listing…"}</p></div>;
  }

  return (
    <div className={cx("fvp-strip-host", `is-${mode}`)} ref={ref}>
      {bands.map((band, index) => {
        const span = Math.max(1, band.end - band.start);
        const scale = width / span;
        let cursor = 0;
        const placed = band.segments.map((segment) => {
          const natural = (segment.offset - band.start) * scale;
          const size = Math.min(width, Math.max(3, segment.length * scale));
          const left = Math.max(0, Math.min(width - size, Math.max(cursor, natural)));
          cursor = left + size + 1;
          return { segment, left, size };
        });
        const zoomed = index + 1 < bands.length ? bands[index + 1]!.parent : null;
        return (
          <div key={band.title} className="fvp-band">
            {mode === "master" && (
              <div className="fvp-band__title">
                <span>{band.title}</span>
                <small>{formats.bytes(band.start)} – {formats.bytes(band.end)} · {formats.bytes(span)}</small>
              </div>
            )}
            <div className="fvp-strip" role="list" aria-label={band.title}>
              {placed.map(({ segment, left, size }) => {
                const own = segment.node.kind !== "target";
                const selected = own && (sameNode(segment.node, selection.selected) || (mode === "thin" && contains(segment.node, selection.selected) && !sameNode(segment.node, TARGET)));
                const hovered = own && selection.hovered !== null && (sameNode(segment.node, selection.hovered) || (mode === "thin" && contains(segment.node, selection.hovered)));
                const tone = segment.note === "magic" ? "magic" : segment.note === "footer" ? "footer" : nodeTone(segment.node);
                const short = segment.node.kind === "parquetRowGroup" ? `RG ${segment.node.rowGroup}` : segment.node.kind === "parquetPage" ? `p${segment.node.page}` : segment.label;
                const wide = size > 26;
                const full = size > 96;
                const isZoomed = zoomed !== null && sameNode(segment.node, zoomed);
                return (
                  <button
                    key={`${segment.offset}:${segment.label}`}
                    type="button"
                    role="listitem"
                    className={cx("fvp-seg", `is-${tone}`, selected && "is-selected", hovered && "is-hovered", isZoomed && "is-zoomed")}
                    style={{ left, width: size }}
                    title={`${segment.label} · ${formats.bytes(segment.length)} at ${formats.bytes(segment.offset)}${segment.note ? ` · ${segment.note}` : ""}`}
                    onClick={own ? () => selection.select(segment.node) : undefined}
                    onDoubleClick={own ? () => selection.select(segment.node) : undefined}
                    onPointerEnter={own ? () => selection.hover(segment.node) : undefined}
                    onPointerLeave={own ? () => selection.hover(null) : undefined}
                  >
                    {wide && <span>{full ? segment.label : short}</span>}
                    {full && size > 150 && <small>{formats.bytes(segment.length)}</small>}
                  </button>
                );
              })}
              {band.segments.length === 0 && (
                <p className="fvp-strip-state">
                  {band.parent !== null && document.view.pages[band.parent.kind === "parquetRowGroup" ? `row-group:${band.parent.rowGroup}` : band.parent.kind === "parquetColumnChunk" ? `column-chunk:${band.parent.rowGroup}:${band.parent.column}` : ""]?.status === "failed"
                    ? "Not recorded in the Browser Mock"
                    : "Projecting…"}
                </p>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
}
