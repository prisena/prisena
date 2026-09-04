// PROTOTYPE / THROWAWAY. A live Outline for the linked variant: the same tree
// the picture draws, projected as the address tree the production Outline is
// (ADR-0074). It expands along the route, lights the hovered node, and a click
// navigates — the Outline stays the address owner; the picture is another
// projection of the same address, not a second owner.

import { useState, type MouseEvent } from "react";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { cx } from "../../src/shared/classNames";
import type { LakeNode, LakeTable } from "./lakeModel";
import { plural } from "./LakeIcicle";
import { crumbLabel, pathTo, routeNodes, subjectIcon, type RoutePath } from "./linkedRoute";

/** Past this many siblings the production Outline folds ranges; here, a cap. */
const DIRECT_LIMIT = 100;

const STATIC_ABOVE: ReadonlyArray<{ id: string; label: string; icon: Parameters<typeof WorkbenchIcon>[0]["name"] }> = [
  { id: "schema", label: "Schema", icon: "schema" },
];
const STATIC_BELOW: ReadonlyArray<{ id: string; label: string; icon: Parameters<typeof WorkbenchIcon>[0]["name"] }> = [
  { id: "storage", label: "Stored bytes", icon: "evidence" },
  { id: "preview", label: "Preview", icon: "preview" },
  { id: "query", label: "Query", icon: "query" },
];

export function LinkedOutline({
  table,
  route,
  hoverId,
  onHover,
  onNavigate,
}: {
  table: LakeTable;
  route: RoutePath;
  hoverId: string | null;
  onHover(id: string | null): void;
  onNavigate(path: RoutePath): void;
}) {
  const [open, setOpen] = useState<ReadonlySet<string>>(() => new Set());
  const onRoute = new Set(route);
  const nodes = routeNodes(table, route);
  const current = nodes[nodes.length - 1];
  const isOpen = (id: string) => open.has(id) || onRoute.has(id);
  const toggle = (id: string, event: MouseEvent<HTMLElement>) => {
    event.stopPropagation();
    setOpen((existing) => {
      const next = new Set(existing);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const renderNode = (node: LakeNode, depth: number): React.ReactNode => {
    const expandable = node.children.length > 0;
    const expanded = expandable && isOpen(node.id);
    return (
      <div key={node.id}>
        <button
          type="button"
          className={cx(
            "pql-outline__item",
            "is-live",
            node.id === current.id && "is-active",
            onRoute.has(node.id) && node.id !== current.id && "is-path",
            hoverId === node.id && "is-hover",
          )}
          style={{ paddingInlineStart: `${8 + depth * 12}px` }}
          data-node={node.id}
          onMouseEnter={() => onHover(node.id)}
          onMouseLeave={() => onHover(null)}
          onClick={() => {
            const path = pathTo(table.root, node.id);
            if (path) onNavigate(path);
          }}
          aria-current={node.id === current.id ? "page" : undefined}
        >
          {expandable ? (
            <span
              className={cx("pql-outline__twist", expanded && "is-open")}
              role="button"
              aria-label={expanded ? "Collapse" : "Expand"}
              onClick={(event) => toggle(node.id, event)}
            >
              <WorkbenchIcon name="chevron" />
            </span>
          ) : (
            <span className="pql-outline__twist is-leaf" />
          )}
          <WorkbenchIcon name={subjectIcon(node.kind)} />
          <span>{crumbLabel(node)}</span>
        </button>
        {expanded && renderChildren(node, depth + 1)}
      </div>
    );
  };

  const renderChildren = (parent: LakeNode, depth: number) => {
    const kind = parent.children[0]?.kind ?? "";
    const shown = parent.children.slice(0, DIRECT_LIMIT);
    return (
      <div>
        <p className="pql-outline__group" style={{ paddingInlineStart: `${8 + depth * 12}px` }}>
          {plural(kind)} · {parent.children.length}
        </p>
        {shown.map((child) => renderNode(child, depth + 1))}
        {parent.children.length > shown.length && (
          <p className="pql-outline__group is-more" style={{ paddingInlineStart: `${8 + (depth + 1) * 12}px` }}>
            … {parent.children.length - shown.length} more (the production Outline folds these into ranges)
          </p>
        )}
      </div>
    );
  };

  return (
    <div className="pql-outline">
      <button
        type="button"
        className={cx(
          "pql-outline__item",
          "is-live",
          route.length === 0 && "is-active",
          route.length > 0 && "is-path",
          hoverId === table.root.id && "is-hover",
        )}
        style={{ paddingInlineStart: "8px" }}
        data-node={table.root.id}
        onMouseEnter={() => onHover(table.root.id)}
        onMouseLeave={() => onHover(null)}
        onClick={() => onNavigate([])}
        aria-current={route.length === 0 ? "page" : undefined}
      >
        <span className="pql-outline__twist is-leaf" />
        <WorkbenchIcon name={subjectIcon("File")} />
        <span>{table.name}</span>
      </button>
      {STATIC_ABOVE.map((item) => (
        <button key={item.id} type="button" className="pql-outline__item" style={{ paddingInlineStart: "20px" }} title="Static mock">
          <span className="pql-outline__twist is-leaf" />
          <WorkbenchIcon name={item.icon} />
          <span>{item.label}</span>
        </button>
      ))}
      {renderChildren(table.root, 1)}
      {STATIC_BELOW.map((item) => (
        <button key={item.id} type="button" className="pql-outline__item" style={{ paddingInlineStart: "20px" }} title="Static mock">
          <span className="pql-outline__twist is-leaf" />
          <WorkbenchIcon name={item.icon} />
          <span>{item.label}</span>
        </button>
      ))}
      <p className="pql-outline__note">
        Live: this tree and the picture project one address. Hover either to light
        the other; click either to move.
      </p>
    </div>
  );
}
