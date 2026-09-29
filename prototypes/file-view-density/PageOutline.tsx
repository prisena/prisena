// PROTOTYPE / THROWAWAY. The Outline as the product draws it: the document's
// own outline, children listed lazily through each node's retained listing,
// the current page marked, and the Tab's one page pointer shared with the
// Quick Look (hover a row, its picture node lights; rest on a node, its row
// rings). It reveals the current page by opening the listings above it.
import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore, type CSSProperties } from "react";
import { outlineVisual } from "../../src/components/document/documentIcons";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { decodeOutlineListing } from "../../src/formats/frontend/documentModel";
import { cx } from "../../src/shared/classNames";
import type { DocumentOutlineListing, DocumentOutlineNode, DocumentPageDescriptor } from "../../src/types";
import type { DocumentPagePointer } from "../../src/workbench/documentPointer";
import type { MockDocument } from "../file-view-layout/model";

type Listing =
  | { readonly status: "loading" }
  | { readonly status: "loaded"; readonly listing: DocumentOutlineListing }
  | { readonly status: "failed"; readonly error: string };

interface Row {
  readonly key: string;
  readonly depth: number;
  readonly kind: "node" | "state";
  readonly node?: DocumentOutlineNode;
  readonly label: string;
  readonly pageId: string | null;
  readonly expandable: boolean;
  readonly expanded: boolean;
}

export function pageOfNode(node: DocumentOutlineNode): string | null {
  return node.pageId ?? node.deferredPage?.id ?? null;
}

/** The pages above one page, outermost first, by the Worker's own page ids. */
export function ancestorPages(pageId: string, landing: string): string[] {
  let match = /^row-group:(\d+)$/.exec(pageId);
  if (match) return [landing, "row-groups"];
  match = /^column-chunk:(\d+):(\d+)$/.exec(pageId);
  if (match) return [landing, "row-groups", `row-group:${match[1]}`];
  match = /^page:(\d+):(\d+):(\d+)$/.exec(pageId);
  if (match) return [landing, "row-groups", `row-group:${match[1]}`, `column-chunk:${match[1]}:${match[2]}`];
  match = /^page-detail:(\d+):(\d+):(\d+)$/.exec(pageId);
  if (match) {
    return [landing, "row-groups", `row-group:${match[1]}`, `column-chunk:${match[1]}:${match[2]}`,
      `page:${match[1]}:${match[2]}:${match[3]}`];
  }
  if (pageId.startsWith("schema-field:")) return [landing, "schema"];
  if (pageId === "schema" || pageId === "row-groups") return [landing];
  return [];
}

export function PageOutline({ document, current, landing, pointer, onOpen }: {
  document: MockDocument;
  current: string;
  landing: string;
  pointer: DocumentPagePointer;
  onOpen(pageId: string, descriptor?: DocumentPageDescriptor): void;
}) {
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(() => new Set(["file"]));
  const [listings, setListings] = useState<Readonly<Record<string, Listing>>>({});
  const pointed = useSyncExternalStore(pointer.subscribe, pointer.current, pointer.current);
  const { project } = document;

  // Each listing is asked for once; a ref, so a Strict Mode double render
  // cannot ask twice.
  const requested = useRef(new Set<string>());
  const load = useCallback((node: DocumentOutlineNode) => {
    const more = node.more;
    if (more === undefined || requested.current.has(node.id)) return;
    requested.current.add(node.id);
    setListings((known) => ({ ...known, [node.id]: { status: "loading" } }));
    project(more)
      .then((value) => {
        const listing = decodeOutlineListing(value);
        setListings((latest) => ({ ...latest, [node.id]: { status: "loaded", listing } }));
      })
      .catch((failure: unknown) => {
        const error = failure instanceof Error ? failure.message : String(failure);
        setListings((latest) => ({ ...latest, [node.id]: { status: "failed", error } }));
      });
  }, [project]);

  const childrenOf = useCallback((node: DocumentOutlineNode): readonly DocumentOutlineNode[] | null => {
    if (node.children !== undefined && node.children.length > 0) return node.children;
    const listed = listings[node.id];
    return listed?.status === "loaded" ? listed.listing.nodes : null;
  }, [listings]);

  const expandable = (node: DocumentOutlineNode) => (node.children?.length ?? 0) > 0 || node.more !== undefined;

  // Reveal the current page: open every node above it as its listing arrives.
  const ancestors = useMemo(() => new Set(ancestorPages(current, landing)), [current, landing]);
  useEffect(() => {
    const open = new Set<string>();
    const walk = (nodes: readonly DocumentOutlineNode[]) => {
      for (const node of nodes) {
        const page = pageOfNode(node);
        if (page === null || !ancestors.has(page) || !expandable(node)) continue;
        open.add(node.id);
        if ((node.children?.length ?? 0) === 0) load(node);
        const children = childrenOf(node);
        if (children !== null) walk(children);
      }
    };
    walk(document.overview.document.outline);
    setExpanded((known) => {
      if ([...open].every((id) => known.has(id))) return known;
      return new Set([...known, ...open]);
    });
  }, [ancestors, childrenOf, document.overview.document.outline, load]);

  const rows = useMemo((): Row[] => {
    const out: Row[] = [];
    const walk = (nodes: readonly DocumentOutlineNode[], depth: number) => {
      for (const node of nodes) {
        const open = expanded.has(node.id);
        const label = node.count !== undefined ? `${node.label} · ${node.count}` : node.label;
        out.push({ key: node.id, depth, kind: "node", node, label, pageId: pageOfNode(node), expandable: expandable(node), expanded: open });
        if (!open) continue;
        const children = childrenOf(node);
        if (children !== null) {
          walk(children, depth + 1);
          continue;
        }
        const listed = listings[node.id];
        if (listed?.status === "failed") {
          out.push({ key: `${node.id}:failed`, depth: depth + 1, kind: "state", label: "Not recorded in the Browser Mock", pageId: null, expandable: false, expanded: false });
        } else if (node.more !== undefined) {
          out.push({ key: `${node.id}:loading`, depth: depth + 1, kind: "state", label: "Listing…", pageId: null, expandable: false, expanded: false });
        }
      }
    };
    walk(document.overview.document.outline, 0);
    return out;
  }, [childrenOf, document.overview.document.outline, expanded, listings]);

  const toggle = (node: DocumentOutlineNode) => {
    setExpanded((known) => {
      const next = new Set(known);
      if (next.has(node.id)) next.delete(node.id); else next.add(node.id);
      return next;
    });
    if ((node.children?.length ?? 0) === 0) load(node);
  };

  return (
    <div className="inspection-session-outline fvd-outline" role="tree" aria-label="Outline">
      <div className="inspection-session-outline__tree">
        {rows.map((row) => {
          const node = row.node;
          if (row.kind === "state" || node === undefined) {
            return (
              <div key={row.key} className="inspection-session-outline__row is-placeholder" role="treeitem" aria-level={row.depth + 1}
                style={{ "--outline-depth": row.depth } as CSSProperties}>
                <span className="inspection-session-outline__spacer" aria-hidden="true" />
                <span className="inspection-session-outline__spacer" aria-hidden="true" />
                <span className="inspection-session-outline__group-label">{row.label}</span>
              </div>
            );
          }
          const visual = outlineVisual(node.icon ?? node.deferredPage?.icon ?? null) ?? { icon: "page" as const, tone: "page" as const };
          const isCurrent = row.pageId !== null && row.pageId === current;
          return (
            <div
              key={row.key}
              className={cx(
                "inspection-session-outline__row",
                isCurrent && "is-current",
                row.pageId !== null && "is-navigable",
                row.pageId !== null && row.pageId === pointed && "is-pointed",
              )}
              role="treeitem"
              aria-level={row.depth + 1}
              aria-current={isCurrent ? "location" : undefined}
              aria-expanded={row.expandable ? row.expanded : undefined}
              style={{ "--outline-depth": row.depth } as CSSProperties}
              onPointerEnter={row.pageId === null ? undefined : () => pointer.point(row.pageId)}
              onPointerLeave={row.pageId === null ? undefined : () => { if (pointer.current() === row.pageId) pointer.point(null); }}
              onClick={() => {
                if (node.pageId !== undefined) onOpen(node.pageId);
                else if (node.deferredPage !== undefined) onOpen(node.deferredPage.id, node.deferredPage);
              }}
            >
              {row.expandable ? (
                <button type="button" tabIndex={-1} className="inspection-session-outline__disclosure" aria-label={`Toggle ${node.label}`}
                  onClick={(event) => { event.stopPropagation(); toggle(node); }}>
                  <span className={row.expanded ? "is-expanded" : ""}><WorkbenchIcon name="chevron" /></span>
                </button>
              ) : <span className="inspection-session-outline__spacer" aria-hidden="true" />}
              <span className={`inspection-session-outline__node-icon is-${visual.tone}`} aria-hidden="true">
                <WorkbenchIcon name={visual.icon} />
              </span>
              <button type="button" tabIndex={-1} className="inspection-session-outline__route">{row.label}</button>
            </div>
          );
        })}
      </div>
    </div>
  );
}
