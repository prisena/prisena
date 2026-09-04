// PROTOTYPE / THROWAWAY. The one address the linked quick look, the layer
// pages, the breadcrumb and the Outline all share: a path of node ids from the
// target's root down to the page's subject. Range bins are view state, never
// addresses — a range has no page — so a route walks real children only.

import type { WorkbenchIconName } from "../../src/components/primitives/WorkbenchIcon";
import type { LakeNode, LakeTable } from "./lakeModel";

export type RoutePath = string[];

/** The nodes a route addresses, root first; stops where the route breaks. */
export function routeNodes(table: LakeTable, ids: readonly string[]): LakeNode[] {
  const nodes = [table.root];
  for (const id of ids) {
    const parent = nodes[nodes.length - 1];
    const next = parent.children.find((child) => child.id === id);
    if (!next) break;
    nodes.push(next);
  }
  return nodes;
}

/** The ids below `root` that reach `id`, or null if nothing does. */
export function pathTo(root: LakeNode, id: string): string[] | null {
  const walk = (node: LakeNode, trail: string[]): string[] | null => {
    for (const child of node.children) {
      if (child.id === id) return [...trail, child.id];
      const deeper = walk(child, [...trail, child.id]);
      if (deeper) return deeper;
    }
    return null;
  };
  return root.id === id ? [] : walk(root, []);
}

export function readRoute(): RoutePath {
  const raw = new URLSearchParams(window.location.search).get("path");
  return raw ? raw.split("/").map(decodeURIComponent).filter(Boolean) : [];
}

export function writeRoute(path: RoutePath): void {
  const url = new URL(window.location.href);
  if (path.length) url.searchParams.set("path", path.map(encodeURIComponent).join("/"));
  else url.searchParams.delete("path");
  window.history.replaceState(null, "", url);
}

/**
 * What the breadcrumb and the subject bar call a node. A node's `label` is
 * written to fit a sliver ("customer_id · 3.2M"); an address wants the name
 * alone, and the format's own word for the layer.
 */
export function crumbLabel(node: LakeNode): string {
  switch (node.kind) {
    case "Row group":
    case "Stripe":
      return node.name.replace(/^([a-z])/, (letter) => letter.toUpperCase());
    case "Column chunk":
    case "Column": {
      const parts = node.name.split(" · ");
      return parts[parts.length - 1];
    }
    case "Page":
    case "Stream": {
      const parts = node.name.split(" · ");
      return parts[parts.length - 1];
    }
    case "Partition":
      return node.label;
    default:
      return node.label;
  }
}

/** The subset of the card tone union a structural subject can wear. */
export type SubjectTone = "row-group" | "column" | "page" | "file" | "data";

export function subjectTone(kind: string): SubjectTone {
  switch (kind) {
    case "Row group":
    case "Stripe":
      return "row-group";
    case "Column chunk":
    case "Column":
      return "column";
    case "Page":
    case "Stream":
    case "Data block":
      return "page";
    case "File":
    case "Table":
      return "file";
    default:
      return "data";
  }
}

/** The breadcrumb's tone class for a subject, as the production breadcrumb names them. */
export function crumbToneClass(kind: string): string {
  switch (subjectTone(kind)) {
    case "row-group": return "is-tone-row-group";
    case "column": return "is-tone-column-chunk";
    case "page": return "is-tone-page";
    case "file": return "is-tone-file";
    case "data": return "is-tone-data-file";
  }
}

export function subjectIcon(kind: string): WorkbenchIconName {
  switch (kind) {
    case "Row group":
    case "Stripe":
      return "rowGroup";
    case "Column chunk":
    case "Column":
      return "columnChunk";
    case "Page":
    case "Stream":
    case "Data block":
      return "page";
    case "File":
      return "parquet";
    default:
      return "dataFile";
  }
}
