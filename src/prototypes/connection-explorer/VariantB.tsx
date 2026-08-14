// THROWAWAY PROTOTYPE — Variant B projects one Window-local path in Explorer.

import { useState } from "react";

import type { VariantProps } from "./prototypeTypes";

function targetKindLabel(
  kind: VariantProps["state"]["roots"][number]["targets"][number]["kind"],
) {
  switch (kind) {
    case "folder":
      return "Folder";
    case "parquet":
      return "Parquet";
    case "paimon":
      return "Paimon table";
  }
}

function rootAddress(root: VariantProps["state"]["roots"][number]) {
  return `s3://${root.bucket}${root.prefix ? `/${root.prefix.replace(/^\/+/, "")}` : ""}`;
}

export function VariantB({ state, actions, statusBadge }: VariantProps) {
  const [expanded, setExpanded] = useState(true);
  const root = state.roots[0];
  const connection = root
    ? state.connections.find((item) => item.id === root.connectionId)
    : undefined;

  function openConnectionsActivity(triggerId: string) {
    if (connection) {
      actions.selectConnection(connection.id);
    }
    actions.openConnectionCenter(triggerId);
  }

  return (
    <section
      className="cxp-b__prototype cxp-b__explorer"
      aria-labelledby="cxp-b-explorer-title"
    >
      <header className="cxp-b__explorer-header">
        <div className="cxp-b__explorer-heading">
          <span className="cxp-b__eyebrow">EXPLORER</span>
          <h2 id="cxp-b-explorer-title">Current Path</h2>
        </div>
      </header>

      {!root ? (
        <div className="cxp-b__empty-root" role="status">
          <strong>No path open in this Window</strong>
          <p>Open a local or remote path from the Connections Activity.</p>
          <button
            id="cxp-b-empty-open-connections"
            type="button"
            data-focus-fallback="connections-activity"
            onClick={() => actions.openConnectionCenter("cxp-b-empty-open-connections")}
          >Open Connections</button>
        </div>
      ) : (
        <ul className="cxp-b__tree" aria-label="Current Window path">
          <li
            className="cxp-b__tree-root cxp-b__tree-root--selected"
            aria-busy={root.status === "loading"}
            data-root-binding={root.id}
          >
            <div className="cxp-b__root-row">
              <button
                className="cxp-b__root-toggle"
                type="button"
                aria-controls={`cxp-b-root-${root.id}-children`}
                aria-expanded={expanded}
                data-connection-id={root.connectionId}
                data-focus-fallback="window-root"
                data-root-focus={root.id}
                onClick={() => setExpanded((current) => !current)}
              >
                <span className="cxp-b__disclosure" aria-hidden="true">
                  {expanded ? "⌄" : "›"}
                </span>
                <span className="cxp-b__root-icon" aria-hidden="true">☁</span>
                <span className="cxp-b__root-copy">
                  <strong>{root.bucket}</strong>
                  <small>{root.prefix || "/"}</small>
                </span>
              </button>
              <span className="cxp-b__root-kind">CURRENT PATH</span>
              {connection?.transport === "http" && (
                <span
                  className="cxp-b__http-mark"
                  aria-label="Unencrypted HTTP transport"
                  title="This path uses unencrypted HTTP transport"
                >
                  !
                </span>
              )}
              <div className="cxp-b__root-actions" aria-label={`Actions for ${rootAddress(root)}`}>
                <button
                  className="cxp-b__icon-button"
                  type="button"
                  aria-label={`Refresh ${rootAddress(root)}`}
                  title="Refresh Path"
                  disabled={root.status === "loading"}
                  onClick={() => actions.refreshRoot(root.id)}
                >
                  ↻
                </button>
                <button
                  id={`cxp-b-close-path-${root.id}`}
                  className="cxp-b__icon-button"
                  type="button"
                  aria-label={`Close ${rootAddress(root)} in this Window`}
                  title="Close Path"
                  onClick={() => actions.removeRoot(root.id, `cxp-b-close-path-${root.id}`)}
                >
                  ×
                </button>
              </div>
            </div>

            {expanded && (
              <ul id={`cxp-b-root-${root.id}-children`} className="cxp-b__tree-group">
                <li className="cxp-b__root-status">
                  <span className="cxp-b__branch" aria-hidden="true">├</span>
                  {statusBadge(root.status)}
                  <span>{root.region}</span>
                </li>

                {root.status === "error" && (
                  <li className="cxp-b__root-problem">
                    <span className="cxp-b__branch" aria-hidden="true">├</span>
                    <div className="cxp-b__problem-copy" role="alert">
                      <strong>Path refresh failed</strong>
                      <small>{root.error ?? "The remote listing could not be read."}</small>
                    </div>
                    <button type="button" onClick={() => actions.refreshRoot(root.id)}>
                      Retry
                    </button>
                  </li>
                )}

                {root.status === "credentialUnavailable" && (
                  <li className="cxp-b__root-problem">
                    <span className="cxp-b__branch" aria-hidden="true">├</span>
                    <div className="cxp-b__problem-copy" role="status">
                      <strong>Credential unavailable</strong>
                      <small>The path stays open; repair its Connection for future access.</small>
                    </div>
                    <button
                      id={`cxp-b-open-connections-${root.id}`}
                      type="button"
                      onClick={() => openConnectionsActivity(`cxp-b-open-connections-${root.id}`)}
                    >
                      Open Connections
                    </button>
                  </li>
                )}

                {root.targets.map((target, index) => {
                  const open = target.open || state.openTargetIds.includes(target.id);
                  const active = state.activeTargetId === target.id;
                  return (
                    <li
                      key={target.id}
                      className={active
                        ? "cxp-b__target cxp-b__target--active"
                        : "cxp-b__target"}
                    >
                      <span className="cxp-b__branch" aria-hidden="true">
                        {index === root.targets.length - 1 ? "└" : "├"}
                      </span>
                      <button
                        className="cxp-b__target-button"
                        type="button"
                        aria-current={active ? "page" : undefined}
                        aria-label={`${open ? "Focus" : "Open"} ${target.name}, ${targetKindLabel(target.kind)}`}
                        onClick={() => actions.activateTarget(root.id, target.id)}
                      >
                        <span className="cxp-b__target-icon" aria-hidden="true">
                          {target.kind === "folder" ? "□" : target.kind === "paimon" ? "◫" : "◇"}
                        </span>
                        <span className="cxp-b__target-copy">
                          <strong>{target.name}</strong>
                          <small>{targetKindLabel(target.kind)}</small>
                        </span>
                        {open && (
                          <span className="cxp-b__open-dot" aria-hidden="true" title="Open">●</span>
                        )}
                        <span className="cxp-b__target-action">{open ? "Focus" : "Open"}</span>
                      </button>
                    </li>
                  );
                })}

                {root.targets.length === 0 && root.status === "ready" && (
                  <li className="cxp-b__empty-root">
                    <span className="cxp-b__branch" aria-hidden="true">└</span>
                    No supported targets found
                  </li>
                )}
              </ul>
            )}
          </li>
        </ul>
      )}

      <output className="cxp-b__announcement" aria-live="polite" aria-atomic="true">
        {state.announcement}
      </output>
    </section>
  );
}
