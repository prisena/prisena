import { DOCUMENT_BOUNDS } from "../../formats/frontend/documentModel";
import type {
  DocumentBreadcrumb,
  DocumentOutlineNode,
  DocumentPageDescriptor,
  DocumentSessionView,
} from "../../types";
import { MAX_SESSION_OUTLINE_NODES } from "../../workbench/documentState";

export interface DocumentBreadcrumbPage {
  readonly id: string;
  readonly breadcrumbs: readonly DocumentBreadcrumb[];
  readonly icon: string | null;
  /** Only an Outline listing knows this page; opening must record its descriptor. */
  readonly deferredPage?: DocumentPageDescriptor;
}

/** Pages known through opened pages or the reachable Outline, even when folded. */
export function documentBreadcrumbPages(view: DocumentSessionView): readonly DocumentBreadcrumbPage[] {
  const outlined = new Map<string, DocumentPageDescriptor>();
  const visited = new Set<string>();
  const walk = (nodes: readonly DocumentOutlineNode[]) => {
    for (const node of nodes) {
      if (visited.has(node.id)) continue;
      if (visited.size >= MAX_SESSION_OUTLINE_NODES + DOCUMENT_BOUNDS.outlineNodes) return;
      visited.add(node.id);
      if (node.deferredPage && !outlined.has(node.deferredPage.id)) outlined.set(node.deferredPage.id, node.deferredPage);
      walk([...(node.children ?? []), ...(view.outline[node.id]?.nodes ?? [])]);
    }
  };
  walk(view.overview.document.outline);
  const listed = new Map(view.overview.document.pages.map((page) => [page.id, page]));
  const ids = new Set([...listed.keys(), ...Object.keys(view.descriptors), ...outlined.keys()]);
  return [...ids].map((id) => {
    const listedPage = listed.get(id);
    const opened = view.descriptors[id];
    const descriptor = outlined.get(id) ?? opened;
    // A delivered page outranks a link's placeholder title; a real Outline
    // descriptor likewise names an ancestor that was only opened by a hint.
    const page = view.pages[id]?.page ?? listedPage ?? descriptor!;
    return {
      id,
      breadcrumbs: page.breadcrumbs,
      icon: page.icon ?? listedPage?.icon ?? descriptor?.icon ?? null,
      ...(!listedPage && !opened && descriptor ? { deferredPage: descriptor } : {}),
    };
  });
}

/** A complete prefix must identify one page, never the first coincident label. */
export function matchBreadcrumbPage(
  pages: readonly DocumentBreadcrumbPage[],
  trail: readonly DocumentBreadcrumb[],
): { readonly kind: "matched"; readonly page: DocumentBreadcrumbPage }
  | { readonly kind: "missing" | "ambiguous" } {
  const matches = pages.filter((page) => page.breadcrumbs.length === trail.length
    && page.breadcrumbs.every((crumb, index) => crumb.label === trail[index]!.label));
  return matches.length === 1 ? { kind: "matched", page: matches[0]! }
    : { kind: matches.length === 0 ? "missing" : "ambiguous" };
}
